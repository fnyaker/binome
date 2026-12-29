// La carte Code vue de l'interface (docs/code.md) : les types du moteur (§ 5)
// et ce qui se calcule sans la page.

import { SANS_NOM, localActor } from "./api";
import type { Evenement } from "./cartes/pont-carte";
import type { ContextItem } from "./chat";
import { blocs, lignes } from "./differences";
import type { AgentNomme } from "./notifier";
import { nomJour } from "./quand";
import type { MessageBus } from "./sync";
import { region, tr, trn } from "./langues/langue";

export interface Auteur {
  sorte: "agent" | "humain" | "dehors";
  id: string | null;
  nom: string;
}
export type Genre = "cree" | "modifie" | "supprime";
export interface Changement {
  chemin: string;
  genre: Genre;
  plus: number;
  moins: number;
  /** Le contenu est gardé : il se montre et se remet. */
  garde: boolean;
}
export interface Version {
  id: number;
  quand: string;
  auteur: Auteur;
  /** L'id du message de l'agent. */
  message: string | null;
  titre: string;
  fichiers: Changement[];
}
export type SorteFichier = "texte" | "image" | "binaire" | "gros" | null;
export interface Entree {
  nom: string;
  chemin: string;
  dossier: boolean;
  ecriture: boolean;
  taille: number;
  sorte: SorteFichier;
}
export interface Fichier {
  chemin: string;
  texte: string | null;
  empreinte: string;
  ecriture: boolean;
  sorte: SorteFichier;
  dernier: Auteur | null;
}
export interface Paire {
  avant: string | null;
  apres: string | null;
  garde: boolean;
}
export interface Proposition {
  id: number;
  chemin: string;
  commentaire: string;
  agent: string;
  etat: "attente" | "appliquee" | "refusee" | "retiree";
  reponse: string | null;
  quand: string;
  plus: number;
  moins: number;
}
export interface FichierGit {
  chemin: string;
  genre: Genre | "renomme" | "conflit";
  de: string | null;
}
export interface Commit {
  id: string;
  titre: string;
  auteur: string;
  quand: string;
  pousse: boolean;
}
export interface Identite {
  nom: string;
  email: string;
}
export interface EtatGit {
  etat: "absent" | "pret" | "erreur";
  raison: string | null;
  branche: string | null;
  branches: string[];
  distant: { nom: string; adresse: string } | null;
  /** La branche du distant que suit celle-ci (`origin/main`). */
  suivie: string | null;
  avance: number;
  retard: number;
  fichiers: FichierGit[];
  commits: Commit[];
  identite: Identite | null;
}
/** Le texte dont part une modification, et son empreinte. */
export interface Base {
  texte: string;
  empreinte: string;
}
/** Ce que le moteur annonce ; `fichiers` nul : beaucoup, tout relire. */
export interface EvenementCode {
  type: "code";
  fichiers: string[] | null;
  versions: boolean;
  git: boolean;
  propositions: boolean;
  /** Une copie de travail a changé ; absent : non. */
  copies?: boolean;
  /** Les fichiers réservés ont changé ; absent : non. */
  reserves?: boolean;
}

// ---- La carte ---------------------------------------------------------------

/** Cette carte est-elle la carte Code ? */
export function estCode(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { code?: unknown } | null | undefined)?.code === true;
}

/** La carte Code où ouvrir un fichier : celle du canevas affiché d'abord. */
export function carteCode(elements: Record<string, { canvas: string; manifeste?: unknown }>, canevas: string): string | null {
  const ids = Object.keys(elements).filter((id) => estCode(elements[id]));
  return ids.find((id) => elements[id].canvas === canevas) ?? ids[0] ?? null;
}

// ---- Chemins ----------------------------------------------------------------

export const nomDe = (chemin: string): string => chemin.slice(chemin.lastIndexOf("/") + 1);
export const dossierDe = (chemin: string): string => chemin.slice(0, Math.max(0, chemin.lastIndexOf("/")));
export const joindre = (dossier: string, nom: string): string => (dossier ? `${dossier}/${nom}` : nom);

const SUPPLEMENTAIRE = "/dossiers/";

/** Les dossiers à déplier pour voir ce fichier, du plus haut au plus bas. */
export function dossiersVers(chemin: string): string[] {
  const out: string[] = [];
  for (let d = dossierDe(chemin); d !== "" && d !== "/dossiers"; d = dossierDe(d)) out.unshift(d);
  return out;
}

