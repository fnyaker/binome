// Le pont côté interface (docs/cartes.md § 4) : reçoit les appels et les
// signaux d'une carte, vérifie sa source, ses droits et ses limites, et lui
// répond. L'état et la taille sont des modifications locales (au nom de
// l'humain qui affiche la carte) ; `canevas.modifier`, `demander` et les
// erreurs passent par le moteur (voir `Hote`).

import type { Point } from "../gestes";
import type { Molette } from "../molette";
import type { ErreurCarte } from "./pont-carte";
import { type Prise, creerTunnels } from "./tunnels";
import { tr } from "../langues/langue";

/** Un élément tel que `binome.canevas.lire` le rend. */
export interface ElementLu {
  id: string;
  sorte: string;
  texte: string;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
  etat?: Record<string, unknown>;
}

/** Ce que l'interface fait pour une carte. */
export interface Hote {
  manifeste(): { lit: string[]; modifie: string[]; tunnels: string[] };
  /** Relie un tunnel au moteur. */
  relierTunnel(nom: string): Prise;
  /** `null` retire la clé. */
  ecrireEtat(cle: string, valeur: unknown): void;
  lireElement(id: string): ElementLu | null;
  taille(largeur: number, hauteur: number): void;
  /** Ouvre les réglages de la carte. */
  reglages(): void;
  modifier(element: string, champs: Record<string, unknown>): Promise<void>;
  demander(question: string, agent?: string): Promise<void>;
  /** Publie sur le bus par le moteur : rend l'événement. */
  emettre(sujet: string, donnees: unknown, portee?: string): Promise<unknown>;
  /** S'abonne par le moteur : rend la dernière valeur du sujet, ou `null`. */
  ecouter(sujet: string): Promise<unknown>;
  /** Lance un flux que le manifeste nomme : rend son résultat une fois fini. */
  lancerFlux(nom: string, entree: unknown): Promise<unknown>;
  /** Garde une note dans la mémoire du projet, ou corrige celle de cet `id`. */
  retenir(note: { titre: string; texte: string; id?: string }): Promise<unknown>;
  /** Les derniers événements d'un sujet que la carte écoute. */
  historique(sujet: string, nombre: number): Promise<unknown>;
  /** Pose une question par le moteur, et rend la réponse d'une autre carte. */
  appeler(sujet: string, donnees: unknown, options: { delai?: number; portee?: string }): Promise<unknown>;
  /** Appelle une fonction du back-end de la carte (docs/back-end.md). */
  appelerBackend(nom: string, donnees: unknown, delai?: number): Promise<unknown>;
  /** La réponse de la carte à la question `appel`. */
  repondre(appel: number, reponse: { donnees: unknown } | { erreur: string }): Promise<void>;
  /** Les fichiers par le moteur (docs/cartes.md § 14) : `lire`, `url`
   * (`{ chemin }`), `lister`, `motif` (`{ motif }`). */
  fichiers(op: OpFichiers, args: Record<string, string>): Promise<unknown>;
  /** Écrit un fichier par le moteur, qui demande l'accord de l'humain. */
  ecrireFichier(corps: { chemin: string; texte?: string; base64?: string }): Promise<void>;
  /** Dépose un document par le moteur, et rend sa référence (docs/back-end.md § 5). */
  deposerDocument(contenu: Blob, nom: string, type: string): Promise<unknown>;
  /** L'adresse d'un document pour cette carte. */
  urlDocument(reference: { document: string; nom: string; type: string }): Promise<unknown>;
  /** La carte a, ou n'a plus, un travail pas encore enregistré. */
  travail(enCours: boolean): void;
  /** Échap dans la carte : elle reprend sa taille. */
  echap(): void;
  /** Un défilement ou un pincement que la carte n'a pas fait sien. */
  molette(m: MoletteCarte): void;
  /** Annuler (ou rétablir) au clavier dans la carte : le canevas s'en charge. */
  annuler(retablir: boolean): void;
  erreur(e: ErreurCarte): void;
  battement(): void;
  pret(): void;
}

/** Un événement de molette d'une carte ; (x, y) : le pointeur dans sa page. */
export type MoletteCarte = Molette & Point;

/** Le message d'une carte, réduit à des nombres et des booléens ; `null` s'il n'en est pas un. */
function lireMolette(brut: unknown): MoletteCarte | null {
  const m = Object(brut) as Record<string, unknown>;
  const { deltaMode, deltaX, deltaY, x, y, wheelDeltaY, ctrlKey, metaKey } = m;
  if (![0, 1, 2].includes(deltaMode as number) || ![deltaX, deltaY, x, y].every(Number.isFinite)) return null;
  return {
    deltaMode,
    deltaX,
    deltaY,
    wheelDeltaY,
    ctrlKey: ctrlKey === true,
    metaKey: metaKey === true,
    x,
    y,
  } as MoletteCarte;
}

