// Un flux de travail vu de l'interface (docs/flux.md) : ses étapes, ses liens,
// et ce qu'on peut en dire sans le lancer. Miroir de `crates/binome-flux` ; la
// vérification, elle, est au moteur.

import type { Settings } from "../api";
import type { NomIcone } from "../components/Icone";
import type { ProjectJSON } from "../schema";

export type ReglageFlux = Extract<keyof Settings, "flowLimit" | "flowStepMinutes" | "flowMinutes" | "flowDepth" | "flowHistory" | "flowVersions">;

/** Les bornes du moteur (`binome_store::heritage`). */
export const BORNES_FLUX: Record<ReglageFlux, [min: number, max: number]> = {
  flowLimit: [1, 20],
  flowStepMinutes: [1, 1440],
  flowMinutes: [1, 1440],
  flowDepth: [1, 10],
  flowHistory: [1, 1000],
  flowVersions: [1, 500],
};

export type Sorte =
  | "depart"
  | "agent"
  | "modele"
  | "script"
  | "afficher"
  | "lire"
  | "publier"
  | "saisie"
  | "validation"
  | "condition"
  | "reunir"
  | "boucle"
  | "sous_flux"
  | "resultat";

export interface Champ {
  nom: string;
  type?: "texte" | "texte_long" | "nombre" | "case" | "choix" | "liste" | "json";
  aide?: string;
  facultatif?: boolean;
  choix?: string[];
}

export type Declencheur =
  | { genre: "commande" | "outil" | "avant_push" | "version_montree" | "apres_commit" | "appel_exterieur" }
  | { genre: "fin_de_tour"; agent?: string; renvois?: number }
  | { genre: "minuteur"; minutes?: number; heure?: string; jours?: number[] }
  | { genre: "evenement"; sujet: string }
  | { genre: "element"; element: string }
  | { genre: "fichier"; motif: string };

export interface Test {
  valeur?: string;
  test: string;
  attendu?: unknown;
}

export type Params = Record<string, unknown>;

export interface Noeud {
  id: string;
  sorte: Sorte;
  nom: string;
  x: number;
  y: number;
  params: Params;
}
export interface Lien {
  id: string;
  de: string;
  sortie: string;
  vers: string;
}
/** Un flux avec les ids de ses étapes, comme le moteur le donne et le lit. */
export interface Flux {
  nom: string;
  description: string;
  noeuds: Noeud[];
  liens: Lien[];
}
/** Un flux du projet, avec ce que Binome en retient. */
export interface Fiche extends Flux {
  id: string;
  actif: boolean;
  /** L'agent qui l'a écrit ; vide : l'humain. */
  auteur: string;
  auteurNom: string;
  aValider: boolean;
}

export interface Probleme {
  noeud?: string;
  champ?: string;
  texte: string;
  grave: boolean;
}

interface Description {
  nom: string;
  icone: NomIcone;
  /** Ce qu'elle fait, dans le choix d'une étape. */
  aide: string;
}

export const SORTES: Record<Sorte, Description> = {
  depart: { nom: "Départ", icone: "lecture", aide: "Ce que le flux demande et ce qui le lance" },
  agent: { nom: "Agent", icone: "agent", aide: "Un agent travaille avec ses outils, puis répond" },
  modele: { nom: "Modèle", icone: "idee", aide: "Un modèle lit un texte et répond, sans outil" },
  script: { nom: "Script", icone: "code", aide: "Une commande, du Python, du JavaScript, du Rust ou des recettes" },
  condition: { nom: "Condition", icone: "bifurcation", aide: "Deux chemins, selon une valeur" },
  boucle: { nom: "Boucle", icone: "recharger", aide: "Recommencer un nombre de fois, ou pour chaque élément" },
  reunir: { nom: "Réunir", icone: "reunion", aide: "Attendre que plusieurs branches aient fini" },
  sous_flux: { nom: "Autre flux", icone: "flux", aide: "Lancer un autre flux du projet" },
  saisie: { nom: "Question", icone: "crayon", aide: "Attendre que tu remplisses quelques champs" },
  validation: { nom: "Accord", icone: "bouclier", aide: "Attendre que tu acceptes ou refuses" },
  afficher: { nom: "Écrire", icone: "note", aide: "Poser une note, ou écrire dans un élément du canevas" },
  lire: { nom: "Lire", icone: "document", aide: "Un élément du canevas, un document ou un fichier" },
  publier: { nom: "Prévenir les cartes", icone: "cloche", aide: "Publier un événement que des cartes écoutent" },
  resultat: { nom: "Résultat", icone: "arrivee", aide: "Finir le flux et rendre une valeur" },
};

