// Le canal d'une carte (docs/echanges.md) : une valeur que plusieurs cartes
// montrent et changent en temps réel. Il regroupe les écritures rapprochées,
// ne rend pas à la carte ses propres écritures, et garde toutes les cartes
// d'accord sur la dernière valeur, dans l'ordre fixé par le moteur.

import type { Evenement } from "./pont-carte";
import { texte } from "./textes-pont";

export interface Canal {
  /** La dernière valeur reçue ou écrite ; `undefined` tant qu'il n'y en a pas. */
  lire(): unknown;
  /** Écrit la valeur. Des écritures rapprochées n'en font qu'une : la dernière part. */
  ecrire(valeur: unknown): void;
  /** `f(donnees, evenement)` avec la valeur du moment, puis à chaque
   * changement venu d'ailleurs ; rend de quoi se désabonner. */
  surChangement(f: Suivi): () => void;
  /** Oublie tous les abonnés du canal. */
  fermer(): void;
}

/** L'événement manque quand la valeur vient de la carte elle-même. */
export type Suivi = (donnees: unknown, evenement?: Evenement) => void;

/** Ce qu'il faut du pont. */
export interface Lien {
  /** L'id de la carte. */
  carte: string;
  emettre(sujet: string, donnees: unknown, portee?: string): Promise<unknown>;
  /** Confie à l'interface une valeur qui attend : elle l'envoie si la carte se
   * ferme avant. */
  garder(sujet: string, donnees: unknown, portee?: string): void;
  ecouter(sujet: string, f: (donnees: unknown, evenement: Evenement) => void): Promise<() => void>;
  /** Appelle `f` ; son erreur est signalée sans remonter. */
  proteger(f: () => void): void;
}

/** Au moins ce temps entre deux envois : 25 par seconde, une image sur deux
 * ou trois, sous la limite par défaut du bus (50). */
export const ECART_MS = 40;
/** Le débit réglé pour la carte est dépassé : la dernière valeur repart après. */
export const REPRISE_MS = 1000;

const copie = (v: unknown) => JSON.parse(JSON.stringify(v ?? null)) as unknown;

/** Une valeur en texte, les clés triées : le moteur peut les ranger autrement. */
const enCle = (v: unknown) =>
  JSON.stringify(v, (_, x: unknown) =>
    typeof x === "object" && x !== null && !Array.isArray(x)
      ? // Stryker disable next-line EqualityOperator: seul compte que l'ordre soit toujours le même
        Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1)))
      : x,
  );

export function creerCanal(lien: Lien, sujet: string, portee?: string): Canal {
  /** La valeur du moment et l'événement qui l'a apportée. */
  let courante: { valeur: unknown; evenement?: Evenement } | null = null;
  const abonnes = new Set<Suivi>();
  let abonnement: Promise<() => void> | null = null;
  /** Ce que la carte a écrit et n'a pas encore vu revenir, dans l'ordre. */
  // Stryker disable next-line ArrayDeclaration: un texte qui n'est pas du JSON n'est la clé de rien
  let parties: string[] = [];
  let aEnvoyer: { valeur: unknown } | null = null;
  let occupe = false;

  const donner = (f: Suivi) => {
    const { valeur, evenement } = courante!;
    lien.proteger(() => f(copie(valeur), evenement));
  };

  const recevoir = (donnees: unknown, evenement: Evenement) => {
    const cle = enCle(donnees);
    if (evenement.de.id === `carte:${lien.carte}`) {
      const i = parties.indexOf(cle);
      parties = parties.slice(i + 1);
      // Ma propre écriture qui revient, dépassée par une autre à moi.
      if (i >= 0 && parties.length > 0) return;
    }
    // Une écriture à moi va partir : elle passera après celle-ci.
    if (aEnvoyer) return;
    // Rien ne change. Mon écriture qui revient passe ici, sauf si une autre
    // carte a écrit juste avant elle : la mienne l'emporte alors partout.
    if (courante && cle === enCle(courante.valeur)) return;
    courante = { valeur: donnees, evenement };
    abonnes.forEach(donner);
  };

  const envoyer = async () => {
    if (occupe || !aEnvoyer) return;
    occupe = true;
    const { valeur } = aEnvoyer;
    aEnvoyer = null;
    const cle = enCle(valeur);
    if (abonnement) parties.push(cle);
    let attente = ECART_MS;
    try {
      await lien.emettre(sujet, valeur, portee);
    } catch (e) {
      parties = parties.filter((p) => p !== cle);
      if ((e as Error).message.startsWith(texte("Trop d'événements"))) {
        attente = REPRISE_MS;
        aEnvoyer ??= { valeur };
        lien.garder(sujet, aEnvoyer.valeur, portee);
      }
    }
    setTimeout(() => {
      occupe = false;
      void envoyer();
    }, attente);
  };

  const fermer = () => {
    abonnes.clear();
    abonnement?.then((fin) => fin()).catch(() => {});
    abonnement = null;
    // Stryker disable next-line ArrayDeclaration: un texte qui n'est pas du JSON n'est la clé de rien
    parties = [];
  };

  return {
    lire: () => (courante ? copie(courante.valeur) : undefined),
    ecrire: (valeur) => {
      aEnvoyer = { valeur: copie(valeur) };
      courante = aEnvoyer;
      if (occupe) lien.garder(sujet, aEnvoyer.valeur, portee);
      void envoyer();
    },
    surChangement: (f) => {
      // Un abonné à part à chaque appel, même pour la même fonction.
      const suivi: Suivi = (d, e) => f(d, e);
      abonnes.add(suivi);
      if (courante) donner(suivi);
      if (!abonnement) {
        const p = lien.ecouter(sujet, recevoir);
        abonnement = p;
        // Refusé (sujet non déclaré) : un prochain abonné réessaiera.
        p.catch(() => {
          if (abonnement === p) abonnement = null;
        });
      }
      return () => {
        abonnes.delete(suivi);
        if (abonnes.size === 0) fermer();
      };
    },
    fermer,
  };
}
