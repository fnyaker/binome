// La page où un agent essaie des cartes (outil essayer_carte, docs/cartes.md
// § 5) : `?essai=<billet>&projet=<id>&cartes=<ids>`. Le moteur l'ouvre dans un
// navigateur sans fenêtre ; elle montre les vraies cartes du vrai projet.

export interface Essai {
  /** Le billet donné par le moteur : la page agit au nom de l'agent. */
  billet: string;
  projet: string;
  cartes: string[];
  /** Le thème demandé ; `null` : celui de l'humain. */
  theme: string | null;
  /** Chaque carte prend tout l'écran, comme sur un téléphone. */
  pleine: boolean;
}

export function lireEssai(recherche: string): Essai | null {
  const p = new URLSearchParams(recherche);
  const billet = p.get("essai");
  if (!billet) return null;
  return {
    billet,
    projet: p.get("projet") ?? "",
    cartes: (p.get("cartes") ?? "").split(",").filter(Boolean),
    theme: p.get("theme"),
    pleine: p.get("pleine") === "1",
  };
}