/** Le chemin d'un fichier tel que l'humain le tape, ou ce qui ne va pas. */
export function cheminSaisi(brut: string): { chemin: string } | { erreur: string } {
  const texte = brut.trim();
  const noms = texte.split("/").filter((n) => n !== "" && n !== ".");
  if (noms.length === 0) return { erreur: tr("Donne un nom au fichier.") };
  if (noms.includes("..")) return { erreur: tr("« .. » ne marche pas ici : écris le chemin depuis le dossier du projet.") };
  if (texte.endsWith("/")) return { erreur: tr("Il manque le nom du fichier après « {texte} ».", { texte }) };
  if (!texte.startsWith("/")) return { chemin: noms.join("/") };
  if (!texte.startsWith(SUPPLEMENTAIRE) || noms.length < 3)
    return { erreur: tr("Le chemin part du dossier du projet, ou de /dossiers/<nom>.") };
  return { chemin: `/${noms.join("/")}` };
}

const ORDRE = new Intl.Collator(region(), { numeric: true });

/** Les dossiers d'abord, puis par nom. */
export const trier = (l: Entree[]): Entree[] =>
  [...l].sort((a, b) => Number(b.dossier) - Number(a.dossier) || ORDRE.compare(a.nom, b.nom));

/** Un chemin trop long perd ses dossiers du milieu ; le nom reste entier. */
export function couper(chemin: string, max: number): string {
  if (chemin.length <= max || !chemin.includes("/")) return chemin;
  const noms = chemin.split("/");
  const court = `${noms[0]}/…/${noms.slice(-2).join("/")}`;
  return noms.length > 3 && court.length <= max ? court : `…/${noms.at(-1)}`;
}

export type Langue = "rust" | "python" | "markdown" | "ts" | "tsx" | "js" | "jsx" | "json" | "css" | "html";

const LANGUES: Record<string, Langue> = {
  rs: "rust",
  py: "python",
  pyi: "python",
  md: "markdown",
  markdown: "markdown",
  ts: "ts",
  mts: "ts",
  tsx: "tsx",
  js: "js",
  mjs: "js",
  cjs: "js",
  jsx: "jsx",
  json: "json",
  webmanifest: "json",
  css: "css",
  html: "html",
  htm: "html",
  svg: "html",
  xml: "html",
  vue: "html",
};

/** Le langage d'un fichier, d'après son extension. */
export function langueDe(chemin: string): Langue | null {
  const nom = nomDe(chemin);
  const point = nom.lastIndexOf(".");
  return (point > 0 && LANGUES[nom.slice(point + 1).toLowerCase()]) || null;
}

/** « 12 o », « 1,5 Kio », « 3,2 Mio ». */
export function taille(octets: number): string {
  const [n, unite] = octets < 1024 ? [octets, tr("o||octets")] : octets < 1024 ** 2 ? [octets / 1024, tr("Kio")] : [octets / 1024 ** 2, tr("Mio")];
  return `${n.toLocaleString(region(), { maximumFractionDigits: 1 })} ${unite}`;
}

// ---- Citer ------------------------------------------------------------------

/** Ce qu'un message emporte d'un passage. */
const PASSAGE_MAX = 4000;

/** « src/a.rs:L10-24 ». */
export const citation = (chemin: string, de: number, a: number): string => `${chemin}:L${de}${a > de ? `-${a}` : ""}`;

export function lireCitation(titre: string): { chemin: string; de: number; a: number } | null {
  const m = /^(.+):L(\d+)(?:-(\d+))?$/.exec(titre);
  return m && { chemin: m[1], de: Number(m[2]), a: Number(m[3] ?? m[2]) };
}

/** Les lignes `de` à `a` d'un fichier, à joindre à un message. */
export function citer(chemin: string, texte: string, de: number, a: number): ContextItem {
  const id = citation(chemin, de, a);
  const passage = lignes(texte).slice(de - 1, a).join("\n");
  const text = passage.length > PASSAGE_MAX ? tr("{passage}\n… (passage coupé)", { passage: passage.slice(0, PASSAGE_MAX) }) : passage;
  return { id, kind: "code", title: id, text };
}

export const compteLignes = (de: number, a: number): string => (a > de ? tr("Lignes {de} à {a}", { de, a }) : tr("Ligne {de}", { de }));

// ---- Auteurs et versions ----------------------------------------------------

/** L'auteur est `moi` ; une version sans nom est à qui regarde. */
export const estMoi = (a: Auteur, moi?: string): boolean =>
  a.sorte === "humain" && [moi ?? localActor().name, SANS_NOM, ""].includes(a.nom);

