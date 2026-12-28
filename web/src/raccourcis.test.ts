import { createRoot } from "solid-js";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ACTIONS, type Action, type Regles } from "./actions";
import type { Settings } from "./api";
import { api } from "./api";
import { REGLABLES, actionDe, avecTouches, combinaisonsDe, combinaisonsPour, conflitDe, raccourcis, regler, suivreRegles, touchesVues } from "./raccourcis";
import { REGLAGES_CHANGES } from "./securite";

const REGLES: Regles = { emergencyShortcut: "Ctrl+Shift+Backspace", voiceShortcut: "Ctrl+Space", captureShortcut: "Ctrl+Alt+C", shortcuts: {} };
const avec = (shortcuts: Record<string, string>): Regles => ({ ...REGLES, shortcuts });
const de = (id: string) => (ACTIONS as readonly Action[]).find((a) => a.id === id)!;
const touches = (g: ReturnType<typeof raccourcis>, geste: string) => g.flatMap((x) => x.lignes).find((l) => l.geste === geste)?.touches;
const t = (key: string, plus: object = {}) => ({ key, code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, defaultPrevented: false, ...plus });
const ctrl = (key: string, plus: object = {}) => t(key, { ctrlKey: true, ...plus });

describe("les raccourcis", () => {
  it("ceux que l'humain a réglés sont dits tels qu'il les a réglés", () => {
    const g = raccourcis({ emergencyShortcut: "Ctrl+Alt+K", voiceShortcut: "Alt+V", captureShortcut: "Ctrl+Alt+C", shortcuts: { annuler: "Alt+Z" } });
    expect(touches(g, "Arrêt d'urgence")).toBe("Ctrl+Alt+K");
    expect(touches(g, "Maintenir pour parler")).toBe("Alt+V");
    expect(touches(g, "Capturer l'écran partagé")).toBe("Ctrl+Alt+C");
    expect(touches(g, "Annuler")).toBe("Alt+Z");
    expect(touches(g, "Rétablir")).toBe("Ctrl+Maj+Z");
  });

  it("sans les réglages, ceux qui en dépendent se taisent", () => {
    const g = raccourcis(null);
    expect(touches(g, "Arrêt d'urgence")).toBeUndefined();
    expect(touches(g, "Annuler")).toBe("Ctrl+Z");
    expect(touches(g, "Chercher et agir")).toBe("Ctrl+K");
    expect(g.map((x) => x.titre)).toEqual(["Partout", "Canevas", "Fil"]);
    expect(g.map((x) => x.lignes.length)).toEqual([4, 15, 5]);
  });

  it("un geste n'est dit qu'une fois", () => {
    const gestes = raccourcis(null).flatMap((g) => g.lignes.map((l) => `${g.titre} ${l.geste}`));
    expect(new Set(gestes).size).toBe(gestes.length);
  });

  it("ceux qui se règlent", () => {
    expect(REGLABLES.map((a) => a.id)).toEqual(["palette", "raccourcis", "annuler", "retablir", "toutChoisir", "dupliquer", "grouper", "supprimer", "toutVoir", "zoomerChoix", "taille"]);
  });
});

describe("l'action d'une touche", () => {
  it("celles d'origine, avec leurs autres écritures", () => {
    const attendues: [object, string][] = [
      [ctrl("k"), "palette"],
      [t("?", { shiftKey: true }), "raccourcis"],
      [ctrl("z"), "annuler"],
      [ctrl("Z", { shiftKey: true }), "retablir"],
      [ctrl("y"), "retablir"],
      [ctrl("a"), "toutChoisir"],
      [ctrl("d"), "dupliquer"],
      [ctrl("g"), "grouper"],
      [t("Delete"), "supprimer"],
      [t("Backspace"), "supprimer"],
      [t("!", { shiftKey: true, code: "Digit1" }), "toutVoir"],
      [t("2", { shiftKey: true, code: "Digit2" }), "zoomerChoix"],
      [ctrl("à", { code: "Digit0" }), "taille"],
    ];
    for (const regles of [null, REGLES]) for (const [e, id] of attendues) expect(actionDe(e as KeyboardEvent, regles), id).toBe(id);
    for (const e of [t("k"), ctrl("k", { altKey: true }), ctrl("K", { shiftKey: true }), ctrl("j"), t("Enter"), t("ArrowUp")]) expect(actionDe(e, REGLES)).toBeNull();
  });

  it("réglée, elle remplace toutes celles d'origine", () => {
    const r = avec({ retablir: "Alt+R" });
    expect(actionDe(t("r", { altKey: true }), r)).toBe("retablir");
    expect(actionDe(ctrl("y"), r)).toBeNull();
    expect(actionDe(ctrl("Z", { shiftKey: true }), r)).toBeNull();
  });

  it("déjà servie, elle ne fait rien de plus", () => {
    expect(actionDe(ctrl("k", { defaultPrevented: true }), REGLES)).toBeNull();
  });

  it("deux fois la même : la première de la liste, et d'abord l'arrêt, la voix et la capture", () => {
    expect(actionDe(ctrl("z"), avec({ dupliquer: "Ctrl+Z" }))).toBe("annuler");
    expect(actionDe(ctrl("Backspace", { shiftKey: true }), avec({ dupliquer: "Ctrl+Maj+Retour arrière" }))).toBeNull();
    expect(actionDe(ctrl(" "), avec({ dupliquer: "Ctrl+Espace" }))).toBeNull();
  });
});

