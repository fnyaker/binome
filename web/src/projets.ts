// Les modèles de projet à cocher (docs/modeles-de-projet.md) : les cases, le
// dessin de l'aperçu, et de quoi défaire un ajout. Composer est au moteur.

import type { ProjectAgent, ProjectInfo, ProjectSettingsBody } from "./api";
import { MARGE, TETE } from "./cadres";
import type { NomIcone } from "./components/Icone";
import { overridesOf } from "./heritage";
import { iconeModele } from "./modeles";
import type { ElementJSON } from "./schema";
import type { Versions } from "./sync";
import { region, tr, trn } from "./langues/langue";

export interface OptionProjet {
  id: string;
  nom: string;
  description: string;
  /** Pré-cochée. */
  coche: boolean;
  /** Les noms des agents et des flux qu'elle ajoute, et les réglages qu'elle
   * allume, en mots. */
  agents: string[];
  flux: string[];
  reglages: string[];
  /** Ses sous-options ; elles n'en ont pas. */
  options: OptionProjet[];
}

export interface ModeleProjet {
  id: string;
  nom: string;
  version: number;
  description: string;
  /** Faux : gardé par l'humain, il s'efface. */
  livre: boolean;
  options: OptionProjet[];
}

/** Le modèle d'un projet et les options qu'il a reçues. */
export interface Recu {
  id: string;
  nom: string;
  version: number;
  options: string[];
  /** Les options prises à d'autres modèles, par id de modèle. */
  autres?: Record<string, string[]>;
}

export interface BoitePlan {
  x: number;
  y: number;
  w: number;
  h: number;
  /** Un cadre : son `plan` est ce qu'il contient, qui se pose à l'intérieur. */
  genre: "note" | "carte" | "canevas" | "cadre";
  plie?: boolean;
  titre: string;
  /** L'id du modèle de la carte. */
  modele: string | null;
  plan: Plan | null;
}

/** Le canevas qu'un modèle poserait, aux vraies places. */
export interface Plan {
  largeur: number;
  hauteur: number;
  boites: BoitePlan[];
}

export interface Apports {
  agents: string[];
  flux: string[];
  reglages: string[];
}

/** Ce que le moteur vient d'ajouter, et de quoi l'annuler. */
export interface Ajout extends Apports, Partial<Versions> {
  /** Leurs ids. */
  elements: string[];
}

// ---- Les cases ---------------------------------------------------------------

/** Chaque option et sous-option, dans l'ordre du modèle ; `chemin` la désigne. */
const toutes = (options: OptionProjet[]) =>
  options.flatMap((o) => [
    { chemin: o.id, option: o, parent: null as OptionProjet | null },
    ...o.options.map((s) => ({ chemin: `${o.id}/${s.id}`, option: s, parent: o as OptionProjet | null })),
  ]);

export const precochees = (options: OptionProjet[]): string[] =>
  toutes(options)
    .filter((t) => t.option.coche && t.parent?.coche !== false)
    .map((t) => t.chemin);

/** Les options de ce modèle que le projet a déjà. */
export const dejaPosees = (recu: Recu | null | undefined, modele: string | undefined): string[] =>
  (recu?.id === modele ? recu?.options : recu?.autres?.[modele!]) ?? [];

/** Coche ou décoche. Une sous-option vient avec son option, sauf si le projet
 * l'a déjà (`posees`) ; une option emporte les siennes. */
export function basculer(options: OptionProjet[], choisies: string[], chemin: string, posees: string[] = []): string[] {
  const parent = chemin.split("/")[0];
  const veut = (c: string) => {
    if (c === chemin) return !choisies.includes(chemin);
    if (choisies.includes(chemin)) return choisies.includes(c) && (!c.startsWith(`${chemin}/`) || posees.includes(chemin));
    return choisies.includes(c) || (c === parent && !posees.includes(parent));
  };
  return toutes(options)
    .map((t) => t.chemin)
    .filter(veut);
}

export const noms = (options: OptionProjet[], choisies: string[]): string[] =>
  toutes(options)
    .filter((t) => choisies.includes(t.chemin))
    .map((t) => (t.parent ? `${t.parent.nom} › ${t.option.nom}` : t.option.nom));

/** Les agents, les flux et les réglages que ces options apportent. */
export function apports(options: OptionProjet[], choisies: string[]): Apports {
  const prises = toutes(options).filter((t) => choisies.includes(t.chemin));
  const uniques = (cle: keyof Apports) => [...new Set(prises.flatMap((t) => t.option[cle]))];
  return { agents: uniques("agents"), flux: uniques("flux"), reglages: uniques("reglages") };
}

/** Les livrés, puis ceux que l'humain garde. */
export const ranger = (modeles: ModeleProjet[]): { titre: string; modeles: ModeleProjet[] }[] =>
  [
    { titre: tr("Livrés avec Binome"), modeles: modeles.filter((m) => m.livre) },
    { titre: tr("Gardés par toi"), modeles: modeles.filter((m) => !m.livre) },
  ].filter((g) => g.modeles.length > 0);

// ---- L'aperçu ----------------------------------------------------------------

/** Un cadre ne se compte pas ; ce qu'il contient, si. */
export function compterPlan(plan: Plan): Record<Exclude<BoitePlan["genre"], "cadre">, number> {
  const total = { carte: 0, note: 0, canevas: 0 };
  for (const b of plan.boites) {
    if (b.genre !== "cadre") total[b.genre]++;
    if (!b.plan) continue;
    const dedans = compterPlan(b.plan);
    for (const genre of ["carte", "note", "canevas"] as const) total[genre] += dedans[genre];
  }
  return total;
}