/** Le nom d'un auteur vu de `moi`. */
export function auteurDe(a: Auteur, moi?: string): string {
  if (a.sorte === "humain") return estMoi(a, moi) ? tr("Toi") : a.nom;
  if (a.sorte === "dehors") return tr("Hors de Binome");
  return a.id === null ? tr("Plusieurs agents") : a.nom;
}

/** L'agent à qui parler d'un fichier : le dernier qui l'a changé, sinon celui
 * par défaut. */
export function destinataire(dernier: Auteur | null, agents: AgentNomme[]): string {
  const connu = dernier?.sorte === "agent" && agents.some((a) => a.id === dernier.id);
  return (connu ? dernier.id : agents[0]?.id) ?? "";
}

export const GENRES: Record<FichierGit["genre"], { lettre: string; mot: string }> = {
  cree: { lettre: "A", mot: tr("créé") },
  modifie: { lettre: "M", mot: tr("modifié") },
  supprime: { lettre: tr("S||lettre de « supprimé »"), mot: tr("supprimé") },
  renomme: { lettre: "R", mot: tr("renommé") },
  conflit: { lettre: "C", mot: tr("en conflit") },
};

/** Ce que fait une version : le nom de son fichier, ou combien elle en a. */
export function bilan(l: Changement[]): { fichiers: string; plus: number; moins: number } {
  return {
    fichiers: l.length === 1 ? nomDe(l[0].chemin) : trn(l.length, "{n} fichier", "{n} fichiers"),
    plus: l.reduce((s, c) => s + c.plus, 0),
    moins: l.reduce((s, c) => s + c.moins, 0),
  };
}

/** Les versions rangées par jour, dans l'ordre reçu. */
export function parJour<T extends { quand: string }>(l: T[], maintenant: number): { jour: string; versions: T[] }[] {
  const out: { jour: string; versions: T[] }[] = [];
  for (const v of l) {
    const jour = nomJour(new Date(v.quand), maintenant);
    if (out.at(-1)?.jour === jour) out.at(-1)!.versions.push(v);
    else out.push({ jour, versions: [v] });
  }
  return out;
}

/** La première page relue, suivie des plus anciennes déjà chargées. Si rien ne
 * les relie, il peut en manquer entre les deux : on ne garde que la page. */
export function recentes(page: Version[], connues: Version[]): Version[] {
  const derniere = page.at(-1)?.id;
  return connues.some((v) => v.id === derniere) ? [...page, ...connues.filter((v) => v.id < derniere!)] : page;
}

// ---- En direct --------------------------------------------------------------

export const concerne = (e: EvenementCode, chemin: string): boolean => !e.fichiers || e.fichiers.includes(chemin);

/** Le fichier que l'agent vient de changer ; `ignorer` : ceux de l'humain. */
export function aSuivre(e: EvenementCode, ignorer: (chemin: string) => boolean): string | null {
  return e.fichiers?.findLast((c) => !ignorer(c)) ?? null;
}

/** Le sujet commun à toutes les cartes : le fichier à montrer (docs/echanges.md § 5). */
export const SUJET_FICHIER = "projet/fichier";

const ligneDe = (v: unknown): number | null => (Number.isInteger(v) && (v as number) > 0 ? (v as number) : null);

/** Le fichier qu'une autre carte ou un agent demande à `carte` de montrer. */
export function fichierDemande(m: MessageBus, carte: string): { chemin: string; lignes?: { de: number; a: number } } | null {
  const { sujet, donnees, de, appel } = m.evenement as unknown as Evenement;
  if (sujet !== SUJET_FICHIER || appel || !m.cartes.includes(carte) || de.id === carte) return null;
  const d = donnees as { chemin?: unknown; ligne?: unknown; fin?: unknown } | null;
  if (typeof d?.chemin !== "string") return null;
  const chemin = d.chemin.replace(/^(\.\/|\/projet\/)/, "");
  if (!chemin) return null;
  const debut = ligneDe(d.ligne);
  return debut ? { chemin, lignes: { de: debut, a: Math.max(debut, ligneDe(d.fin) ?? debut) } } : { chemin };
}

/** Ce que la carte publie quand l'humain ouvre un fichier. */
export const fichierOuvert = (chemin: string, lignes?: { de: number; a: number }) =>
  lignes ? { chemin, ligne: lignes.de, fin: lignes.a } : { chemin };

// ---- Fins de ligne ----------------------------------------------------------

/** L'éditeur ne connaît que le retour simple. */
export const versEditeur = (texte: string): string => texte.replaceAll("\r\n", "\n");