export type OpFichiers = "lire" | "url" | "lister" | "motif";

export const MAX_APPELS_PAR_SECONDE = 50;
export const MAX_CLE = 200;
export const MAX_VALEUR = 64 * 1024;
const MAX_ERREURS_PAR_CHARGEMENT = 50;
const MAX_MESSAGE = 1000;
const MAX_PILE = 2000;
/** Ce que le moteur limite lui-même, selon le réglage busRate. */
const LIMITES_PAR_LE_MOTEUR = ["bus.emettre", "bus.appeler", "bus.repondre"];
/** Les champs connus d'une erreur ; tout autre devient « page ». */
const CHAMPS_ERREUR = ["js", "html", "bibliotheque"];

/** Une erreur rendue à la carte. */
class Refus extends Error {}

const texteNonVide = (v: unknown, nom: string): string => {
  if (typeof v !== "string" || v === "") throw new Refus(tr("« {nom} » doit être un texte non vide.", { nom }));
  return v;
};

const lirePortee = (v: unknown): string | undefined => {
  if (v !== undefined && typeof v !== "string") throw new Refus(tr("« portee » doit être un texte."));
  return v;
};

const entierAttendu = (v: unknown, nom: string): number => {
  const n = entierPositif(v);
  if (n === undefined) throw new Refus(tr("« {nom} » doit être un entier positif.", { nom }));
  return n;
};

const dansLimites = (v: unknown, min: number, max: number) =>
  typeof v === "number" && v >= min && v <= max;

const entierPositif = (v: unknown) => (Number.isInteger(v) && (v as number) > 0 ? (v as number) : undefined);

/** Une erreur reçue de la carte, nettoyée ; `null` si elle n'a pas de message. */
export function nettoyerErreur(brute: unknown): ErreurCarte | null {
  const e = Object(brute) as Record<string, unknown>;
  if (typeof e.message !== "string" || !e.message.trim()) return null;
  const champ = CHAMPS_ERREUR.includes(e.champ as string) ? (e.champ as ErreurCarte["champ"]) : "page";
  const out: ErreurCarte = { message: [...e.message].slice(0, MAX_MESSAGE).join(""), champ };
  const ligne = entierPositif(e.ligne);
  const colonne = entierPositif(e.colonne);
  if (ligne !== undefined) out.ligne = ligne;
  if (colonne !== undefined) out.colonne = colonne;
  if (typeof e.pile === "string") out.pile = e.pile.slice(0, MAX_PILE);
  return out;
}

