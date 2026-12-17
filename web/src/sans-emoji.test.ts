// @vitest-environment node
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

// Règle du projet : aucun emoji dans l'interface (ni pictogramme proche : engrenage,
// corbeille, case cochée emoji…). Les flèches et symboles typographiques simples restent permis.
const PICTOGRAMME = /\p{Extended_Pictographic}|\p{Emoji_Presentation}|\uFE0F|\u200D/u;

const fichiers = (dossier: string): string[] =>
  readdirSync(dossier, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? fichiers(join(dossier, e.name)) : [join(dossier, e.name)],
  );

describe("interface sans emoji", () => {
  const sources = [...fichiers("src"), "index.html"].filter((f) => /\.(tsx?|css|html)$/.test(f));

  it("trouve des sources à vérifier", () => {
    expect(sources.length).toBeGreaterThan(10);
  });

  it("le détecteur reconnaît les emojis", () => {
    for (const e of ["\u{1F4AC}", "\u{1F5D1}", "\u{1F4CE}", "\u2699", "\u2611", "\u2705"]) expect(PICTOGRAMME.test(e)).toBe(true);
    for (const ok of ["←", "→", "×", "☐", "◐", "Réglages"]) expect(PICTOGRAMME.test(ok)).toBe(false);
  });

  it.each(sources)("%s ne contient aucun emoji", (fichier) => {
    const lignes = readFileSync(fichier, "utf8").split("\n");
    const fautives = lignes.map((l, i) => (PICTOGRAMME.test(l) ? `${i + 1}: ${l.trim()}` : "")).filter(Boolean);
    expect(fautives).toEqual([]);
  });
});
