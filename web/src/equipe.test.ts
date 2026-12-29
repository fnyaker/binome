import { afterEach, describe, expect, it } from "vitest";

import type { ProjectAgent } from "./api";
import {
  type Budget,
  type Ligne,
  type Somme,
  PERIODES,
  carteEquipe,
  coutDe,
  dollars,
  estEquipe,
  jetons,
  lireBudget,
  nomLimite,
  parAgent,
  parModele,
  total,
  partDuBudget,
  phraseBudget,
  quandRepart,
  rangs,
  temps,
} from "./equipe";
import { choisirLangue } from "./langues/langue";

const somme = (s: Partial<Somme> = {}): Somme => ({
  tours: 1,
  entree: 0,
  sortie: 0,
  cache: 0,
  estimes: 0,
  cout: 0,
  sansCout: 0,
  dureeMs: 0,
  ...s,
});
const ligne = (agent: string, modele: string, s: Partial<Somme> = {}, harness = "claude"): Ligne => ({
  projet: "p",
  projetNom: "P",
  agent,
  agentNom: agent.toUpperCase(),
  harness,
  modele,
  ...somme(s),
});
const sans = (t: string) => t.replace(/[\u00a0\u202f]/g, " ");

describe("la carte", () => {
  it("se reconnaît, et on va d'abord à celle du canevas affiché", () => {
    expect(estEquipe({ manifeste: { equipe: true } })).toBe(true);
    for (const manifeste of [{ equipe: "oui" }, {}, null, undefined]) expect(estEquipe({ manifeste })).toBe(false);
    const el = (canvas: string, equipe = true) => ({ canvas, manifeste: { equipe } });
    const tous = { a: el("autre"), b: el("root"), n: el("root", false) };
    expect(carteEquipe(tous, "root")).toBe("b");
    expect(carteEquipe(tous, "vide")).toBe("a");
    expect(carteEquipe({ n: tous.n }, "root")).toBeNull();
  });

  it("range les sous-agents sous celui qui les a créés", () => {
    const a = (id: string, spawnedBy?: string) => ({ id, name: id, harness: "x", spawnedBy }) as ProjectAgent;
    const vus = rangs([a("s1", "b"), a("a"), a("b"), a("orphelin", "parti"), a("s2", "b")]);
    expect(vus.map((r) => [r.agent.id, r.sous])).toEqual([
      ["a", false],
      ["b", false],
      ["s1", true],
      ["s2", true],
      ["orphelin", false],
    ]);
  });
});

describe("les montants", () => {
  it("s'écrivent en français, au centime, ou plus fin quand c'est peu", () => {
    expect([0, 1_000_000, 1_234_567_890].map(dollars).map(sans)).toEqual(["0,00 $", "1,00 $", "1 234,57 $"]);
    expect([4_999, 5_000, 40].map(dollars).map(sans)).toEqual(["moins de 0,01 $", "0,01 $", "moins de 0,01 $"]);
  });

  it("les jetons et le temps se lisent d'un coup d'œil", () => {
    expect([0, 999, 1000, 12_345, 999_949, 999_950, 2_500_000].map(jetons).map(sans)).toEqual(["0", "999", "1 k", "12,3 k", "999,9 k", "1 M", "2,5 M"]);
    expect([0, 59_999, 60_000, 3_600_000, 3_900_000, 5_430_000].map(temps)).toEqual(["0 s", "59 s", "1 min", "1 h", "1 h 05", "1 h 30"]);
  });

  it("un coût inconnu se dit, un coût partiel aussi", () => {
    expect(sans(coutDe(somme({ cout: 20_000 })))).toBe("0,02 $");
    expect(coutDe(somme({ tours: 2, sansCout: 2 }))).toBe("coût inconnu");
    expect(sans(coutDe(somme({ tours: 2, sansCout: 1, cout: 20_000 })))).toBe("au moins 0,02 $");
    expect(coutDe(somme({ tours: 0 }))).toBe("rien");
  });
});

