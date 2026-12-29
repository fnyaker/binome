// La carte Recherche vue de l'interface (docs/recherche.md) : lire ce que le
// flux « Recherche approfondie » y écrit, sans jamais croire un texte venu du
// web, et suivre les agents qui cherchent.

import type { Permission } from "./chat";
import { type EtatEtape, type Recit, direDuree, direEtape, enCours, enTexte } from "./flux/recits";
import { tr, trn } from "./langues/langue";

/** Le flux que lance la carte ; celui du projet passe devant le livré. Son nom
 *  français le désigne dans toutes les langues. */
// pas-un-texte : la référence du flux livré
export const FLUX_RECHERCHE = "Recherche approfondie";
/** L'étape qui répond seule à une recherche rapide. */
const RAPIDE = tr("Réponse rapide");

export function estRecherche(el: { manifeste?: unknown }): boolean {
  return (el.manifeste as { recherche?: unknown } | null | undefined)?.recherche === true;
}

const texte = (v: unknown): string => (typeof v === "string" ? v.trim() : "");
const objet = (v: unknown): Record<string, unknown> => (typeof v === "object" && v !== null ? (v as Record<string, unknown>) : {});

export interface DemandeRecherche {
  question: string;
  rapide: boolean;
}

export function lireDemande(v: unknown): DemandeRecherche | null {
  const { question, rapide } = objet(v);
  return texte(question) ? { question: texte(question), rapide: rapide === true } : null;
}

/** Ce que le flux reçoit au départ. */
export const champFlux = (carte: string, question: string, rapide: boolean) => ({ question: question.trim(), rapide, carte });

export interface Plan {
  comprise: string;
  /** Par nom d'étape : ce que chaque agent cherche. */
  pistes: Record<string, string>;
}

export function lirePlan(v: unknown): Plan {
  const o = objet(v);
  const pistes = [1, 2, 3].map((n) => [tr("Piste {n}", { n }), texte(o[`piste_${n}`])]).filter(([, t]) => t);
  return { comprise: texte(o.comprise), pistes: Object.fromEntries(pistes) };
}

export interface Source {
  titre: string;
  /** http ou https ; `null` : pas une adresse qu'on peut ouvrir. */
  url: string | null;
  date: string;
  /** Une autre source indépendante dit la même chose. */
  verifiee: boolean;
}

export type Confiance = "forte" | "moyenne" | "faible";
const CONFIANCES: readonly unknown[] = ["forte", "moyenne", "faible"];

export interface Rapport {
  reponse: string;
  /** En Markdown ; [1] renvoie à la première source. */
  rapport: string;
  sources: Source[];
  limites: string;
  confiance: Confiance | null;
}

function adresse(v: string): string | null {
  if (!/^https?:\/\//i.test(v)) return null;
  try {
    return new URL(v).href;
  } catch {
    return null;
  }
}

export const siteDe = (url: string): string => new URL(url).host.replace(/^www\./, "");

function lireSource(v: unknown): Source {
  const o = typeof v === "string" ? { url: v } : objet(v);
  const brute = texte(o.url);
  const url = adresse(brute);
  // Une source illisible garde sa place : les numéros du rapport en dépendent.
  const titre = texte(o.titre) || (url ? siteDe(url) : brute) || tr("Source illisible");
  return { titre, url, date: texte(o.date), verifiee: o.verifiee === true };
}

export function lireRapport(v: unknown): Rapport | null {
  const o = objet(v);
  const [reponse, rapport] = [texte(o.reponse), texte(o.rapport)];
  if (!reponse && !rapport) return null;
  return {
    reponse,
    rapport,
    sources: Array.isArray(o.sources) ? o.sources.map(lireSource) : [],
    limites: texte(o.limites),
    confiance: CONFIANCES.includes(o.confiance) ? (o.confiance as Confiance) : null,
  };
}

export interface Citation {
  n: number;
  source: Source;
}

/** Un texte, et les sources qu'il cite : « [1] », « [1, 3] ». */
export function morceaux(t: string, sources: Source[]): (string | Citation)[] {
  const out: (string | Citation)[] = [];
  let fait = 0;
  for (const m of t.matchAll(/\[(\d+(?:\s*[,;]\s*\d+)*)\]/g)) {
    const cites = m[1].split(/[,;]/).map((x) => ({ n: Number(x), source: sources[Number(x) - 1] }));
    if (!cites.every((c) => c.source)) continue;
    // Collé au mot : il ne part pas seul à la ligne.
    out.push(t.slice(fait, m.index).trimEnd(), ...cites);
    fait = m.index + m[0].length;
  }
  out.push(t.slice(fait));
  return out.filter((x) => x !== "");
}

export function verifiees(sources: Source[]): string {
  if (sources.length === 0) return "";
  const n = sources.filter((s) => s.verifiee).length;
  return n === 0 ? tr("aucune recoupée") : trn(n, "{n} sur {total} recoupée", "{n} sur {total} recoupées", { total: sources.length });
}

export function enMarkdown(question: string, r: Rapport): string {
  const lignes = r.sources.map((s, i) => `${i + 1}. ${s.titre}${s.url ? ` : ${s.url}` : ""}`);
  return [
    `# ${question}`,
    r.reponse,
    r.rapport,
    r.limites && tr("## Ce qui reste incertain\n\n{limites}", { limites: r.limites }),
    lignes.length > 0 && tr("## Sources\n\n{lignes}", { lignes: lignes.join("\n") }),
  ]
    .filter(Boolean)
    .join("\n\n");
}

// ---- Pendant la recherche -----------------------------------------------------

export interface EtapeSuivie {
  nom: string;
  /** Ce que cherche cet agent, ou pourquoi il a échoué. */
  detail: string;
  etat: EtatEtape | "a-venir";
  dit: string;
  /** Ses demandes d'accord sans réponse. */
  demandes: Permission[];
}

/** Les agents de la recherche, dans l'ordre du flux. */
export function etapesSuivies(r: Recit, definition: Recit["definition"], rapide: boolean, plan: Plan, demandes: Permission[]): EtapeSuivie[] {
  const agents = definition?.noeuds.filter((n) => n.sorte === "agent" && (n.nom === RAPIDE) === rapide);
  return (agents ?? []).map(({ id, nom }) => {
    const e = r.etapes[id];
    const detail = plan.pistes[nom] ?? "";
    if (!e) return { nom, detail, etat: "a-venir", dit: tr("À venir"), demandes: [] };
    const passage = e.passages.at(-1);
    const siennes = demandes.filter((d) => d.messageId === passage?.message);
    const finie = e.etat === "finie" && passage?.duree !== undefined;
    return {
      nom,
      detail: passage?.erreur ?? detail,
      etat: e.etat,
      dit: siennes.length > 0 ? tr("Attend ton accord") : finie ? direDuree(passage.duree!) : direEtape(e),
      demandes: siennes,
    };
  });
}

/** Pourquoi la recherche n'a rien rendu ; `null` : elle court, ou a réussi. */
export function echecDe(r: Recit): string | null {
  if (enCours(r) || r.etat === "reussie") return null;
  if (r.etat === "arretee") return tr("La recherche est arrêtée.");
  if (r.etat === "interrompue") return tr("Binome s'est arrêté pendant la recherche.");
  return r.erreur ?? enTexte(r.sortie);
}
