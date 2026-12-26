import { describe, expect, it } from "vitest";

import type { Fiche } from "./flux/modele";

import type { Settings } from "./api";
import type { HarnessCommand } from "./chat";
import {
  COMMANDES_BINOME,
  avecContexteModele,
  commandesDe,
  commandesFlux,
  completeCommand,
  contexteHerite,
  contexteModele,
  insertCommand,
  jauge,
  jetons,
  lireNombre,
  libelleHandoff,
  sansMesure,
} from "./contexte";

const ctx = (used: number, max: number | null, compactAt = 80, estimated = false) => ({ used, max, compactAt, estimated });
const ESP = "\u202f";

describe("jauge du contexte", () => {
  it("groupe les jetons par milliers, à la française", () => {
    expect(jetons(0)).toBe("0");
    expect(jetons(999)).toBe("999");
    expect(jetons(200000)).toBe(`200${ESP}000`);
    expect(jetons(1234567)).toBe(`1${ESP}234${ESP}567`);
  });

  it("n'existe pas sans session", () => {
    expect(jauge(null)).toBeNull();
    expect(jauge(undefined)).toBeNull();
  });

  it("dit pourquoi il n'y a pas de chiffres", () => {
    // Le premier tour travaille déjà, la mesure vient avec sa réponse.
    for (const e of ["starting", "thinking", "waiting"] as const) expect(sansMesure(e)).toBe("premier tour…");
    for (const e of ["idle", "error", "needsAuth", undefined] as const) expect(sansMesure(e)).toBe("pas de session");
  });

  it("donne utilisé / max, la part remplie et le seuil", () => {
    expect(jauge(ctx(50000, 200000))).toEqual({
      texte: `50${ESP}000 / 200${ESP}000`,
      part: 0.25,
      seuil: 0.8,
      depasse: false,
      estimation: false,
      titre: `Contexte : 50${ESP}000 / 200${ESP}000 jetons (25 %), compactage automatique à 80 %`,
    });
  });

  it("passe à l'accent au seuil, pas avant", () => {
    expect(jauge(ctx(159999, 200000))!.depasse).toBe(false);
    expect(jauge(ctx(160000, 200000))!.depasse).toBe(true);
    expect(jauge(ctx(250000, 200000))!.part).toBe(1);
    expect(jauge(ctx(250000, 200000))!.titre).toContain("(125 %)");
  });

  it("marque une estimation", () => {
    const j = jauge(ctx(1200, 32000, 80, true))!;
    expect(j.texte).toBe(`≈ 1${ESP}200 / 32${ESP}000`);
    expect(j.estimation).toBe(true);
    expect(j.titre).toBe(`Contexte : environ 1${ESP}200 / 32${ESP}000 jetons (3 %, estimation), compactage automatique à 80 %`);
  });

  it("sans contexte max ni seuil, rien ne se remplit ni ne dépasse", () => {
    expect(jauge(ctx(1200, null, 80, true))).toEqual({
      texte: `≈ 1${ESP}200`,
      part: 0,
      seuil: null,
      depasse: false,
      estimation: true,
      titre: `Contexte : environ 1${ESP}200 jetons (estimation), contexte max inconnu`,
    });
    const jamais = jauge(ctx(190000, 200000, 0))!;
    expect(jamais.seuil).toBeNull();
    expect(jamais.depasse).toBe(false);
    expect(jamais.titre).toBe(`Contexte : 190${ESP}000 / 200${ESP}000 jetons (95 %), pas de compactage automatique`);
    expect(jauge(ctx(1200, null))!.titre).toBe(`Contexte : 1${ESP}200 jetons, contexte max inconnu`);
    // Un contexte max nul ne divise pas par zéro.
    expect(jauge(ctx(5, 0))!.part).toBe(0);
    expect(jauge(ctx(5, 0))!.depasse).toBe(false);
  });
});

const compact: HarnessCommand = { name: "compact", description: "Compacte le contexte", hint: null };
const web: HarnessCommand = { name: "web", description: "Cherche", hint: "requête" };

