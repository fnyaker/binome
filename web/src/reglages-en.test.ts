import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

import en from "./langues/en.json";
import { type Catalogue, choisirLangue } from "./langues/langue";

// Ce qui se lit au chargement d'un module (listes de réglages, groupes de
// raccourcis) prend la langue du moment : tout est chargé après l'anglais.
beforeAll(() => {
  vi.resetModules();
});
afterAll(() => choisirLangue("fr", {}));

const charger = async () => {
  const l = await import("./langues/langue");
  l.choisirLangue("en", en as Catalogue);
  return {
    heritage: await import("./heritage"),
    rubriques: await import("./rubriques"),
    raccourcis: await import("./raccourcis"),
    touches: await import("./touches-dites"),
    dates: await import("./dates"),
    securite: await import("./securite"),
  };
};

describe("les réglages en anglais", () => {
  it("annuler un geste se dit « Undo », pas « Cancel »", async () => {
    const { raccourcis } = await charger();
    expect(raccourcis.raccourcis(null).flatMap((g) => g.lignes)).toContainEqual({ geste: "Undo", touches: "Ctrl+Z" });
  });

  it("chaque touche a son nom anglais", async () => {
    const { touches } = await charger();
    const francais = "Maj+Espace, Suppr, Retour arrière, Entrée, Échap, Inser, Début, Fin, Page haut, Page bas";
    expect(touches.dite(francais)).toBe("Shift+Space, Del, Backspace, Enter, Esc, Ins, Home, End, Page Up, Page Down");
    expect(touches.dite("Flèche haut, Flèche bas, Flèche gauche, Flèche droite, Flèches")).toBe("Up Arrow, Down Arrow, Left Arrow, Right Arrow, Arrow keys");
    expect(touches.dite("Maj+clic, Maj+glisser, Double-clic, Double-clic sur son en-tête, champ vide")).toBe(
      "Shift+click, Shift+drag, Double-click, Double-click its header, empty field",
    );
  });

  it("le nom d'un réglage ne répète pas son thème", async () => {
    const { heritage } = await charger();
    const themes = heritage.parTheme("projet");
    const noms = (titre: string) => themes.find((t) => t.titre === titre)!.reglages.map((r) => r.nom);
    expect(noms("Approvals")).toContain("Git commits");
    expect(noms("Network").some((n) => n.startsWith("Network"))).toBe(false);
    expect(noms("Dictate").some((n) => n.startsWith("Voice"))).toBe(false);
    expect(noms("Converse").some((n) => n.startsWith("Conversation"))).toBe(false);
    expect(heritage.afficher("compactAt", 0)).toBe("never");
    expect(heritage.afficher("contextMax", 200_000)).toBe("200,000 tokens");
  });

  it("la recherche cite chaque approbation sous le nom que montre sa ligne", async () => {
    const { rubriques, securite } = await charger();
    const cites = rubriques.rubriquesApplication(true).flatMap((r) => r.reglages.map((x) => x.nom));
    for (const k of securite.APPROVAL_KINDS) expect(cites).toContain(`Approval: ${k.label}`);
    for (const nom of ["Option added to the project", "Project playbook", "Playbook for all projects"]) expect(cites).toContain(`Approval: ${nom}`);
  });
});

describe("les raccourcis en anglais", () => {
  it("les groupes, les touches et les gestes se disent", async () => {
    const { raccourcis } = await charger();
    const groupes = raccourcis.raccourcis(null);
    expect(groupes.map((g) => g.titre)).toEqual(["Everywhere", "Canvas", "Thread"]);
    const touches = groupes.flatMap((g) => g.lignes.map((l) => l.touches));
    expect(touches).toEqual(expect.arrayContaining(["Shift+click", "Shift+drag", "Double-click", "Enter, Esc", "Tab, Shift+Tab", "Up Arrow, empty field", "Arrow keys"]));
    // Tout y est traduit : plus un accent, plus un nom de touche en français.
    expect(touches.filter((t) => /[éèêàç]|Maj|clic\b|Entrée/.test(t))).toEqual([]);
  });
});

it("les dates suivent la région", async () => {
  const { dates } = await charger();
  expect(dates.dateHeure("2026-12-05T09:04:00")).toMatch(/^Dec 5, 2026/);
});