/** Le choix d'une étape, par famille. */
export const FAMILLES: { titre: string; sortes: Sorte[] }[] = [
  { titre: "Travailler", sortes: ["agent", "modele", "script", "sous_flux"] },
  { titre: "Décider", sortes: ["condition", "boucle", "reunir"] },
  { titre: "Te demander", sortes: ["saisie", "validation"] },
  { titre: "Le canevas", sortes: ["afficher", "lire", "publier"] },
  { titre: "Finir", sortes: ["resultat"] },
];

const SORTIES: Partial<Record<Sorte, string[]>> = {
  depart: ["sortie"],
  reunir: ["sortie"],
  condition: ["oui", "non"],
  validation: ["accepte", "refuse", "erreur"],
  boucle: ["encore", "fini"],
  resultat: [],
};
export const sorties = (sorte: Sorte): string[] => SORTIES[sorte] ?? ["sortie", "erreur"];

const LIBELLES: Record<string, string> = {
  sortie: "Ensuite",
  erreur: "En cas d'échec",
  oui: "Oui",
  non: "Non",
  accepte: "Accepté",
  refuse: "Refusé",
  encore: "Chaque tour",
  fini: "Fini",
};
export const libelleSortie = (sortie: string): string => LIBELLES[sortie] ?? sortie;

const ACCENTS: Record<string, string> = { à: "a", â: "a", ä: "a", é: "e", è: "e", ê: "e", ë: "e", î: "i", ï: "i", ô: "o", ö: "o", ù: "u", û: "u", ü: "u", ç: "c" };

/** Un nom tel que les gabarits, les commandes et les outils l'écrivent
 * (`binome_core::modeles::identifiant`). */
export function identifiant(nom: string): string {
  return nom
    .toLowerCase()
    .replace(/[àâäéèêëîïôöùûüç]/g, (c) => ACCENTS[c])
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-/, "")
    .slice(0, 40)
    .replace(/-$/, "");
}

// ---- Lire le document ------------------------------------------------------

export interface FluxJSON {
  nom?: string;
  description?: string;
  actif?: boolean;
  auteur?: string;
  auteurNom?: string;
  aValider?: boolean;
  noeuds?: Record<string, Partial<Omit<Noeud, "id">>>;
  liens?: Record<string, Partial<Omit<Lien, "id">>>;
}

function lire(id: string, f: FluxJSON): Fiche {
  const noeuds = Object.entries(f.noeuds ?? {})
    .filter(([, n]) => n.sorte! in SORTES)
    .map(([id, n]) => ({ id, sorte: n.sorte!, nom: n.nom ?? "", x: n.x ?? 0, y: n.y ?? 0, params: n.params ?? {} }))
    .sort((a, b) => a.x - b.x || a.y - b.y);
  const connu = (id: string | undefined) => noeuds.some((n) => n.id === id);
  return {
    id,
    nom: f.nom ?? "",
    description: f.description ?? "",
    noeuds,
    // Une étape retirée pendant qu'un autre la reliait laisse un lien sans bout.
    liens: Object.entries(f.liens ?? {})
      .filter(([, l]) => connu(l.de) && connu(l.vers))
      .map(([id, l]) => ({ id, de: l.de!, sortie: l.sortie ?? "sortie", vers: l.vers! })),
    actif: f.actif !== false,
    auteur: f.auteur ?? "",
    auteurNom: f.auteurNom ?? "",
    aValider: f.aValider === true,
  };
}

