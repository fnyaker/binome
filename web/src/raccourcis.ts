// Les raccourcis que montre la fenêtre « Raccourcis clavier » (touche « ? »).
// Un raccourci neuf s'y ajoute.

import type { Settings } from "./api";

export interface Raccourci {
  geste: string;
  touches: string;
}

type Regles = Pick<Settings, "emergencyShortcut" | "voiceShortcut" | "captureShortcut">;

export function raccourcis(s: Regles | null): { titre: string; lignes: Raccourci[] }[] {
  // Stryker disable StringLiteral: des libellés ; ceux qui comptent sont vérifiés.
  const l = (geste: string, touches: string): Raccourci => ({ geste, touches });
  return [
    {
      titre: "Partout",
      lignes: [
        ...(s
          ? [
              l("Arrêt d'urgence", s.emergencyShortcut),
              l("Maintenir pour parler", s.voiceShortcut),
              l("Capturer l'écran partagé", s.captureShortcut),
            ]
          : []),
        l("Annuler", "Ctrl+Z"),
        l("Rétablir", "Ctrl+Maj+Z"),
        l("Ces raccourcis", "?"),
      ],
    },
    {
      titre: "Canevas",
      lignes: [
        l("Nouvelle note", "Double-clic"),
        l("Choisir plusieurs éléments", "Maj+glisser"),
        l("Ajouter au choix, ou en retirer", "Maj+clic"),
        l("Tout choisir", "Ctrl+A"),
        l("Dupliquer", "Ctrl+D"),
        l("Copier, couper, coller", "Ctrl+C, X, V"),
        l("Grouper dans un cadre", "Ctrl+G"),
        l("Supprimer", "Suppr"),
        l("Pousser", "Flèches"),
        l("Élément suivant, précédent", "Tab, Maj+Tab"),
        l("Entrer dans l'élément, en ressortir", "Entrée, Échap"),
        l("Tout voir", "Maj+1"),
        l("Zoomer sur le choix", "Maj+2"),
        l("Zoomer sur une carte", "Double-clic sur son en-tête"),
        l("Revenir à 100 %", "Ctrl+0"),
      ],
    },
    {
      titre: "Fil",
      lignes: [
        l("Envoyer", "Entrée"),
        l("Aller à la ligne", "Maj+Entrée"),
        l("Reprendre un message envoyé", "Flèche haut, champ vide"),
        l("Nommer un agent", "@"),
        l("Lancer une commande", "/"),
      ],
    },
  ];
  // Stryker restore StringLiteral
}