describe("complétion des commandes", () => {
  it("propose les commandes de Binome puis celles du harness", () => {
    const c = completeCommand("/", 1, [compact, web])!;
    expect(c).toMatchObject({ start: 0, end: 1 });
    expect(c.items.map((i) => i.name)).toEqual(["compacter", "vider", "contexte", "arreter", "compact", "web"]);
    expect(COMMANDES_BINOME.map((i) => i.name)).toEqual(["compacter", "vider", "contexte", "arreter"]);
    expect(COMMANDES_BINOME.every((i) => i.description.length > 0)).toBe(true);
  });

  it("filtre sur ce qui est tapé, sans tenir compte de la casse", () => {
    expect(completeCommand("/COMP", 5, [compact])!.items.map((i) => i.name)).toEqual(["compacter", "compact"]);
    expect(completeCommand("/w", 2, [compact, web])!.items).toEqual([web]);
    expect(completeCommand("/zzz", 4, [compact])).toBeNull();
  });

  it("accepte des mentions avant la commande", () => {
    const c = completeCommand("@Assistant /vi", 14, [])!;
    expect(c).toMatchObject({ start: 11, end: 14 });
    expect(c.items.map((i) => i.name)).toEqual(["vider"]);
    expect(completeCommand("@a @b /", 7, [])).not.toBeNull();
    expect(completeCommand("@a  @b\t/vi", 10, [])).toMatchObject({ start: 7 });
  });

  it("accepte les chiffres et la ponctuation des noms de commandes", () => {
    const v2: HarnessCommand = { name: "v2:a-b_c", description: "Version 2", hint: null };
    expect(completeCommand("/v2:a-b_c", 9, [v2])!.items).toEqual([v2]);
  });

  it("ne propose rien ailleurs qu'en début de message", () => {
    expect(completeCommand("bonjour /comp", 13, [])).toBeNull();
    expect(completeCommand("a/comp", 6, [])).toBeNull();
    expect(completeCommand("/compacter ", 11, [])).toBeNull();
    expect(completeCommand("", 0, [])).toBeNull();
    // Le curseur doit être dans la commande.
    expect(completeCommand("/comp", 0, [])).toBeNull();
  });

  it("une commande du harness au nom d'une commande de Binome n'apparaît qu'une fois", () => {
    const double = { name: "vider", description: "autre", hint: null };
    expect(completeCommand("/vi", 3, [double])!.items).toEqual([COMMANDES_BINOME[1]]);
  });

  it("remplace la saisie par la commande et un espace", () => {
    const c = completeCommand("@A /co suite", 6, [])!;
    expect(insertCommand("@A /co suite", c, "contexte")).toEqual({ text: "@A /contexte suite", caret: 13 });
    const d = completeCommand("/co", 3, [])!;
    expect(insertCommand("/co", d, "compacter")).toEqual({ text: "/compacter ", caret: 11 });
  });

  it("réunit les commandes des agents visés, sans doublon", () => {
    const commands = { a1: [compact, web], a2: [compact], a3: [] };
    expect(commandesDe(commands, ["a1", "a2"])).toEqual([compact, web]);
    expect(commandesDe(commands, ["a2", "inconnu"])).toEqual([compact]);
    expect(commandesDe(commands, [])).toEqual([]);
  });
});

const app = (): Settings =>
  ({
    harnesses: {
      opencode: { enabled: true, model: null, effort: null, models: { fort: { contextMax: 200000, compactAt: 70 } } },
      pi: { enabled: true, model: null, effort: null },
    },
  }) as unknown as Settings;

describe("commandes des flux", () => {
  it("propose ceux qu'on a allumés et qui se lancent par leur nom", () => {
    const f = (id: string, actif: boolean, declencheurs: object[], champs: object[] = [], description = "") =>
      ({
        id, actif, nom: `Flux ${id}`, description, liens: [],
        noeuds: [{ id: "d", sorte: "depart", nom: "Départ", x: 0, y: 0, params: { declencheurs, champs } }],
      }) as unknown as Fiche;
    const c = [{ genre: "outil" }, { genre: "commande" }];
    expect(commandesFlux([f("É", true, c, [{ nom: "sujet" }, { nom: "b" }], "Relit"), f("b", true, c), f("c", false, c), f("d", true, [{ genre: "outil" }])])).toEqual([
      { name: "flux-e", description: "Relit", hint: "sujet" },
      { name: "flux-b", description: "Flux b", hint: null },
    ]);
  });
});

