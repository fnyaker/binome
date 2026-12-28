// Ce qu'une autre application partage vers Binome (docs/telephone.md) : le
// service worker le garde sur l'appareil, l'humain choisit le projet, et tout
// attend dans le message en cours. Rien ne part sans lui.

import { createSignal } from "solid-js";

/** Le même nom et les mêmes clés que dans public/sw.js. */
const CACHE = "binome-partage";
const TEXTE = "/partage/texte";
const FICHIERS = "/partage/fichier/";

export interface PartageRecu {
  texte: string;
  fichiers: File[];
}

/** Le titre, le texte et le lien, chacun une fois : Android met souvent le lien
 * dans le texte, et le titre au début. */
export function assembler(p: { titre?: string; texte?: string; lien?: string }): string {
  const morceaux: string[] = [];
  for (const m of [p.texte, p.titre, p.lien].map((m) => m?.trim() ?? ""))
    if (m && !morceaux.some((d) => d.includes(m))) morceaux.push(m);
  // Lu dans l'ordre : le titre, le texte, le lien.
  const rang = (m: string) => [p.titre, p.texte, p.lien].findIndex((x) => x?.trim() === m);
  return morceaux.sort((a, b) => rang(a) - rang(b)).join("\n");
}

/** Ce qui attend sur cet appareil ; `null` : rien. */
export async function lirePartage(): Promise<PartageRecu | null> {
  // Hors d'une page sécurisée, il n'y a ni cache ni service worker.
  if (!("caches" in globalThis) || !(await caches.has(CACHE))) return null;
  const c = await caches.open(CACHE);
  const texte = await c.match(TEXTE);
  // Écrit en dernier : sans lui, le partage n'est pas entier.
  if (!texte) return null;
  const fichiers: File[] = [];
  for (let i = 0; ; i++) {
    const r = await c.match(FICHIERS + i);
    if (!r) break;
    const nom = decodeURIComponent(r.headers.get("x-nom") ?? "");
    const contenu = await r.arrayBuffer();
    fichiers.push(new File([contenu], nom, { type: r.headers.get("content-type") ?? "" }));
  }
  const lu = { texte: assembler(await texte.json()), fichiers };
  return lu.texte || fichiers.length > 0 ? lu : null;
}

/** Il est dans un message, ou l'humain n'en veut pas. */
export async function jeterPartage(): Promise<void> {
  if ("caches" in globalThis) await caches.delete(CACHE);
}

/** Le partage en route vers le message d'un projet. */
export const [aJoindre, setAJoindre] = createSignal<(PartageRecu & { projet: string }) | null>(null);
