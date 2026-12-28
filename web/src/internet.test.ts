// L'état « Sans Internet » (docs/entretien.md § 4), et ce dont dépend
// l'interface : rien qui vienne d'ailleurs.

import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

import { createRoot } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";

import { RYTHME_INTERNET, relireInternet, sansInternet, suivreInternet } from "./internet";

const coupe = { internet: false, marche: ["Canevas"], attend: ["Push"] };
const la = { internet: true, marche: [], attend: [] };

describe("sans Internet", () => {
  afterEach(() => vi.useRealTimers());

  it("ne se montre que si le moteur le dit", async () => {
    expect(sansInternet()).toBeNull();
    await relireInternet(async () => coupe);
    expect(sansInternet()).toEqual(coupe);
    await relireInternet(async () => la);
    expect(sansInternet()).toBeNull();
    await relireInternet(async () => coupe);
    await relireInternet(() => Promise.reject(new Error("coupé")));
    expect(sansInternet(), "le moteur se tait : on n'en sait rien").toBeNull();
  });

  it("se relit régulièrement, au retour, et s'arrête avec la page", async () => {
    vi.useFakeTimers();
    const lire = vi.fn(async () => la);
    const finir = createRoot((d) => (suivreInternet(lire), d));
    expect(lire).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(RYTHME_INTERNET);
    expect(lire).toHaveBeenCalledTimes(2);
    for (const q of ["online", "offline", "focus"]) window.dispatchEvent(new Event(q));
    expect(lire).toHaveBeenCalledTimes(5);
    finir();
    window.dispatchEvent(new Event("focus"));
    vi.advanceTimersByTime(3 * RYTHME_INTERNET);
    expect(lire).toHaveBeenCalledTimes(5);
  });
});

/** Tous les fichiers sous `dossier` qui finissent ainsi. */
const fichiers = (dossier: string, fin: RegExp): string[] =>
  readdirSync(dossier, { recursive: true, encoding: "utf8" })
    .filter((f) => fin.test(f) && !/\.test\.tsx?$/.test(f))
    .map((f) => join(dossier, f));

describe("l'interface ne charge rien d'ailleurs", () => {
  // Une adresse seule (un lien, un exemple dans un champ) ne charge rien.
  const CHARGE = [
    /url\(\s*["']?(https?:)?\/\/[^)]*/gi,
    /@import\s+["'](https?:)?\/\/[^"']*/gi,
    /\b(import|importScripts|fetch|Worker|WebSocket|EventSource)\(\s*["'`](https?:|wss?:)?\/\/[^"'`]*/g,
    /\bfrom\s+["'](https?:)?\/\/[^"']*/g,
    /<(script|img|iframe|audio|video|source|embed)\b[^>]*\ssrc=["'](https?:)?\/\/[^"']*/gi,
    /<link\b[^>]*\shref=["'](https?:)?\/\/[^"']*/gi,
  ];
  const trouver = (texte: string) => CHARGE.flatMap((r) => texte.match(r) ?? []);

  it("ni police, ni script, ni image, ni feuille de style", () => {
    const lus = [...fichiers("src", /\.(css|tsx?)$/), ...fichiers("public", /\.(js|html|webmanifest)$/), "index.html"];
    expect(lus.length).toBeGreaterThan(100);
    expect(lus.flatMap((f) => trouver(readFileSync(f, "utf8")).map((t) => `${f} : ${t}`))).toEqual([]);
  });

  it("reconnaît ce qui chargerait", () => {
    const mauvais = [
      'src: url("https://fonts.gstatic.com/a.woff2")',
      "url(//cdn.fr/a.png)",
      '@import "https://x.fr/a.css"',
      'await import("https://esm.sh/x")',
      'fetch("https://x.fr")',
      'import x from "https://x.fr"',
      '<script async src="https://x.fr/a.js">',
      '<link rel="stylesheet" href="//x.fr/a.css">',
    ];
    for (const m of mauvais) expect(trouver(m), m).toHaveLength(1);
    expect(trouver('<a href="https://x.fr">')).toEqual([]);
  });
});
