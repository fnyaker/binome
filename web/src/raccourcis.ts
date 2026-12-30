// Les raccourcis clavier : ceux que montre la fenêtre (touche « ? »), ceux que
// l'humain règle, et l'action que demande une touche pressée. Les actions et
// leurs touches d'origine viennent d'actions.ts, la seule liste.

import { createSignal, onCleanup } from "solid-js";

import { ACTIONS, type Action, type Groupe, type IdAction, type Regles, touchesDe } from "./actions";
import { type Settings, api } from "./api";
import { REGLAGES_CHANGES } from "./securite";
import { type Pression, combinaisons, normale } from "./touches";
import { dite } from "./touches-dites";
import { tr } from "./langues/langue";

export interface Raccourci {
  geste: string;
  touches: string;
}

export const GROUPES: Groupe[] = ["Partout", "Canevas", "Fil"];
/** Le nom d'un groupe, tel qu'on le montre. */
export const NOM_GROUPE: Record<Groupe, string> = { Partout: tr("Partout"), Canevas: tr("Canevas"), Fil: tr("Fil") };
const TOUTES = ACTIONS as readonly Action[];

const regleAilleurs = (a: Action) => typeof a.touches === "object" && "reglage" in a.touches;
/** Celles dont l'humain choisit les touches dans la rubrique « Raccourcis ». */
export const REGLABLES = TOUTES.filter((a) => typeof a.touches === "object" && "origine" in a.touches);
/** L'arrêt d'urgence, la voix et la capture écoutent d'abord, chacun chez soi. */
const PAR_RANG = [...TOUTES.filter(regleAilleurs), ...REGLABLES];

export function raccourcis(regles: Regles | null): { titre: string; lignes: Raccourci[] }[] {
  return GROUPES.map((groupe) => ({
    titre: NOM_GROUPE[groupe],
    lignes: TOUTES.filter((a) => a.groupe === groupe).flatMap((a) => {
      const touches = touchesDe(a, regles);
      return touches ? [{ geste: a.nom, touches: dite(touches) }] : [];
    }),
  }));
}

/** Toutes les combinaisons qui demandent l'action. */
export function combinaisonsDe(a: Action, regles: Regles | null): string[] {
  const touches = touchesDe(a, regles);
  if (!touches || typeof a.touches !== "object") return [];
  // Les autres touches d'origine ne valent que tant que la première n'est pas changée.
  const { origine, aussi = [] } = a.touches as { origine?: string; aussi?: string[] };
  return [normale(touches), ...(touches === origine ? aussi : [])];
}

/** Ce que demande une touche ; `null` : rien, déjà servie, ou réglée ailleurs. */
export function actionDe(e: Pression & { defaultPrevented: boolean }, regles: Regles | null): IdAction | null {
  if (e.defaultPrevented) return null;
  const pressees = combinaisons(e);
  const a = PAR_RANG.find((x) => combinaisonsDe(x, regles).some((c) => pressees.includes(c)));
  return a && !regleAilleurs(a) ? (a.id as IdAction) : null;
}

/** Une autre action a les mêmes touches ; `null` : aucune. */
export function conflitDe(a: Action, regles: Regles): string | null {
  for (const c of combinaisonsDe(a, regles)) {
    const autre = PAR_RANG.find((x) => x.id !== a.id && combinaisonsDe(x, regles).includes(c));
    if (autre) return tr("{touches} sert aussi à « {nom} » : change l'un des deux.", { touches: dite(c), nom: autre.nom });
  }
  return null;
}

/** Les raccourcis avec celui-ci changé ; d'origine (ou `null`), il ne se retient pas. */
export function regler(shortcuts: Settings["shortcuts"], a: Action, combinaison: string | null): Settings["shortcuts"] {
  const { [a.id]: _, ...autres } = shortcuts;
  return combinaison === null || combinaison === touchesDe(a, null) ? autres : { ...autres, [a.id]: combinaison };
}

// ---- Les réglages en cours, pour toute l'interface ----------------------------

const [regles, setRegles] = createSignal<Regles | null>(null);
export { regles };

/** Lit les réglages, puis suit leurs changements tant que l'écran est là. */
export function suivreRegles() {
  let change = false;
  const surReglages = (e: Event) => {
    change = true;
    setRegles((e as CustomEvent<Settings>).detail);
  };
  window.addEventListener(REGLAGES_CHANGES, surReglages);
  onCleanup(() => window.removeEventListener(REGLAGES_CHANGES, surReglages));
  // Sans réponse, les raccourcis d'origine servent.
  api.settings().then(
    (s) => change || setRegles(s),
    () => {},
  );
}

const trouver = (id: IdAction) => TOUTES.find((a) => a.id === id)!;
/** Les touches d'une action, telles qu'elles sont réglées et qu'on les dit. */
export const touchesVues = (id: IdAction): string => dite(touchesDe(trouver(id), regles()) ?? "");
/** Toutes ses combinaisons, telles qu'elles sont réglées. */
export const combinaisonsPour = (id: IdAction): string[] => combinaisonsDe(trouver(id), regles());

/** Le titre d'un bouton, avec son raccourci. */
export const avecTouches = (nom: string, id: IdAction) => `${nom} (${touchesVues(id)})`;