/** « a, b et c ». */
const enumerer = (mots: string[]) => new Intl.ListFormat(region()).format(mots);

/** Un compte, avec sa phrase ; zéro ne se dit pas. */
const sauf0 = (n: number, dire: (n: number) => string) => (n > 0 ? [dire(n)] : []);
const direApports = (a: Apports) => [
  ...sauf0(a.agents.length, (n) => trn(n, "{n} agent", "{n} agents")),
  ...sauf0(a.flux.length, (n) => trn(n, "{n} flux", "{n} flux")),
  ...sauf0(a.reglages.length, (n) => trn(n, "{n} réglage", "{n} réglages")),
];

/** Ce que le projet aura, en une ligne. */
export function resumer(plan: Plan, a: Apports): string {
  const total = compterPlan(plan);
  return (
    enumerer([
      ...sauf0(total.carte, (n) => trn(n, "{n} carte", "{n} cartes")),
      ...sauf0(total.note, (n) => trn(n, "{n} note", "{n} notes")),
      ...sauf0(total.canevas, (n) => trn(n, "{n} sous-canevas", "{n} sous-canevas")),
      ...direApports(a),
    ]) ||
    tr("Un canevas vide")
  );
}

export interface Feuille {
  nom: string;
  plan: Plan;
}

/** Le même plan, le contenu des cadres posé devant eux ; plié, un cadre n'a que
 * son titre. */
export function aplatir(plan: Plan): Plan {
  const boites = plan.boites.map((b) => ({ ...b, plan: b.plan && aplatir(b.plan) }));
  const cadres = boites.filter((b) => b.genre === "cadre");
  const dedans = cadres.flatMap((c) =>
    c.plie ? [] : (c.plan?.boites ?? []).map((b) => ({ ...b, x: b.x + c.x + MARGE, y: b.y + c.y + TETE + MARGE })),
  );
  return {
    ...plan,
    boites: [
      ...cadres.map((c) => ({ ...c, plan: null, h: c.plie ? TETE : c.h })),
      ...boites.filter((b) => b.genre !== "cadre"),
      ...dedans,
    ],
  };
}

/** Le canevas, puis chaque sous-canevas qui contient quelque chose. */
export function feuilles(plan: Plan): Feuille[] {
  const dedans = (p: Plan, chemin: string[]): Feuille[] =>
    p.boites.flatMap((b) =>
      b.plan && b.plan.boites.length > 0
        ? [{ nom: [...chemin, b.titre].join(" › "), plan: b.plan }, ...dedans(b.plan, [...chemin, b.titre])]
        : [],
    );
  const plat = aplatir(plan);
  return [{ nom: tr("Canevas principal"), plan: plat }, ...dedans(plat, [])];
}

/** La place d'une boîte dans son plan, quelle que soit la taille du dessin. */
export const placer = (b: BoitePlan, p: Plan) => ({
  left: `${(100 * b.x) / p.largeur}%`,
  top: `${(100 * b.y) / p.hauteur}%`,
  width: `${(100 * b.w) / p.largeur}%`,
  height: `${(100 * b.h) / p.hauteur}%`,
});

export function iconeBoite(b: BoitePlan): NomIcone {
  if (b.genre === "note" || b.genre === "cadre") return b.genre;
  return iconeModele({ id: b.modele ?? "", niveau: "livre", canevas: b.genre === "canevas" });
}

// ---- Ajouter à un projet, et défaire --------------------------------------------

/** Parmi des éléments posés, ceux à montrer : un sous-canevas posé montre son contenu. */
export function racines(elements: Record<string, ElementJSON>, ids: string[]): string[] {
  const la = ids.filter((id) => elements[id]);
  const cibles = la.map((id) => elements[id].target);
  return la.filter((id) => !cibles.includes(elements[id].canvas));
}

export function phraseAjout(options: string[], a: Apports): string {
  const plus = enumerer(direApports(a));
  const ajoute = options.join(", ");
  return plus ? tr("Ajouté : {options} ({plus}).", { options: ajoute, plus }) : tr("Ajouté : {options}.", { options: ajoute });
}

const nu = (nom: string) => nom.trim().toLowerCase();

/** Les agents voulus que le projet n'a pas et que l'ajout n'a pas créés : il
 * n'y a ni harness par défaut, ni premier agent dont reprendre le harness. */
export const agentsAbsents = (voulus: string[], presents: string[], crees: string[]): string[] =>
  voulus.filter((v) => ![...presents, ...crees].map(nu).includes(nu(v)));

export const direAbsents = (absents: string[]): string =>
  absents.length > 0
    ? trn(
        absents.length,
        "Agent pas créé : {noms}. Choisis d'abord un harness par défaut dans les Réglages.",
        "Agents pas créés : {noms}. Choisis d'abord un harness par défaut dans les Réglages.",
        { noms: enumerer(absents) },
      )
    : "";

/** Les agents que l'ajout a créés : le moteur ne reprend pas un nom déjà pris. */
export const agentsAjoutes = (avant: ProjectAgent[], apres: ProjectAgent[], ajoutes: string[]): ProjectAgent[] =>
  apres.filter((a) => !avant.some((b) => b.id === a.id) && ajoutes.includes(a.name));

/** Les réglages d'un projet tels quels, avec cette liste d'agents. */
export const avecAgents = (p: ProjectInfo, agents: ProjectAgent[]): ProjectSettingsBody => ({
  ...overridesOf(p),
  agents,
  accent: p.accent ?? null,
  extraFolders: p.extraFolders ?? [],
  mcpServers: p.mcpServers ?? [],
  workdir: p.workdir ?? null,
  archived: !!p.archived,
});
