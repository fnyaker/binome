import { afterEach, describe, expect, it } from "vitest";

import { JETONS, accentEffectif, appliquerAccent, definirAccents, noteAccent } from "./accent";
import { corrigerAccent } from "./jetons";

const racine = document.documentElement;
const style = (nom: string) => racine.style.getPropertyValue(nom);

afterEach(() => {
  definirAccents({ app: null, projet: null });
  appliquerAccent(racine, null);
});

describe("accent propre", () => {
  it("lit le vrai fichier de jetons", () => {
    expect(JETONS.get("encre-accent")).toBe("#d2ff3c");
    expect(JETONS.get("accent-ink")).toMatch(/^light-dark\(/);
  });

  it("le projet remplace l'application, qui remplace le citron vert ; une valeur invalide est ignorée", () => {
    expect(accentEffectif(null, null)).toBeNull();
    expect(accentEffectif(undefined, "#112233")).toBe("#112233");
    expect(accentEffectif("#445566", "#112233")).toBe("#445566");
    expect(accentEffectif("red", "#112233")).toBe("#112233");
    expect(accentEffectif("#445566", "x")).toBe("#445566");
    expect(accentEffectif("", "")).toBeNull();
  });

  it("pose les deux faces corrigées sur la page, et les retire", () => {
    const c = appliquerAccent(racine, "#1b2a6b");
    expect(c).toEqual(corrigerAccent("#1b2a6b", JETONS));
    expect(style("--accent-surface")).toBe("#1b2a6b");
    expect(style("--on-accent")).toBe(c!.onAccent);
    expect(style("--accent-ink")).toBe(`light-dark(${c!.papier}, ${c!.encre})`);
    expect(racine.dataset.accent).toBe("propre");

    expect(appliquerAccent(racine, null)).toBeNull();
    for (const nom of ["--accent-surface", "--on-accent", "--accent-ink"]) expect(style(nom)).toBe("");
    expect(racine.dataset.accent).toBeUndefined();
  });

  it("refuse d'écrire une valeur qui n'est pas #rrggbb", () => {
    appliquerAccent(racine, "#1b2a6b");
    expect(appliquerAccent(racine, "red; color: x")).toBeNull();
    expect(style("--accent-surface")).toBe("");
  });
});

describe("accents de l'application et du projet", () => {
  it("le projet ouvert remplace l'accent de l'application, qui revient à sa fermeture", () => {
    expect(definirAccents({ app: "#112233" })?.surface).toBe("#112233");
    expect(style("--accent-surface")).toBe("#112233");
    definirAccents({ projet: "#445566" });
    expect(style("--accent-surface")).toBe("#445566");
    // Changer l'accent de l'application ne touche pas le projet ouvert.
    definirAccents({ app: "#778899" });
    expect(style("--accent-surface")).toBe("#445566");
    definirAccents({ projet: null });
    expect(style("--accent-surface")).toBe("#778899");
    expect(definirAccents({ app: null })).toBeNull();
    expect(style("--accent-surface")).toBe("");
  });

  it("sans rien préciser, garde les deux accents", () => {
    definirAccents({ app: "#112233", projet: "#445566" });
    definirAccents({});
    expect(style("--accent-surface")).toBe("#445566");
    definirAccents({ projet: undefined });
    expect(style("--accent-surface")).toBe("#112233");
  });

  it("dit quand l'encre a été corrigée, et pour quel thème (COL-04)", () => {
    expect(noteAccent(null)).toBeNull();
    const base = { surface: "#112233", onAccent: "#ffffff", encre: "#aabbcc", papier: "#112233" };
    expect(noteAccent({ ...base, ajuste: { encre: false, papier: false } })).toBeNull();
    expect(noteAccent({ ...base, ajuste: { encre: true, papier: false } })).toBe("Encre corrigée à 4,5:1 : #aabbcc");
    expect(noteAccent({ ...base, ajuste: { encre: false, papier: true } })).toBe("Papier corrigé à 4,5:1 : #112233");
    expect(noteAccent({ ...base, ajuste: { encre: true, papier: true } })).toBe(
      "Encre corrigée à 4,5:1 : #aabbcc · Papier corrigé à 4,5:1 : #112233",
    );
  });
});