describe("les regroupements", () => {
  const lignes = [
    ligne("a", "x", { cout: 3, entree: 1 }),
    ligne("b", "x", { cout: 5, sansCout: 1, estimes: 1 }),
    ligne("a", "y", { cout: 4, sortie: 2, cache: 7, dureeMs: 9 }),
    ligne("a", "x", { cout: 1 }, "codex"),
  ];
  it("par agent, le plus cher d'abord", () => {
    const g = parAgent(lignes);
    expect(g.map((l) => [l.cle, l.nom, l.somme.cout])).toEqual([
      ["a", "A", 8],
      ["b", "B", 5],
    ]);
    expect(g[0].somme).toEqual(somme({ tours: 3, cout: 8, entree: 1, sortie: 2, cache: 7, dureeMs: 9 }));
  });
  it("tous les tours ensemble", () => {
    const l = [ligne("a", "x", { tours: 1, cout: 5, entree: 9 }), ligne("b", "", { tours: 2, cout: 6, entree: 1 })];
    expect(total(l)).toMatchObject({ tours: 3, cout: 11, entree: 10 });
    expect(total([])).toEqual({ tours: 0, entree: 0, sortie: 0, cache: 0, estimes: 0, cout: 0, sansCout: 0, dureeMs: 0 });
  });

  it("par modèle et par harness ; un modèle sans nom porte celui du harness", () => {
    const g = parModele([...lignes, ligne("c", "", { cout: 0, entree: 9 }), ligne("c", "z", { cout: 0, entree: 10 })], (h) => h.toUpperCase());
    expect(g.map((l) => [l.nom, l.somme.cout])).toEqual([
      ["x (CLAUDE)", 8],
      ["y (CLAUDE)", 4],
      ["x (CODEX)", 1],
      ["z (CLAUDE)", 0],
      ["CLAUDE", 0],
    ]);
  });
  it("à coût égal, celui qui a pris le plus de jetons", () => {
    const g = parAgent([ligne("a", "x", { cout: 5, entree: 1 }), ligne("b", "x", { cout: 5, entree: 9 })]);
    expect(g.map((l) => l.cle)).toEqual(["b", "a"]);
  });
});

describe("les budgets", () => {
  const b = (o: Partial<Budget>): Budget => ({ period: "month", ...o });
  it("la part utilisée est celle du plafond le plus proche", () => {
    const s = somme({ cout: 2_500_000, entree: 100, sortie: 100, dureeMs: 60_000 });
    expect(partDuBudget(b({ cents: 1000 }), s)).toBe(25);
    expect(partDuBudget(b({ cents: 1000, tokens: 400 }), s)).toBe(50);
    expect(partDuBudget(b({ minutes: 1 }), s)).toBe(100);
    expect(partDuBudget(b({ minutes: 4 }), s)).toBe(25);
    expect(partDuBudget(b({ tokens: 1 }), s)).toBe(100);
    expect(partDuBudget(b({}), s)).toBe(0);
  });
  it("se disent en une phrase", () => {
    const s = somme({ cout: 2_500_000, entree: 1500, dureeMs: 60_000 });
    expect(sans(phraseBudget(b({ cents: 1000, period: "day" }), s))).toBe("2,50 $ sur 10,00 $ en 24 heures");
    expect(sans(phraseBudget(b({ tokens: 2000, minutes: 120, period: "total" }), s))).toBe("1,5 k jetons sur 2 k, 1 min de travail sur 2 h, depuis le début");
    expect(sans(phraseBudget(b({ tokens: 2000, minutes: 120, period: "day" }), s))).toBe("1,5 k jetons sur 2 k, 1 min de travail sur 2 h, en 24 heures");
    expect(sans(phraseBudget(b({ tokens: 2000, period: "total" }), s))).toBe("1,5 k jetons sur 2 k, depuis le début");
    expect(sans(phraseBudget(b({ minutes: 60, period: "week" }), s))).toContain("en 7 jours");
    expect(sans(phraseBudget(b({ minutes: 60 }), s))).toContain("en 30 jours");
  });
  it("un champ vide retire un plafond, et un budget vide disparaît", () => {
    expect(lireBudget(b({ cents: 5 }), "cents", "12,5")).toEqual(b({ cents: 1250 }));
    expect(lireBudget(b({ cents: 5 }), "cents", "0.001")).toBeNull();
    expect(lireBudget(undefined, "tokens", "2 000")).toEqual({ tokens: 2000, period: "month" });
    expect(lireBudget(b({ tokens: 5, minutes: 6 }), "minutes", "7.6")).toEqual(b({ tokens: 5, minutes: 8 }));
    expect(lireBudget(b({ tokens: 5, minutes: 6 }), "tokens", " ")).toEqual(b({ minutes: 6 }));
    expect(lireBudget(b({ tokens: 5 }), "tokens", "")).toBeUndefined();
    expect(lireBudget(b({ cents: 5, tokens: 6 }), "tokens", "")).toEqual(b({ cents: 5 }));
    expect(lireBudget(b({ cents: 5, tokens: 6 }), "cents", "")).toEqual(b({ tokens: 6 }));
    expect(lireBudget(undefined, "minutes", "1")).toEqual(b({ minutes: 1 }));
    expect(lireBudget(undefined, "tokens", "1000000000000")).toEqual(b({ tokens: 1e12 }));
    for (const faux of ["-1", "0", "beaucoup", "1e30"]) expect(lireBudget(b({ tokens: 5 }), "tokens", faux)).toBeNull();
  });
});

