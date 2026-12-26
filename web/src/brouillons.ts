// Les textes que l'humain a changés sans les enregistrer (docs/code.md § 3) :
// gardés par ce navigateur, fichier par fichier, jusqu'à leur enregistrement.
// Fermer la carte, changer de fichier ou recharger la page n'en perd aucun.

import { createSignal } from "solid-js";

import type { Base } from "./code";

export interface Brouillon {
  texte: string;
  /** Le texte du disque dont il part ; `null` : le fichier n'existait pas. */
  base: Base | null;
}

/** On écrit dans le navigateur après ce calme : un gros fichier à chaque frappe
 * ferait attendre le clavier. */
const CALME_MS = 300;

function comprendre(brut: string | null): Brouillon | null {
  try {
    const b = JSON.parse(brut!) as Brouillon | null;
    return typeof b?.texte === "string" ? { texte: b.texte, base: b.base ?? null } : null;
  } catch {
    return null;
  }
}

export function creerBrouillons(projet: string) {
  const prefixe = `binome.brouillon.${projet}.`;
  const depart: Record<string, Brouillon> = {};
  for (const cle of Object.keys(localStorage)) {
    if (!cle.startsWith(prefixe)) continue;
    const b = comprendre(localStorage.getItem(cle));
    if (b) depart[cle.slice(prefixe.length)] = b;
  }
  const [tous, setTous] = createSignal(depart);
  /** Pas encore dans le navigateur ; ils y restent s'il n'a plus de place. */
  const aEcrire = new Set<string>();
  const [enDanger, setEnDanger] = createSignal(false);
  let minuteur: ReturnType<typeof setTimeout> | undefined;

  const ranger = () => {
    clearTimeout(minuteur);
    for (const chemin of [...aEcrire]) {
      try {
        localStorage.setItem(prefixe + chemin, JSON.stringify(tous()[chemin]));
        aEcrire.delete(chemin);
      } catch {
        // Plus de place : le texte reste dans la page, qui prévient avant de partir.
      }
    }
    setEnDanger(aEcrire.size > 0);
  };
  const poser = (chemin: string, b: Brouillon | null) =>
    setTous((t) => {
      const { [chemin]: _, ...reste } = t;
      return b ? { ...reste, [chemin]: b } : reste;
    });
  const effacer = (chemin: string) => {
    poser(chemin, null);
    aEcrire.delete(chemin);
    localStorage.removeItem(prefixe + chemin);
    setEnDanger((d) => d && aEcrire.size > 0);
  };
  const ecrire = (chemin: string, texte: string, base: Base | null) => {
    poser(chemin, { texte, base });
    aEcrire.add(chemin);
    clearTimeout(minuteur);
    minuteur = setTimeout(ranger, CALME_MS);
  };

  const cachee = () => document.visibilityState === "hidden" && ranger();
  const quitter = (e: Event) => {
    ranger();
    if (enDanger()) e.preventDefault();
  };
  /** Un autre onglet de ce navigateur vient d'écrire. */
  const ailleurs = (e: StorageEvent) => {
    if (!e.key?.startsWith(prefixe)) return;
    const chemin = e.key.slice(prefixe.length);
    const b = comprendre(e.newValue);
    if (!aEcrire.has(chemin) && (b || e.newValue === null)) poser(chemin, b);
  };
  window.addEventListener("pagehide", ranger);
  window.addEventListener("beforeunload", quitter);
  window.addEventListener("storage", ailleurs);
  document.addEventListener("visibilitychange", cachee);

  return {
    lire: (chemin: string): Brouillon | undefined => tous()[chemin],
    /** Les fichiers qui ont un texte pas enregistré, par ordre alphabétique. */
    liste: () => Object.keys(tous()).sort(),
    ecrire,
    effacer,
    /** Un fichier, ou un dossier, a changé de nom. */
    renommer(de: string, vers: string) {
      for (const chemin of Object.keys(tous())) {
        if (chemin !== de && !chemin.startsWith(`${de}/`)) continue;
        const b = tous()[chemin];
        effacer(chemin);
        ecrire(vers + chemin.slice(de.length), b.texte, b.base);
      }
    },
    /** Un texte ne tient plus dans ce navigateur : recharger le perdrait. */
    enDanger,
    arreter() {
      ranger();
      window.removeEventListener("pagehide", ranger);
      window.removeEventListener("beforeunload", quitter);
      window.removeEventListener("storage", ailleurs);
      document.removeEventListener("visibilitychange", cachee);
    },
  };
}

export type Brouillons = ReturnType<typeof creerBrouillons>;

const parProjet = new Map<string, Brouillons>();

/** Ceux d'un projet, communs à toutes ses cartes Code. */
export function brouillonsDe(projet: string): Brouillons {
  let b = parProjet.get(projet);
  if (!b) parProjet.set(projet, (b = creerBrouillons(projet)));
  return b;
}

/** Un mot en cours (message de commit, commentaire), gardé par ce navigateur
 * jusqu'à ce qu'il soit vidé. */
export function champGarde(nom: string): [() => string, (texte: string) => void] {
  const cle = `binome.mot.${nom}`;
  const [mot, setMot] = createSignal(localStorage.getItem(cle) ?? "");
  return [
    mot,
    (texte) => {
      setMot(texte);
      try {
        if (texte) localStorage.setItem(cle, texte);
        else localStorage.removeItem(cle);
      } catch {
        // Stockage plein : le mot reste à l'écran.
      }
    },
  ];
}