export function creerPontHote(
  hote: Hote,
  cadre: () => { postMessage(m: unknown, cible: string, transfert?: Transferable[]): void } | null,
  maintenant: () => number = Date.now,
) {
  const appels: number[] = [];
  let erreurs = new Set<string>();

  // Une carte a une origine opaque : on lui écrit avec « * ». Le message est
  // une copie simple : le magasin Solid donne des proxys, que postMessage ne
  // copie pas.
  const envoyer = (m: Record<string, unknown>) =>
    cadre()?.postMessage(JSON.parse(JSON.stringify({ binome: 1, ...m })), "*");

  // Sans copie, elle : les octets d'un tunnel passent par transfert.
  const tunnels = creerTunnels({
    dire: (m, transfert) => cadre()?.postMessage({ binome: 1, ...m }, "*", transfert),
    declares: () => hote.manifeste().tunnels,
    relier: (nom) => hote.relierTunnel(nom),
  });

  // Deux écritures de suite partent dans des requêtes différentes : sans file,
  // la plus ancienne peut arriver la dernière et l'emporter. Une file par
  // opération : un fichier qui attend l'accord de l'humain ne retient que les
  // fichiers.
  const files = new Map<string, Promise<unknown>>();
  const aLaSuite = (op: string, ecrire: () => Promise<unknown>) => {
    const suite = (files.get(op) ?? Promise.resolve()).then(ecrire, ecrire);
    files.set(op, suite);
    return suite;
  };

  /** Par sujet, la valeur d'un canal qui attend son tour dans la carte. */
  const gardees = new Map<string, [donnees: unknown, portee?: string]>();
  const garder = ({ sujet, donnees, portee }: Record<string, unknown>) => {
    if (typeof sujet !== "string" || !sujet || (portee !== undefined && typeof portee !== "string")) return;
    gardees.set(sujet, [donnees ?? null, portee]);
  };

  const executer = async (op: string, a: Record<string, unknown>): Promise<unknown> => {
    switch (op) {
      case "etat.ecrire": {
        const cle = a.cle;
        if (typeof cle !== "string" || cle === "" || [...cle].length > MAX_CLE)
          throw new Refus(tr("La clé d'état doit faire de 1 à {MAX_CLE} caractères.", { MAX_CLE }));
        const valeur = a.valeur ?? null;
        if (new TextEncoder().encode(JSON.stringify(valeur)).length > MAX_VALEUR)
          throw new Refus(tr("La valeur d'état dépasse 64 Kio une fois en JSON."));
        hote.ecrireEtat(cle, valeur);
        return null;
      }
      case "canevas.lire": {
        const id = texteNonVide(a.id, "id");
        const m = hote.manifeste();
        if (!m.lit.includes(id) && !m.modifie.includes(id))
          throw new Refus(tr("La carte n'a pas le droit de lire « {id} » : ajoute-le à manifeste.lit.", { id }));
        const e = hote.lireElement(id);
        if (!e) throw new Refus(tr("Élément introuvable : « {id} ».", { id }));
        return e;
      }
      case "canevas.modifier": {
        const id = texteNonVide(a.id, "id");
        if (!hote.manifeste().modifie.includes(id))
          throw new Refus(tr("La carte n'a pas le droit de modifier « {id} » : ajoute-le à manifeste.modifie.", { id }));
        if (typeof a.champs !== "object" || a.champs === null) throw new Refus(tr("« champs » doit être un objet."));
        await aLaSuite(op, () => hote.modifier(id, a.champs as Record<string, unknown>));
        return null;
      }
      case "demander": {
        if (typeof a.question !== "string") throw new Refus(tr("« question » doit être un texte."));
        if (a.agent !== undefined && typeof a.agent !== "string") throw new Refus(tr("« agent » doit être un texte."));
        await hote.demander(a.question, a.agent as string | undefined);
        return null;
      }
      case "bus.emettre": {
        const sujet = texteNonVide(a.sujet, "sujet");
        const portee = lirePortee(a.portee);
        gardees.delete(sujet);
        return aLaSuite(op, () => hote.emettre(sujet, a.donnees ?? null, portee));
      }
      case "bus.ecouter":
        return hote.ecouter(texteNonVide(a.sujet, "sujet"));
      case "flux.lancer":
        return hote.lancerFlux(texteNonVide(a.nom, "nom"), a.entree ?? {});
      case "memoire.retenir": {
        const note = { titre: texteNonVide(a.titre, "titre"), texte: texteNonVide(a.texte, "texte") };
        return hote.retenir(a.id === undefined ? note : { ...note, id: texteNonVide(a.id, "id") });
      }
      case "bus.historique":
        return hote.historique(texteNonVide(a.sujet, "sujet"), entierAttendu(a.nombre, "nombre"));
      case "bus.appeler": {
        const sujet = texteNonVide(a.sujet, "sujet");
        const delai = a.delai === undefined ? undefined : entierAttendu(a.delai, "delai");
        return hote.appeler(sujet, a.donnees ?? null, { delai, portee: lirePortee(a.portee) });
      }
      case "backend.appeler": {
        const nom = texteNonVide(a.nom, "nom");
        const delai = a.delai === undefined ? undefined : entierAttendu(a.delai, "delai");
        return hote.appelerBackend(nom, a.donnees ?? null, delai);
      }
      case "bus.repondre": {
        const { erreur } = a;
        const reponse = typeof erreur === "string" ? { erreur } : { donnees: a.donnees ?? null };
        await hote.repondre(entierAttendu(a.appel, "appel"), reponse);
        return null;
      }
      case "fichiers.lire":
      case "fichiers.url":
        return hote.fichiers(op.slice("fichiers.".length) as OpFichiers, { chemin: texteNonVide(a.chemin, "chemin") });
      case "fichiers.lister":
      case "fichiers.motif":
        return hote.fichiers(op.slice("fichiers.".length) as OpFichiers, { motif: texteNonVide(a.motif, "motif") });
      case "fichiers.ecrire": {
        const chemin = texteNonVide(a.chemin, "chemin");
        const { texte, base64 } = a;
        if (typeof texte === "string") await aLaSuite(op, () => hote.ecrireFichier({ chemin, texte }));
        else if (typeof base64 === "string") await aLaSuite(op, () => hote.ecrireFichier({ chemin, base64 }));
        else throw new Refus(tr("« texte » ou « base64 » doit être un texte."));
        return null;
      }
      case "documents.deposer": {
        const { contenu } = a;
        if (!(contenu instanceof Blob)) throw new Refus(tr("« contenu » doit être un Blob."));
        return hote.deposerDocument(contenu, texteNonVide(a.nom, "nom"), String(a.type ?? ""));
      }
      case "documents.url": {
        const document = texteNonVide(a.document, "document");
        return hote.urlDocument({ document, nom: String(a.nom ?? ""), type: String(a.type ?? "") });
      }
      case "taille": {
        if (!dansLimites(a.largeur, 120, 4000) || !dansLimites(a.hauteur, 60, 4000))
          throw new Refus(tr("La taille va de 120 à 4000 × 60 à 4000 pixels."));
        hote.taille(a.largeur as number, a.hauteur as number);
        return null;
      }
      case "reglages":
        hote.reglages();
        return null;
      default:
        throw new Refus(tr("Opération inconnue : « {op} ».", { op }));
    }
  };

  /** Le débit est-il dépassé ? Un appel permis est compté. */
  const tropDAppels = () => {
    const t = maintenant();
    while (appels.length && t - appels[0] >= 1000) appels.shift();
    if (appels.length >= MAX_APPELS_PAR_SECONDE) return true;
    appels.push(t);
    return false;
  };

  const appel = (n: number, op: string, args: unknown) => {
    if (!LIMITES_PAR_LE_MOTEUR.includes(op) && tropDAppels()) {
      envoyer({ n, ok: false, erreur: tr("Trop d'appels : {MAX_APPELS_PAR_SECONDE} par seconde au plus.", { MAX_APPELS_PAR_SECONDE }) });
      return;
    }
    const a = (typeof args === "object" && args !== null ? args : {}) as Record<string, unknown>;
    executer(op, a).then(
      (valeur) => envoyer({ n, ok: true, valeur }),
      (e: unknown) => envoyer({ n, ok: false, erreur: e instanceof Error ? e.message : String(e) }),
    );
  };

  const erreur = (brute: unknown) => {
    const e = nettoyerErreur(brute);
    if (!e) return;
    const cle = JSON.stringify([e.message, e.champ, e.ligne]);
    if (erreurs.has(cle) || erreurs.size >= MAX_ERREURS_PAR_CHARGEMENT) return;
    erreurs.add(cle);
    hote.erreur(e);
  };

  const nouveauChargement = () => {
    tunnels.fermer();
    erreurs = new Set();
  };

  return {
    recevoir(ev: { data: unknown; source: unknown }) {
      const source = cadre();
      if (!source || ev.source !== source) return;
      const m = ev.data as Record<string, unknown> | null;
      if (m?.binome !== 1) return;
      if (typeof m.tunnel === "number") tunnels.recevoir(m);
      else if (typeof m.n === "number" && typeof m.op === "string") appel(m.n, m.op, m.args);
      else if (m.signal === "battement") hote.battement();
      else if (m.signal === "echap") hote.echap();
      else if (m.signal === "travail") hote.travail(m.enCours === true);
      else if (m.signal === "molette") {
        const molette = lireMolette(m.molette);
        if (molette) hote.molette(molette);
      }
      else if (m.signal === "annuler") hote.annuler(false);
      else if (m.signal === "retablir") hote.annuler(true);
      else if (m.signal === "pret") {
        nouveauChargement();
        hote.pret();
      } else if (m.signal === "garder") garder(m);
      else if (m.signal === "erreur") erreur(m.erreur);
    },
    envoyerEtat: (etat: Record<string, unknown>) => envoyer({ evenement: "etat", etat }),
    envoyerBus: (evenement: unknown) => envoyer({ evenement: "bus", bus: evenement }),
    envoyerFichiers: (chemins: unknown) => envoyer({ evenement: "fichiers", chemins }),
    envoyerTheme: (theme: { nom: string; accent: Record<string, string> | null }) =>
      envoyer({ evenement: "theme", theme }),
    envoyerTouches: (touches: { annuler: string[]; retablir: string[] }) => envoyer({ evenement: "touches", touches }),
    /** La carte n'est plus affichée : ce qui y attendait part quand même. */
    fermer() {
      for (const [sujet, [donnees, portee]] of gardees)
        aLaSuite("bus.emettre", () => hote.emettre(sujet, donnees, portee)).catch(() => {});
      gardees.clear();
      tunnels.fermer();
    },
    /** La carte se recharge, ou sa page est retirée : ses tunnels se ferment et
     * ses erreurs se comptent à nouveau. */
    nouveauChargement,
  };
}