/** Le texte de l'éditeur avec les fins de ligne du fichier dont il part : une
 * ligne intacte garde la sienne, une nouvelle prend la plus courante. */
export function depuisEditeur(texte: string, origine: string): string {
  if (!origine.includes("\r\n")) return texte;
  const avant = lignes(origine);
  const apres = lignes(texte);
  const retours = avant.filter((l) => l.endsWith("\r")).length;
  const neuve = 2 * retours >= avant.length - 1 ? "\r" : "";
  const nues = lignes(versEditeur(origine));
  const out = apres.map((l) => l + neuve);
  let [i, j] = [0, 0];
  for (const b of [...blocs(nues, apres), { a0: nues.length, a1: 0, b0: 0, b1: 0 }]) {
    // La dernière d'avant n'avait pas de retour : elle prend le plus courant.
    for (; i < b.a0; i++, j++) if (i < avant.length - 1) out[j] = avant[i];
    i = b.a1;
    j = b.b1;
  }
  // La dernière ligne n'est suivie de rien.
  out[out.length - 1] = apres[apres.length - 1];
  return out.join("\n");
}

// ---- Le fil -----------------------------------------------------------------

export interface MorceauTitre {
  texte: string;
  /** Le fichier que ce morceau ouvre. */
  fichier?: string;
}

const COLLE = /[\p{L}\p{N}_-]/u;

/** Le titre d'un outil, où chaque fichier cité devient un lien ; `autres` : ceux
 * que le titre ne dit pas. */
export function decouperTitre(titre: string, fichiers: string[] = []): { morceaux: MorceauTitre[]; autres: string[] } {
  const morceaux: MorceauTitre[] = [];
  const longs = [...fichiers].sort((a, b) => b.length - a.length);
  const vus = new Set<string>();
  let debut = 0;
  for (let i = 0; i < titre.length; i++) {
    if (COLLE.test(titre[i - 1] ?? "")) continue;
    const f = longs.find((f) => titre.startsWith(f, i) && !COLLE.test(titre[i + f.length] ?? ""));
    if (!f) continue;
    if (i > debut) morceaux.push({ texte: titre.slice(debut, i) });
    morceaux.push({ texte: f, fichier: f });
    vus.add(f);
    debut = i + f.length;
    i = debut - 1;
  }
  if (debut < titre.length) morceaux.push({ texte: titre.slice(debut) });
  return { morceaux, autres: fichiers.filter((f) => !vus.has(f)) };
}

// ---- Git --------------------------------------------------------------------

/** Où en est la branche par rapport au dépôt distant. */
export function situation(g: EtatGit): string {
  if (!g.distant) return tr("Pas d'adresse où pousser");
  const parts = [
    g.avance > 0 ? trn(g.avance, "{n} commit à pousser", "{n} commits à pousser") : "",
    g.retard > 0 ? trn(g.retard, "{n} commit à récupérer", "{n} commits à récupérer") : "",
  ].filter(Boolean);
  return parts.join(" · ") || tr("À jour avec {nom}", { nom: g.distant.nom });
}

export function pousserPossible(g: EtatGit): boolean {
  return g.branche !== null && (g.distant ? g.avance > 0 : g.commits.length > 0);
}

/** Le distant peut se lire : il a une adresse, et l'on est sur une branche qui
 * a déjà un commit. */
export const recuperable = (g: EtatGit): boolean => g.distant !== null && g.branche !== null && g.commits.length > 0;

/** Les deux ont avancé : récupérer en ligne droite n'est plus possible. */
export const diverge = (g: EtatGit): boolean => g.avance > 0 && g.retard > 0;

/** Ce qui se dit quand la branche a suivi le distant. */
export const bilanRecuperer = (n: number): string =>
  n > 0 ? trn(n, "{n} commit récupéré.", "{n} commits récupérés.") : tr("Rien de neuf à récupérer.");

/** Le message qui confie la fusion à un agent. */
export function demandeFusion(agent: string, g: EtatGit): string {
  const commits = (n: number) => trn(n, "{n} commit", "{n} commits");
  return tr(
    "@{agent} Fusionne « {suivie} » dans « {branche} » : les deux ont avancé ({ici} ici, {distant} là-bas). Le distant est déjà récupéré, tu n'as pas besoin du réseau. Garde le travail des deux côtés, règle les conflits, lance les tests, puis dis-moi ce que tu as choisi. Ne pousse pas.",
    { agent, suivie: g.suivie, branche: g.branche, ici: commits(g.avance), distant: commits(g.retard) },
  );
}