export function fluxDe(projet: Pick<ProjectJSON, "flux">, id: string): Fiche | null {
  const f = projet.flux?.[id];
  return f ? lire(id, f) : null;
}

/** Les flux du projet, par nom. */
export function listerFlux(projet: Pick<ProjectJSON, "flux">): Fiche[] {
  return Object.entries(projet.flux ?? {})
    .map(([id, f]) => lire(id, f))
    .sort((a, b) => a.nom.localeCompare(b.nom, "fr") || a.id.localeCompare(b.id));
}

/** Cette carte montre-t-elle les flux du projet ? */
export const estCarteFlux = (el: { manifeste?: unknown }): boolean =>
  (el.manifeste as { editeurFlux?: unknown } | null | undefined)?.editeurFlux === true;

/** La question d'un flux que pose cette carte. */
export function questionDe(el: { manifeste?: unknown }): { execution: string; etape: string } | null {
  const d = (el.manifeste as { demandeFlux?: { execution?: unknown; etape?: unknown } } | null | undefined)?.demandeFlux;
  return typeof d?.execution === "string" && typeof d.etape === "string" ? { execution: d.execution, etape: d.etape } : null;
}

/** Une carte que l'interface dessine pour les flux : leur liste, ou une question. */
export const estDesFlux = (el: { manifeste?: unknown }): boolean => estCarteFlux(el) || questionDe(el) !== null;

/** Le flux seul, tel que le moteur le lit : pour le vérifier, le garder, le copier. */
export const nu = ({ nom, description, noeuds, liens }: Flux): Flux => ({ nom, description, noeuds, liens });

// ---- Ce qu'on en dit -------------------------------------------------------

const texte = (v: unknown): string => (typeof v === "string" ? v.trim() : "");
const listeDe = <T>(v: unknown): T[] => (Array.isArray(v) ? (v as T[]) : []);
const premiereLigne = (t: string): string => t.split("\n").find((l) => l.trim() !== "")?.trim() ?? "";

export const champsDe = (n: Pick<Noeud, "params">): Champ[] => listeDe<Champ>(n.params.champs);
export const testsDe = (n: Pick<Noeud, "params">): Test[] => listeDe<Test>(n.params.tests);
export const depart = (f: Flux): Noeud | undefined => f.noeuds.find((n) => n.sorte === "depart");
/** Ce que le flux demande au lancement. */
export const entreeDe = (f: Flux): Champ[] => champsDe(depart(f) ?? { params: {} });
export const declencheursDe = (f: Flux): Declencheur[] => listeDe<Declencheur>(depart(f)?.params.declencheurs);

export const LANGAGES = [
  { valeur: "shell", libelle: "Shell" },
  { valeur: "python", libelle: "Python" },
  { valeur: "javascript", libelle: "JavaScript" },
  { valeur: "rust", libelle: "Rust" },
  { valeur: "recette", libelle: "Recettes du projet" },
  { valeur: "image", libelle: "Fabriquer les images des services" },
  { valeur: "services", libelle: "Lancer les services" },
];

/** Ces scripts s'écrivent en code ; les autres nomment des recettes. */
export const estDuCode = (n: Pick<Noeud, "params">): boolean => !["recette", "image", "services"].includes(texte(n.params.langage));

/** Une étape toute réglée, à enchaîner avec d'autres : du code à l'avis. */
export interface Morceau extends Description {
  /** Ce qu'il fait, dans le choix d'une étape ; `nom` est celui de l'étape. */
  titre: string;
  sorte: Sorte;
  params: Params;
}

