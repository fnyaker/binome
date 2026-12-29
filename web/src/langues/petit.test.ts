import { afterEach, describe, expect, it } from "vitest";

import { langue, region, traducteur } from "./petit";

const parler = (code: string) => (document.documentElement.lang = code);
afterEach(() => parler(""));

describe("les textes de ce qui se construit à part", () => {
  const { texte, accord } = traducteur({
    en: { "Bonjour {nom}": "Hello {nom}", "{n} pièce sur {m}": { one: "a part of {m}", other: "{n} parts of {m}" }, "{n} mm": "{n} mm.", "{n} os": { other: "{n} bones" } },
  });

  it("restent en français sans traduction", () => {
    expect(langue()).toBe("fr");
    expect(texte("Bonjour {nom}", { nom: "Léa" })).toBe("Bonjour Léa");
    expect(texte("a {b} {c} {d}", { b: null, c: undefined })).toBe("a   {d}");
    expect(texte("a {b}")).toBe("a {b}");
    expect([0, 1, 1.5, 2, 1234.5].map((n) => accord(n, "{n} pièce sur {m}", "{n} pièces sur {m}", { m: 9 }))).toEqual([
      "0 pièce sur 9",
      "1 pièce sur 9",
      "1,5 pièce sur 9",
      "2 pièces sur 9",
      "1\u202f234,5 pièces sur 9",
    ]);
  });

  it("suivent la langue de la page", () => {
    parler("en");
    expect(texte("Bonjour {nom}", { nom: "Léa" })).toBe("Hello Léa");
    expect(texte("toString")).toBe("toString");
    expect(texte("{n} pièce sur {m}")).toBe("{n} pièce sur {m}");
    expect([0, 1, 1234.5].map((n) => accord(n, "{n} pièce sur {m}", "{n} pièces sur {m}", { m: 9 }))).toEqual(["0 parts of 9", "a part of 9", "1,234.5 parts of 9"]);
    expect(accord(2, "{n} mm", "{n} mm")).toBe("2 mm.");
    expect(accord(1, "{n} os", "{n} os")).toBe("1 bones");
    parler("de");
    expect(accord(2, "{n} mm", "{n} mms")).toBe("2 mms");
  });

  it("prennent la région du navigateur s'il parle la langue", () => {
    expect(region("en", ["fr-FR", "en-GB"])).toBe("en-GB");
    expect(region("en", ["fr-FR", "enx-GB"])).toBe("en-US");
    expect(region("fr", ["en-US"])).toBe("fr-FR");
    parler("de");
    expect(region()).toBe("de-DE");
  });
});
