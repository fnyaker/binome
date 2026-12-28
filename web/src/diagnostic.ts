// Le diagnostic du PC (docs/diagnostic.md) : ce que le moteur a trouvé, rangé
// par sujet, et le rapport à coller dans une demande d'aide.

import { api } from "./api";
import { tr, trn } from "./langues/langue";

export interface Point {
  groupe: string;
  nom: string;
  etat: "bon" | "absent" | "probleme";
  detail: string;
  cause?: string;
  faire?: string;
}

export interface Diagnostic {
  version: string;
  systeme: string;
  points: Point[];
}

export const ETATS = {
  bon: { nom: tr("Marche"), classe: "ready" },
  absent: { nom: tr("Absent"), classe: "" },
  probleme: { nom: tr("Problème"), classe: "failed" },
} as const;

/** Les points par sujet, dans l'ordre du moteur. */
export function parGroupe(points: Point[]): [string, Point[]][] {
  const groupes = new Map<string, Point[]>();
  for (const p of points) groupes.set(p.groupe, [...(groupes.get(p.groupe) ?? []), p]);
  return [...groupes];
}

/** Une phrase sur l'ensemble. */
export function bilan(points: Point[]): string {
  const n = points.filter((p) => p.etat === "probleme").length;
  if (n === 0) return tr("Rien ne bloque Binome sur ce PC.");
  return trn(n, "{n} point demande ton attention.", "{n} points demandent ton attention.");
}

/** Le rapport en texte simple. */
export function rapport(d: Diagnostic): string {
  const lignes = [tr("Binome {version}, {systeme}", { version: d.version, systeme: d.systeme })];
  for (const [groupe, points] of parGroupe(d.points)) {
    lignes.push("", groupe);
    for (const p of points) {
      lignes.push(tr("- {nom} : {etat}, {detail}", { nom: p.nom, etat: ETATS[p.etat].nom.toLowerCase(), detail: p.detail }));
      if (p.cause) lignes.push(`  ${tr("Cause : {cause}", { cause: p.cause })}`);
    }
  }
  return lignes.join("\n");
}

const PAUSE_MS = 500;
/** Une minute : la première connexion d'un harness peut télécharger. */
const ESSAIS = 120;

/** Refait la détection, puis attend sa fin. */
export async function redetecter(attendre = (ms: number) => new Promise((f) => setTimeout(f, ms))): Promise<void> {
  await api.scanHarnesses();
  for (let i = 0; i < ESSAIS; i++) {
    const d = await api.harnesses();
    if (!d.scanning && !d.harnesses.some((h) => h.status.state === "connecting")) return;
    await attendre(PAUSE_MS);
  }
}
