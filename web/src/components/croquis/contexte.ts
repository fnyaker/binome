// Ce que la carte Croquis partage entre ses outils, sa feuille et son envoi.

import type { Couleur, Forme, Mesurer, Style, Trait } from "../../croquis";

export type Outil = "choisir" | "stylo" | "gomme" | "fleche" | "rectangle" | "texte";

export interface Croquis {
  /** Du fond au devant. */
  traits: () => Trait[];
  /** Projet en lecture seule : la feuille se regarde seulement. */
  seule: () => boolean;
  outil: () => Outil;
  setOutil: (o: Outil) => void;
  style: () => Style;
  /** Change ce qui se dessinera, et la forme choisie. */
  setStyle: (plus: { couleur?: Couleur; epais?: boolean }) => void;
  choisi: () => Trait | null;
  choisir: (id: string | null) => void;
  mesurer: Mesurer;
  /** Pose une forme, en une étape à annuler ; son id, ou `null` si la feuille
   * est pleine. */
  ajouter: (f: Forme, style?: Style) => string | null;
  changer: (t: Trait, message: string, suite?: string) => void;
  effacer: (ids: string[]) => void;
  /** Pour les lecteurs d'écran. */
  annoncer: (texte: string) => void;
  /** L'image du projet sous le dessin, en adresse lisible. */
  fond: () => string | null;
}
