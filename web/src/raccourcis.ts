// Ce que montre la fenêtre « Raccourcis clavier » (touche « ? ») : les actions
// qui ont des touches (actions.ts, la seule liste).

import { ACTIONS, type Action, type Groupe, type Regles, touchesDe } from "./actions";

export interface Raccourci {
  geste: string;
  touches: string;
}

const GROUPES: Groupe[] = ["Partout", "Canevas", "Fil"];

export function raccourcis(regles: Regles | null): { titre: string; lignes: Raccourci[] }[] {
  return GROUPES.map((titre) => ({
    titre,
    lignes: (ACTIONS as readonly Action[])
      .filter((a) => a.groupe === titre)
      .flatMap((a) => {
        const touches = touchesDe(a, regles);
        return touches ? [{ geste: a.nom, touches }] : [];
      }),
  }));
}