describe("les limites d'abonnement", () => {
  const l = { id: "plan/x", nom: null, reserve: null, utilise: 1, renouvelle: null, fenetre: null, epuisee: false };
  it("portent le nom de leur durée, sinon celui du harness", () => {
    expect(nomLimite({ ...l, fenetre: "PT5H", nom: "5-hour limit", reserve: "Plan usage" })).toBe("Fenêtre de 5 h");
    expect(nomLimite({ ...l, id: "plan/seven_day", fenetre: "P7D", nom: "Weekly limit" })).toBe("Semaine");
    expect(nomLimite({ ...l, id: "seven_day_opus/seven_day", fenetre: "P7D", nom: "Weekly limit", reserve: "Opus weekly" })).toBe("Semaine (Opus weekly)");
    expect(nomLimite({ ...l, fenetre: "P1M" })).toBe("Mois");
    expect(nomLimite({ ...l, fenetre: "PT12H" })).toBe("Fenêtre de 12 h");
    for (const fenetre of ["P1DPT5H", "PT5H30M"]) expect(nomLimite({ ...l, fenetre })).toBe("plan/x");
    expect(nomLimite({ ...l, fenetre: "PT90M", nom: "Autre" })).toBe("Autre");
    expect(nomLimite({ ...l, id: "credits/x", reserve: "Credits" })).toBe("Credits");
    expect(nomLimite(l)).toBe("plan/x");
  });
  it("disent quand elles repartent", () => {
    const la = Date.parse("2026-12-26T10:00:00Z");
    expect(quandRepart(null, la)).toBeNull();
    expect(quandRepart("n'importe quoi", la)).toBeNull();
    expect(quandRepart("2026-12-26T09:59:00Z", la)).toBe("renouvelée");
    expect(quandRepart("2026-12-26T10:00:00Z", la)).toBe("renouvelée");
    expect(quandRepart("2026-12-27T10:00:00Z", la)).toBe("repart dans 1 j");
    expect(quandRepart("2026-12-26T10:00:30Z", la)).toBe("repart dans 1 min");
    expect(quandRepart("2026-12-26T12:30:00Z", la)).toBe("repart dans 2 h 30");
    expect(quandRepart("2026-12-29T11:00:00Z", la)).toBe("repart dans 3 j");
  });
});

it("les périodes d'un budget, telles qu'on les choisit", () => {
  expect(PERIODES.map((p) => p.libelle)).toEqual(["24 heures", "7 jours", "30 jours", "depuis le début"]);
});

describe("en anglais", () => {
  afterEach(() => choisirLangue("fr", {}));

  it("les montants s'écrivent à la façon de la région", () => {
    choisirLangue("en", { "{montant} $": "${montant}", "{heures} h {minutes}": "{heures} h {minutes} min" });
    expect(dollars(1_234_560_000)).toBe("$1,234.56");
    expect(jetons(12_345)).toBe("12.3 k");
    expect(temps(3_900_000)).toBe("1 h 05 min");
  });
});
