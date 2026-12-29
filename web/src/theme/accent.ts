// Accent propre à un projet ou à l'application (COL-04) : posé sur <html> en
// remplacement du citron vert, ses deux faces corrigées à 4,5:1.

import css from "./jetons.css?raw";
import { AccentCorrige, corrigerAccent, estAccent, lireJetons } from "./jetons";
import { tr } from "../langues/langue";

/** Les jetons du thème, lus dans le fichier de jetons lui-même. */
export const JETONS = lireJetons(css);

export const PROPRIETES = ["--accent-surface", "--on-accent", "--accent-ink"];

/** L'accent du projet s'il en a un, sinon celui de l'application, sinon aucun
 * (le citron vert du thème). Une valeur invalide compte comme absente. */
export function accentEffectif(projet: string | null | undefined, app: string | null | undefined): string | null {
  if (estAccent(projet)) return projet;
  return estAccent(app) ? app : null;
}

/** Pose l'accent (ou le retire avec `null`) ; renvoie ses faces corrigées. */
export function appliquerAccent(racine: HTMLElement, accent: string | null): AccentCorrige | null {
  if (!estAccent(accent)) {
    for (const p of PROPRIETES) racine.style.removeProperty(p);
    delete racine.dataset.accent;
    return null;
  }
  const c = corrigerAccent(accent, JETONS);
  racine.style.setProperty("--accent-surface", c.surface);
  racine.style.setProperty("--on-accent", c.onAccent);
  racine.style.setProperty("--accent-ink", `light-dark(${c.papier}, ${c.encre})`);
  racine.dataset.accent = "propre";
  return c;
}

// Accents en vigueur : celui de l'application, celui du projet ouvert.
let accentApp: string | null = null;
let accentProjet: string | null = null;

/** Change l'accent de l'application ou du projet ouvert (une clé absente
 * garde sa valeur) et pose sur la page celui qui l'emporte. */
export function definirAccents(change: { app?: string | null; projet?: string | null }): AccentCorrige | null {
  if ("app" in change) accentApp = change.app ?? null;
  if ("projet" in change) accentProjet = change.projet ?? null;
  return appliquerAccent(document.documentElement, accentEffectif(accentProjet, accentApp));
}

/** Ce que l'humain doit savoir quand l'encre de son accent a été corrigée. */
export function noteAccent(c: AccentCorrige | null): string | null {
  if (!c) return null;
  const parts = [
    c.ajuste.encre ? tr("Encre corrigée à 4,5:1 : {encre}", { encre: c.encre }) : "",
    c.ajuste.papier ? tr("Papier corrigé à 4,5:1 : {papier}", { papier: c.papier }) : "",
  ].filter(Boolean);
  return parts.length ? parts.join(" · ") : null;
}