describe("réglages du contexte", () => {
  it("lit la valeur d'un modèle, vide sans réglage", () => {
    expect(contexteModele(app(), "opencode", "fort")).toEqual({ contextMax: 200000, compactAt: 70 });
    expect(contexteModele(app(), "opencode", "rapide")).toEqual({});
    expect(contexteModele(app(), "pi", "x")).toEqual({});
    expect(contexteModele(app(), "absent", "x")).toEqual({});
    expect(contexteModele(app(), "opencode", null)).toEqual({});
  });

  it("change la valeur d'un modèle et retire ce qui hérite", () => {
    let s = avecContexteModele(app(), "opencode", "fort", { contextMax: null });
    expect(s.harnesses.opencode.models).toEqual({ fort: { compactAt: 70 } });
    s = avecContexteModele(s, "opencode", "fort", { compactAt: null });
    expect(s.harnesses.opencode.models).toEqual({});
    s = avecContexteModele(s, "pi", "local", { contextMax: 32000 });
    expect(s.harnesses.pi).toEqual({ enabled: true, model: null, effort: null, models: { local: { contextMax: 32000 } } });
    // Un harness sans préférences les reçoit par défaut.
    s = avecContexteModele(app(), "codex", "m", { compactAt: 90 });
    expect(s.harnesses.codex).toEqual({ enabled: true, model: null, effort: null, models: { m: { compactAt: 90 } } });
    // L'original n'est pas touché.
    expect(app().harnesses.opencode.models!.fort).toEqual({ contextMax: 200000, compactAt: 70 });
  });

  it("hérite du modèle, puis du projet, puis de l'agent", () => {
    const s = app();
    expect(contexteHerite(s, {}, null, "opencode", "fort")).toEqual({
      max: 200000,
      compactAt: 70,
      sourceMax: "application",
      sourceSeuil: "application",
    });
    expect(contexteHerite(s, {}, null, "opencode", "rapide")).toEqual({
      max: null,
      compactAt: 80,
      sourceMax: "application",
      sourceSeuil: "application",
    });
    expect(contexteHerite(s, { contextMax: 64000, compactAt: null }, { compactAt: 0 }, "opencode", "fort")).toEqual({
      max: 64000,
      compactAt: 0,
      sourceMax: "projet",
      sourceSeuil: "agent",
    });
  });

  it("lit un nombre saisi : vide hérite, hors bornes ou illisible est ignoré", () => {
    expect(lireNombre("", "contextMax")).toBeNull();
    expect(lireNombre("  ", "compactAt")).toBeNull();
    expect(lireNombre("32000", "contextMax")).toBe(32000);
    expect(lireNombre("1000", "contextMax")).toBe(1000);
    expect(lireNombre("100000000", "contextMax")).toBe(100000000);
    expect(lireNombre("999", "contextMax")).toBeUndefined();
    expect(lireNombre("100000001", "contextMax")).toBeUndefined();
    expect(lireNombre("12.5", "contextMax")).toBeUndefined();
    expect(lireNombre("abc", "contextMax")).toBeUndefined();
    expect(lireNombre("0", "compactAt")).toBe(0);
    expect(lireNombre("10", "compactAt")).toBe(10);
    expect(lireNombre("100", "compactAt")).toBe(100);
    expect(lireNombre("9", "compactAt")).toBeUndefined();
    expect(lireNombre("101", "compactAt")).toBeUndefined();
    expect(lireNombre("-1", "compactAt")).toBeUndefined();
  });

  it("décrit un résumé de passation", () => {
    const h = { reason: "threshold", way: "harness", used: 170000, max: 200000 } as const;
    expect(libelleHandoff(h)).toBe(`seuil atteint · /compact du harness · 170${ESP}000 / 200${ESP}000 jetons`);
    expect(libelleHandoff({ ...h, reason: "command", way: "session", max: null })).toBe(
      `à ta demande · session neuve · 170${ESP}000 jetons`,
    );
    expect(libelleHandoff({ ...h, reason: "snapshot" })).toBe(`instantané · 170${ESP}000 / 200${ESP}000 jetons`);
    expect(libelleHandoff({ ...h, reason: "harness" })).toBe(`compacté seul par le harness · 170${ESP}000 / 200${ESP}000 jetons`);
  });
});