export const MORCEAUX: Morceau[] = [
  {
    nom: "Compiler",
    titre: "Compiler",
    icone: "code",
    aide: "La recette « construire » du projet",
    sorte: "script",
    params: { langage: "recette", code: "construire", delai: 3600 },
  },
  {
    nom: "Images",
    titre: "Fabriquer les images",
    icone: "code",
    aide: "Celles du fichier Compose, sans rien lancer",
    sorte: "script",
    params: { langage: "image", delai: 3600 },
  },
  {
    nom: "Déployer",
    titre: "Déployer sur ce PC",
    icone: "lecture",
    aide: "Lance les services, rend leur adresse et leur état",
    sorte: "script",
    params: { langage: "services", delai: 3600 },
  },
  {
    nom: "Avis",
    titre: "Demander l'avis",
    icone: "bouclier",
    aide: "Tu regardes l'aperçu, puis tu acceptes ou refuses",
    sorte: "validation",
    params: { texte: "Regarde l'aperçu : le résultat te va ?", apercu: "montrer" },
  },
];

/** Les réglages d'un morceau posé après `depuis` : l'avis porte sur ce qui vient
 * d'être déployé. */
export const paramsDuMorceau = (m: Morceau, depuis: Noeud | undefined): Params =>
  m.sorte === "validation" && depuis?.params.langage === "services"
    ? { ...m.params, apercu: `{{ ${identifiant(depuis.nom)}.sortie.recette }}` }
    : m.params;

/** Les recettes d'une étape, une par ligne, avec `nom` en plus. */
export const ajouterRecette = (code: string, nom: string): string => [...lignesDe(code), nom].join("\n");
/** Celles du projet que l'étape ne lance pas encore ; publier ne part pas d'un flux. */
export const autresRecettes = (code: string, projet: string[]): string[] => {
  const la = lignesDe(code).map((l) => l.replace(/\s*\?+$/, ""));
  return projet.filter((nom) => nom !== "deployer" && !la.includes(nom));
};
const lignesDe = (code: string) => code.split("\n").map((l) => l.trim()).filter(Boolean);

/** Les tests d'une condition ; `attend` : comparent à une valeur. */
export const TESTS: { valeur: string; libelle: string; attend: boolean }[] = [
  { valeur: "est", libelle: "est", attend: true },
  { valeur: "n_est_pas", libelle: "n'est pas", attend: true },
  { valeur: "contient", libelle: "contient", attend: true },
  { valeur: "ne_contient_pas", libelle: "ne contient pas", attend: true },
  { valeur: "plus_grand", libelle: "est plus grand que", attend: true },
  { valeur: "plus_petit", libelle: "est plus petit que", attend: true },
  { valeur: "est_vrai", libelle: "est vrai", attend: false },
  { valeur: "est_faux", libelle: "est faux", attend: false },
  { valeur: "est_vide", libelle: "est vide", attend: false },
  { valeur: "n_est_pas_vide", libelle: "n'est pas vide", attend: false },
];
export const attend = (test: string): boolean => TESTS.find((t) => t.valeur === test)?.attend ?? true;

export const JOURS = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];

/** « jours », « du lundi au vendredi », « lundi, jeudi ». */
export function direJours(jours: number[] = []): string {
  const l = [...new Set(jours)].sort((a, b) => a - b);
  if (l.length === 0 || l.length === 7) return "tous les jours";
  const suite = l.length > 2 && l.at(-1)! - l[0] === l.length - 1;
  const nom = (j: number) => JOURS[j - 1];
  return suite ? `du ${nom(l[0])} au ${nom(l.at(-1)!)}` : `le ${l.map(nom).join(", ")}`;
}

/** Ce qui lance le flux, en quelques mots. `titre` nomme un élément du canevas. */
export function direDeclencheur(d: Declencheur, flux: string, titre: (element: string) => string): string {
  switch (d.genre) {
    case "commande":
      return `/${identifiant(flux)}`;
    case "outil":
      return "appel d'un agent";
    case "avant_push":
      return "avant d'envoyer du code";
    case "version_montree":
      return "version montrée";
    case "apres_commit":
      return "après un commit";
    case "appel_exterieur":
      return "appel de l'extérieur";
    case "fin_de_tour":
      return `fin du tour ${d.agent ? `de ${d.agent}` : "d'un agent"}`;
    case "minuteur":
      return d.heure ? `${direJours(d.jours)} à ${d.heure}` : `toutes les ${d.minutes ?? "?"} min`;
    case "evenement":
      return `événement ${d.sujet || "?"}`;
    case "element":
      return `« ${titre(d.element)} » change`;
    case "fichier":
      return `fichier ${d.motif || "?"} change`;
    default:
      return "déclencheur inconnu";
  }
}