describe("les conflits", () => {
  it("aucun d'origine", () => {
    for (const a of ACTIONS as readonly Action[]) expect(conflitDe(a, REGLES), a.id).toBeNull();
  });

  it("dits des deux côtés", () => {
    const r = avec({ dupliquer: "Ctrl+Z" });
    expect(conflitDe(de("dupliquer"), r)).toBe("Ctrl+Z sert aussi à « Annuler » : change l'un des deux.");
    expect(conflitDe(de("annuler"), r)).toBe("Ctrl+Z sert aussi à « Dupliquer le choix » : change l'un des deux.");
    expect(conflitDe(de("grouper"), r)).toBeNull();
  });

  it("avec une seconde écriture d'origine, ou un raccourci réglé ailleurs", () => {
    expect(conflitDe(de("dupliquer"), avec({ dupliquer: "Ctrl+Y" }))).toBe("Ctrl+Y sert aussi à « Rétablir » : change l'un des deux.");
    expect(conflitDe(de("dupliquer"), avec({ dupliquer: "Ctrl+Alt+C" }))).toContain("« Capturer l'écran partagé »");
    expect(conflitDe(de("arret"), { ...REGLES, voiceShortcut: "Ctrl+Shift+Backspace" })).toContain("« Maintenir pour parler »");
    // Un raccourci vide n'est celui de personne.
    expect(conflitDe(de("arret"), { ...REGLES, emergencyShortcut: "", voiceShortcut: "" })).toBeNull();
  });
});

describe("régler", () => {
  it("retient un écart seulement", () => {
    expect(regler({}, de("annuler"), "Alt+Z")).toEqual({ annuler: "Alt+Z" });
    expect(regler({ annuler: "Alt+Z", palette: "Alt+K" }, de("annuler"), "Ctrl+Z")).toEqual({ palette: "Alt+K" });
    const avant = { annuler: "Alt+Z" };
    expect(regler(avant, de("annuler"), null)).toEqual({});
    expect(avant).toEqual({ annuler: "Alt+Z" });
  });
});

describe("ce que l'interface en montre", () => {
  beforeEach(() => vi.restoreAllMocks());
  it("suit les réglages, au départ puis à chaque changement", async () => {
    const lus = vi.spyOn(api, "settings").mockResolvedValue({ ...REGLES, shortcuts: { annuler: "Alt+Z" } } as unknown as Settings);
    expect(avecTouches("Annuler", "annuler")).toBe("Annuler (Ctrl+Z)");
    expect(combinaisonsPour("retablir")).toEqual(["Ctrl+Maj+Z", "Ctrl+Y"]);
    await createRoot(async (fermer) => {
      suivreRegles();
      window.dispatchEvent(new Event("focus"));
      await vi.waitFor(() => expect(touchesVues("annuler")).toBe("Alt+Z"));
      expect(lus).toHaveBeenCalledOnce();
      window.dispatchEvent(new CustomEvent(REGLAGES_CHANGES, { detail: avec({ annuler: "Alt+U" }) }));
      expect(avecTouches("Annuler", "annuler")).toBe("Annuler (Alt+U)");
      fermer();
      window.dispatchEvent(new CustomEvent(REGLAGES_CHANGES, { detail: REGLES }));
      expect(touchesVues("annuler")).toBe("Alt+U");
    });
    window.dispatchEvent(new CustomEvent(REGLAGES_CHANGES, { detail: REGLES }));
    expect(touchesVues("annuler")).toBe("Alt+U");
  });

  it("une lecture qui échoue laisse les raccourcis d'origine ; un changement arrivé avant elle l'emporte", async () => {
    const panne = vi.spyOn(api, "settings").mockRejectedValue(new Error("non"));
    await createRoot(async (fermer) => {
      suivreRegles();
      await vi.waitFor(() => expect(panne).toHaveBeenCalled());
      fermer();
    });
    let rendre!: (s: Settings) => void;
    vi.spyOn(api, "settings").mockReturnValue(new Promise((ok) => (rendre = ok)));
    await createRoot(async (fermer) => {
      suivreRegles();
      window.dispatchEvent(new CustomEvent(REGLAGES_CHANGES, { detail: avec({ annuler: "Alt+N" }) }));
      rendre(avec({ annuler: "Alt+V" }) as unknown as Settings);
      await Promise.resolve();
      await Promise.resolve();
      expect(touchesVues("annuler")).toBe("Alt+N");
      fermer();
    });
  });
});

describe("ce qui n'a pas de touches à soi", () => {
  it("un geste de la main, ou un raccourci pas encore lu, n'a aucune combinaison", () => {
    expect(combinaisonsDe(de("note"), REGLES)).toEqual([]);
    expect(combinaisonsDe(de("reglages"), REGLES)).toEqual([]);
    expect(combinaisonsDe(de("arret"), null)).toEqual([]);
  });

  it("une action sans touches ne montre rien", () => {
    expect(touchesVues("reglages")).toBe("");
  });
});