/** Prévient la page que les réglages du projet ont changé ailleurs que dans
 * leur fenêtre. */
export const PROJET_CHANGE = "binome:projet";
/** Les réglages du projet viennent d'être enregistrés. */
export const PROJET_REGLE = "binome:projet-regle";

/** Un auteur saisi : `null` si tout est vide, `undefined` s'il est incomplet. */
export function identiteDe(nom: string, email: string): { name: string; email: string } | null | undefined {
  const [name, adresse] = [nom.trim(), email.trim()];
  if (!name && !adresse) return null;
  return name && adresse.includes("@") ? { name, email: adresse } : undefined;
}

/** Ce qui manque pour commiter, ou `null`. */
export function bilanCommit(fichiers: FichierGit[], choisis: string[], message: string, identite: Identite): string | null {
  const pris = fichiers.filter((f) => choisis.includes(f.chemin));
  if (pris.length === 0) return tr("Choisis au moins un fichier.");
  const conflit = pris.find((f) => f.genre === "conflit");
  if (conflit) return tr("Règle d'abord le conflit de « {chemin} ».", { chemin: conflit.chemin });
  if (!message.trim()) return tr("Écris un message.");
  if (!identite.nom.trim() || !identite.email.includes("@")) return tr("Donne ton nom et ton adresse : ils signent le commit.");
  return null;
}

// ---- Blocs revus ------------------------------------------------------------

/** Ce qui reconnaît un bloc déjà gardé ou rejeté : d'où il vient et ce qu'il
 * change. Pas une protection, seulement un nom court (FNV-1a). */
export function empreinteBloc(origine: string, chemin: string, avant: string[], apres: string[]): string {
  let h = 0xcbf29ce484222325n;
  for (const c of JSON.stringify([origine, chemin, avant, apres])) {
    h = BigInt.asUintN(64, (h ^ BigInt(c.codePointAt(0)!)) * 0x100000001b3n);
  }
  return h.toString(36);
}

// ---- L'arbre des fichiers ---------------------------------------------------

export interface RangArbre {
  entree: Entree;
  /** 1 à la racine. */
  niveau: number;
  ouvert: boolean;
}

/** Les lignes de l'arbre ; `contenus` : les dossiers déjà lus. */
export function arbre(contenus: Record<string, Entree[]>, ouverts: ReadonlySet<string>): RangArbre[] {
  const descendre = (dossier: string, niveau: number): RangArbre[] =>
    trier(contenus[dossier] ?? []).flatMap((entree) => {
      const ouvert = entree.dossier && ouverts.has(entree.chemin);
      return [{ entree, niveau, ouvert }, ...(ouvert ? descendre(entree.chemin, niveau + 1) : [])];
    });
  return descendre("", 1);
}

/** Ce que fait une touche dans l'arbre : aller à une ligne, plier ou déplier. */
export function allerArbre(l: RangArbre[], chemin: string, touche: string): { aller: string } | { basculer: string } | null {
  const i = l.findIndex((r) => r.entree.chemin === chemin);
  const ici = l[i];
  const vers = (r: RangArbre | undefined) => (r ? { aller: r.entree.chemin } : null);
  switch (touche) {
    case "ArrowDown":
      return vers(l[i + 1]);
    case "ArrowUp":
      return vers(l[i - 1]);
    case "Home":
      return vers(l[0]);
    case "End":
      return vers(l.at(-1));
    case "ArrowRight":
      if (!ici?.entree.dossier) return null;
      if (!ici.ouvert) return { basculer: chemin };
      return l[i + 1]?.niveau > ici.niveau ? vers(l[i + 1]) : null;
    case "ArrowLeft":
      if (ici?.ouvert) return { basculer: chemin };
      return vers(l.slice(0, Math.max(0, i)).findLast((r) => r.niveau < ici.niveau));
  }
  return null;
}

/** Au-delà, ce qui précède le mot cherché le pousserait hors de la vue. */
const AVANT_MOT = 40;

/** Une ligne trouvée, en morceaux : un sur deux est le mot cherché. */
export function extrait(ligne: string, q: string, casse: boolean): string[] {
  const texte = ligne.trim();
  const motif = q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const morceaux = texte.split(new RegExp(`(${motif})`, casse ? "" : "i"));
  // Sans le drapeau « g », `split` les trouve tous quand même.
  const [avant, ...suite] = morceaux;
  return suite.length > 0 && avant.length > AVANT_MOT ? [`…${avant.slice(-24)}`, ...suite] : morceaux;
}
