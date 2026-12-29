// Réseau des conteneurs, coffre à secrets et journal d'audit : aides pures
// de l'interface (voir docs/securite.md). Les règles font foi côté moteur
// (`binome_store::reseau`, `binome_store::coffre`) ; celles-ci les reprennent
// pour répondre tout de suite à la saisie.

import type { AuditKind, BrowserAccess, NetworkCatalog, NetworkMode } from "./api";
import { tr } from "./langues/langue";

export const MODES_RESEAU: { valeur: NetworkMode; libelle: string }[] = [
  { valeur: "allowlist", libelle: tr("liste blanche : domaines cochés") },
  { valeur: "blocklist", libelle: tr("liste noire : sauf les bloqués") },
  { valeur: "unlimited", libelle: tr("illimité : réseau du PC") },
];

/** Le navigateur que pilotent les agents (docs/navigateur.md). */
export const MODES_NAVIGATEUR: { valeur: BrowserAccess; libelle: string }[] = [
  { valeur: "rules", libelle: tr("règles du réseau, ou sur demande") },
  { valeur: "open", libelle: tr("Internet, sauf PC et réseau local") },
  { valeur: "off", libelle: tr("pas de navigateur") },
];

export interface ListeAffichee {
  id: string;
  name: string;
  domains: string[];
}

/** Les listes par groupe, le fournisseur du modèle en tête : ses domaines sont
 * ceux du harness donné, ou ceux de tous les harness. */
export function groupesDe(c: NetworkCatalog, harness?: string): { groupe: string; listes: ListeAffichee[] }[] {
  const fournisseur =
    harness === undefined ? [...new Set(Object.values(c.provider.harnesses).flat())].sort() : (c.provider.harnesses[harness] ?? []);
  const groupes = [{ groupe: tr("Fournisseur"), listes: [{ id: c.provider.id, name: c.provider.name, domains: fournisseur }] }];
  for (const l of c.lists) {
    const g = groupes.find((x) => x.groupe === l.group);
    const liste = { id: l.id, name: l.name, domains: l.domains };
    if (g) g.listes.push(liste);
    else groupes.push({ groupe: l.group, listes: [liste] });
  }
  return groupes;
}

/** Coche ou décoche une liste. */
export function basculer(listes: string[], id: string): string[] {
  return listes.includes(id) ? listes.filter((l) => l !== id) : [...listes, id];
}

/** Les listes cochées, par leur nom. */
export function libelleListes(ids: string[], c?: NetworkCatalog): string {
  if (ids.length === 0) return "aucune";
  const nom = (id: string) => (id === c?.provider.id ? c.provider.name : (c?.lists.find((l) => l.id === id)?.name ?? id));
  return ids.map(nom).join(", ");
}

const ETIQUETTE = /^[a-z0-9_]([a-z0-9_-]{0,61}[a-z0-9_])?$/;

/** Un domaine saisi, normalisé comme `normalize_domain` : `*.Exemple.FR.`
 * devient `exemple.fr` ; `null` s'il n'en est pas un. */
function domaine(saisi: string): string | null {
  const nu = saisi.toLowerCase().replace(/^\*\./, "").replace(/\.$/, "");
  return nu.length <= 253 && nu.split(".").every((e) => ETIQUETTE.test(e)) ? nu : null;
}

/** Les domaines d'un champ (un par ligne, ou séparés par des espaces,
 * virgules ou points-virgules), sans doublon ; l'erreur du premier qui n'en
 * est pas un. */
export function lireDomaines(texte: string): { domaines: string[]; erreur: string | null } {
  const domaines: string[] = [];
  let erreur: string | null = null;
  // Stryker disable next-line Regex: sans « + », les morceaux vides sont retirés par le filtre, même résultat.
  for (const saisi of texte.split(/[\s,;]+/).filter((x) => x !== "")) {
    const d = domaine(saisi);
    if (d === null) erreur ??= `« ${saisi} » n'est pas un nom de domaine`;
    else if (!domaines.includes(d)) domaines.push(d);
  }
  return { domaines, erreur };
}

/** Les domaines tels qu'ils s'affichent dans leur champ. */
export const domainesDe = (d: string[]): string => d.join("\n");

/** Affichage d'une valeur de secret : jamais la valeur elle-même. */
export const MASQUE = "••••••••";

/** Miroir de `binome_store::coffre::RESERVED`. */
const RESERVEES = ["PATH", "HOME", "HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "NODE_USE_ENV_PROXY"];

/** Le nom d'un secret est celui d'une variable d'environnement. */
export function nomSecretErreur(nom: string): string | null {
  if (!/^[A-Za-z_][A-Za-z0-9_]{0,127}$/.test(nom))
    return tr("« {nom} » n'est pas un nom de variable (lettres, chiffres et _, sans chiffre au début)", { nom });
  const haut = nom.toUpperCase();
  if (RESERVEES.includes(haut) || haut.startsWith("BINOME_")) return tr("la variable {nom} est réglée par Binome", { nom });
  return null;
}

/** Miroir de `binome_store::coffre::MIN_SECRET_LEN`. */
const LONGUEUR_MIN = 4;

/** Une valeur vide garde l'ancienne ; sinon, assez longue pour être masquée. */
export function valeurSecretErreur(valeur: string): string | null {
  return valeur !== "" && [...valeur].length < LONGUEUR_MIN
    ? tr("un secret fait au moins {LONGUEUR_MIN} caractères : plus court, il ne pourrait pas être masqué", { LONGUEUR_MIN })
    : null;
}

interface Nomme {
  id: string;
  name: string;
}

/** Qui reçoit un secret du projet (absent : tous les agents). */
export function agentsDuSecret(agents: string[] | undefined, roster: Nomme[]): string {
  if (agents === undefined) return tr("tous les agents");
  const noms = roster.filter((a) => agents.includes(a.id)).map((a) => a.name);
  return noms.length === 0 ? tr("aucun agent") : noms.join(", ");
}

/** Coche ou décoche un agent ; tous cochés redevient « tous » (`undefined`). */
export function basculerAgent(agents: string[] | undefined, id: string, roster: Nomme[]): string[] | undefined {
  const tous = roster.map((a) => a.id);
  const liste = agents ?? tous;
  const suivante = liste.includes(id) ? liste.filter((a) => a !== id) : [...liste, id];
  return tous.every((a) => suivante.includes(a)) ? undefined : suivante;
}

export const AUDIT_KINDS: { kind: AuditKind; label: string }[] = [
  { kind: "tool", label: tr("Outil MCP") },
  { kind: "command", label: tr("Commande") },
  { kind: "file", label: tr("Fichier") },
  { kind: "network", label: tr("Réseau") },
  { kind: "approval", label: tr("Approbation") },
];

export const auditKindLabel = (k: AuditKind): string => AUDIT_KINDS.find((x) => x.kind === k)!.label;

/** Le numéro de la plus ancienne entrée affichée : la page suivante part de là. */
export function plusAncien(entries: { seq: number }[]): number | undefined {
  return entries.at(-1)?.seq;
}

/** Le détail d'une entrée : les arguments d'un outil, un par un ; sinon (ou
 * coupés par le moteur) le texte tel quel. */
export function detailAudit(detail: string): { nom: string | null; valeur: string }[] {
  if (detail === "") return [];
  try {
    const lu: unknown = JSON.parse(detail);
    if (lu instanceof Object && !Array.isArray(lu))
      return Object.entries(lu).map(([nom, v]) => ({ nom, valeur: typeof v === "string" ? v : JSON.stringify(v) }));
  } catch {
    // Du texte : rendu plus bas.
  }
  return [{ nom: null, valeur: detail }];
}