/** Ce que chaque déclencheur met dans `entree`, comme `binome_flux::declencheurs`. */
export const APPORTE: Record<string, string[]> = {
  commande: ["agent"],
  outil: ["agent"],
  fin_de_tour: ["agent", "demande", "reponse"],
  avant_push: ["agent", "depot", "distant", "branche", "commits", "fichiers", "diff"],
  version_montree: ["agent", "version", "recette", "question", "demande"],
  apres_commit: ["agent", "auteur", "commit", "titre", "message", "branche", "fichiers", "diff"],
  appel_exterieur: ["corps"],
  minuteur: ["date"],
  evenement: ["sujet", "donnees", "auteur"],
  element: ["element", "titre", "texte"],
  fichier: ["fichiers"],
};

/** Ce que montre une étape sous son nom ; vide : rien n'est encore réglé. */
export function resumeEtape(n: Noeud, titre: (element: string) => string, flux: string): string {
  const p = n.params;
  switch (n.sorte) {
    case "depart": {
      const noms = champsDe(n).map((c) => c.nom);
      const quand = listeDe<Declencheur>(p.declencheurs).map((d) => direDeclencheur(d, flux, titre)).join(", ");
      const dit = [quand && quand[0].toUpperCase() + quand.slice(1), noms.length > 0 && `Demande ${noms.join(", ")}`].filter(Boolean);
      return dit.join(". ") || "Quand tu le lances";
    }
    case "agent": {
      const qui = p.neuf === true ? `Agent jetable${texte(p.agent) && `, comme ${texte(p.agent)}`}` : texte(p.agent);
      const ou = p.copie === true ? "dans sa copie" : "";
      return [[qui, ou].filter(Boolean).join(", "), premiereLigne(texte(p.consigne))].filter(Boolean).join(" : ");
    }
    case "modele":
      return [texte(p.modele) || texte(p.harness), premiereLigne(texte(p.consigne) || texte(p.texte))].filter(Boolean).join(" : ");
    case "script":
      if (p.langage === "image") return "Fabrique les images des services";
      if (p.langage === "services") return texte(p.code) ? `Lance les services de « ${texte(p.code)} »` : "Lance les services";
      return premiereLigne(texte(p.code).replace(/^\s*(#|\/\/).*$/gm, ""));
    case "afficher":
      return texte(p.element) ? `Dans « ${titre(texte(p.element))} »` : texte(p.titre) || premiereLigne(texte(p.texte));
    case "lire":
      return texte(p.element) ? `« ${titre(texte(p.element))} »` : texte(p.document) || texte(p.fichier);
    case "publier":
      return texte(p.sujet);
    case "saisie":
    case "validation":
      return premiereLigne(texte(p.texte)) || champsDe(n).map((c) => c.nom).join(", ");
    case "condition":
      return direTests(n);
    case "boucle":
      return texte(p.liste) ? `Pour chaque élément de ${texte(p.liste)}` : `${typeof p.tours === "number" ? p.tours : 10} tours au plus`;
    case "sous_flux":
      return texte(p.flux);
    case "resultat":
      return [p.refus === true ? "Refuse" : "", premiereLigne(texte(p.valeur))].filter(Boolean).join(" : ") || "La dernière réponse";
    case "reunir":
      return "Attend toutes les branches";
  }
}

function direTests(n: Noeud): string {
  const dire = (t: Test) =>
    [t.valeur || "la réponse d'avant", TESTS.find((x) => x.valeur === t.test)?.libelle, attend(t.test) ? String(t.attendu ?? "") : ""]
      .filter(Boolean)
      .join(" ");
  return testsDe(n).map(dire).join(n.params.un_seul === true ? " ou " : " et ");
}

// ---- Les valeurs citées ----------------------------------------------------

/** Les étapes qui peuvent s'être exécutées avant celle-ci, dans l'ordre. */
export function avant(f: Flux, id: string): Noeud[] {
  const vus = new Set<string>();
  const pile = [id];
  while (pile.length > 0) {
    const ici = pile.pop()!;
    for (const l of f.liens) {
      if (l.vers === ici && !vus.has(l.de)) {
        vus.add(l.de);
        pile.push(l.de);
      }
    }
  }
  return f.noeuds.filter((n) => vus.has(n.id));
}

export interface Valeur {
  /** Ce qu'on insère : `{{ juge.sortie }}`. */
  cite: string;
  libelle: string;
}

/** Ce qu'une étape peut citer, par origine : l'étape d'avant, le lancement,
 * puis chaque étape qui la précède, la plus proche d'abord. */
export function valeurs(f: Flux, id: string): { titre: string; valeurs: Valeur[] }[] {
  const v = (chemin: string, libelle: string): Valeur => ({ cite: `{{ ${chemin} }}`, libelle });
  const entree = [...new Set([...entreeDe(f).map((c) => c.nom), ...declencheursDe(f).flatMap((d) => APPORTE[d.genre] ?? [])])];
  const etapes = avant(f, id)
    .filter((n) => n.sorte !== "depart" && n.id !== id)
    .reverse()
    .map((n) => {
      const s = identifiant(n.nom);
      const dedans =
        n.sorte === "boucle"
          ? [v(`${s}.sortie.tour`, "le numéro du tour"), v(`${s}.sortie.element`, "l'élément du tour"), v(`${s}.sortie.resultats`, "tous les résultats")]
          : n.sorte === "validation"
            ? [v(`${s}.sortie.commentaire`, "ton commentaire")]
            : champsDe(n).map((c) => v(`${s}.sortie.${c.nom}`, c.nom));
      const echoue = sorties(n.sorte).includes("erreur") && f.liens.some((l) => l.de === n.id && l.sortie === "erreur");
      return {
        titre: n.nom,
        valeurs: [v(`${s}.sortie`, "tout ce qu'elle donne"), ...dedans, ...(echoue ? [v(`${s}.erreur`, "pourquoi elle a échoué")] : [])],
      };
    });
  return [
    { titre: "Juste avant", valeurs: [v("precedent", "ce que donne l'étape d'avant")] },
    { titre: "Au lancement", valeurs: entree.map((nom) => v(`entree.${nom}`, nom)) },
    ...etapes,
  ].filter((g) => g.valeurs.length > 0);
}

/** Les textes de `v` où l'étape `de` est citée la citent sous le nom `vers`. */
export function renommerCitations<T>(v: T, de: string, vers: string): T {
  if (typeof v === "string")
    return v.replace(/\{\{([^{}]*)\}\}/g, (tout, dedans: string) => {
      const [, blanc, nom, reste] = /^(\s*)([^.]*?)(\s*(?:\..*)?)$/s.exec(dedans)!;
      return identifiant(nom) === identifiant(de) ? `{{${blanc}${identifiant(vers)}${reste}}}` : tout;
    }) as T;
  if (Array.isArray(v)) return v.map((x) => renommerCitations(x, de, vers)) as T;
  if (typeof v === "object" && v !== null)
    return Object.fromEntries(Object.entries(v).map(([c, x]) => [c, renommerCitations(x, de, vers)])) as T;
  return v;
}

/** Un nom pris par aucune étape : « Agent », puis « Agent 2 »… */
export function nomLibre(voulu: string, pris: string[]): string {
  const slugs = pris.map(identifiant);
  let nom = voulu;
  for (let i = 2; slugs.includes(identifiant(nom)); i++) nom = `${voulu} ${i}`;
  return nom;
}

/** Ce qu'une étape neuve a déjà de réglé. */
export function paramsNeufs(sorte: Sorte, agent: string | undefined): Params {
  switch (sorte) {
    case "agent":
      return agent ? { agent } : {};
    case "script":
      return { langage: "shell" };
    case "saisie":
      return { champs: [{ nom: "reponse", type: "texte_long" }], carte: true };
    case "condition":
      return { tests: [{ valeur: "", test: "contient", attendu: "" }] };
    case "boucle":
      return { tours: 3 };
    case "publier":
      return { portee: "projet" };
    default:
      return {};
  }
}

/** Le flux d'un modèle prêt à partir : une étape sans agent, ou dont l'agent
 * n'est pas dans le projet, reçoit le premier (`binome_flux::livres::confier`). */
export function confier(f: Flux, agents: string[]): Flux {
  if (agents.length === 0) return f;
  const connus = agents.map((a) => a.toLowerCase());
  const sans = (n: Noeud) => n.sorte === "agent" && !texte(n.params.harness) && !connus.includes(texte(n.params.agent).toLowerCase());
  return { ...f, noeuds: f.noeuds.map((n) => (sans(n) ? { ...n, params: { ...n.params, agent: agents[0] } } : n)) };
}

/** Un flux neuf : un départ relié à un agent. */
export function fluxNeuf(nom: string, agent: string | undefined): Flux {
  return {
    nom,
    description: "",
    noeuds: [
      { id: "depart", sorte: "depart", nom: "Départ", x: 0, y: 0, params: { champs: [{ nom: "demande", type: "texte_long" }] } },
      {
        id: "agent",
        sorte: "agent",
        nom: "Travail",
        x: 300,
        y: 0,
        params: { ...paramsNeufs("agent", agent), consigne: "{{ entree.demande }}" },
      },
    ],
    liens: [{ id: "lien", de: "depart", sortie: "sortie", vers: "agent" }],
  };
}

/** Ce qu'une étape cite, à remplir pour l'essayer seule. */
export interface Source {
  /** `entree.sujet`, `precedent`, ou le nom d'une étape. */
  cle: string;
  libelle: string;
}

function citees(v: unknown): string[][] {
  if (typeof v === "string") return [...v.matchAll(/\{\{([^{}]*)\}\}/g)].map((m) => m[1].split(".").map((c) => c.trim()));
  if (typeof v === "object" && v !== null) return Object.values(v).flatMap(citees);
  return [];
}

export function sources(f: Flux, n: Noeud): Source[] {
  const out = new Map<string, Source>();
  const noter = (cle: string, libelle: string) => out.set(cle, { cle, libelle });
  const chemins = Object.entries(n.params).flatMap(([cle, v]) => (cle === "code" ? [] : citees(v)));
  // Un script sans entrée, un test sans valeur, un résultat vide prennent l'étape d'avant.
  const precedent =
    (n.sorte === "script" && !texte(n.params.entree)) || testsDe(n).some((t) => !texte(t.valeur)) || (n.sorte === "resultat" && !texte(n.params.valeur));
  for (const [racine, champ] of chemins) {
    const s = identifiant(racine);
    const etape = f.noeuds.find((e) => identifiant(e.nom) === s);
    if (s === "entree" && champ) noter(`entree.${champ}`, `Au lancement : ${champ}`);
    else if (s === "precedent") noter("precedent", "L'étape d'avant");
    else if (etape) noter(etape.nom, `Donné par « ${etape.nom} »`);
  }
  if (precedent) noter("precedent", "L'étape d'avant");
  return [...out.values()];
}

/** Un texte tapé : sa valeur s'il est du JSON, sinon lui-même. */
export function enValeur(t: string): unknown {
  try {
    return JSON.parse(t);
  } catch {
    return t;
  }
}

/** Les exemples tapés, par source, dans la forme que le moteur attend. */
export function exemple(valeurs: Record<string, string>): { entree: Params; precedent: unknown; etapes: Params } {
  const out = { entree: {} as Params, precedent: null as unknown, etapes: {} as Params };
  for (const [cle, t] of Object.entries(valeurs)) {
    if (cle === "precedent") out.precedent = enValeur(t);
    else if (cle.startsWith("entree.")) out.entree[cle.slice("entree.".length)] = enValeur(t);
    else out.etapes[cle] = enValeur(t);
  }
  return out;
}
