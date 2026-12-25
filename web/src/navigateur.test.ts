import { afterEach, describe, expect, it, vi } from "vitest";

import {
  type VuNavigateur,
  dire,
  estNavigateur,
  gesteClavier,
  parDefaut,
  pointDansLaPage,
  suivre,
  urlNavigateur,
} from "./navigateur";

const vu = (p: Partial<VuNavigateur> = {}): VuNavigateur => ({
  agent: "a1",
  adresse: "https://exemple.fr/",
  titre: "Exemple",
  charge: false,
  injoignable: false,
  onglets: [],
  taille: { nom: "pc", largeur: 1280, hauteur: 800 },
  humain: false,
  question: null,
  bloques: [],
  ...p,
});

describe("la carte Navigateur", () => {
  it("se reconnaît à son manifeste", () => {
    expect(estNavigateur({ manifeste: { navigateur: true } })).toBe(true);
    for (const manifeste of [undefined, null, {}, { navigateur: false }, { navigateur: "oui" }]) {
      expect(estNavigateur({ manifeste })).toBe(false);
    }
  });

  it("joint le moteur par sa propre adresse", () => {
    expect(urlNavigateur("p1", { protocol: "https:", host: "pc.ts.net" })).toMatch(
      /^wss:\/\/pc\.ts\.net\/ws\/navigateur\/p1\?token=/,
    );
  });

  it("dit en mots ce qui se passe", () => {
    expect(dire(null, "Assistant")).toBe("Fermé");
    expect(dire(vu({ humain: true }), "Assistant")).toBe("Tu as la main");
    expect(dire(vu({ charge: true }), "Assistant")).toBe("Se charge");
    expect(dire(vu({ injoignable: true }), "Assistant")).toBe("Page injoignable");
    expect(dire(vu(), "Assistant")).toBe("Assistant a la main");
    // Ce qui compte d'abord : qui a la main.
    expect(dire(vu({ humain: true, charge: true, injoignable: true }), "x")).toBe("Tu as la main");
  });

  it("propose d'abord l'agent montré, sinon le premier du projet", () => {
    const agents = [{ id: "a1" }, { id: "a2" }];
    expect(parDefaut(agents, "a2")).toBe("a2");
    expect(parDefaut(agents, "parti")).toBe("a1");
    expect(parDefaut(agents, null)).toBe("a1");
    expect(parDefaut([], null)).toBe("");
  });
});

describe("un clic sur l'image", () => {
  const cadre = { left: 100, top: 50, width: 640, height: 400 };
  const taille = { largeur: 1280, hauteur: 800 };
  it("tombe au même endroit de la page, à toute échelle", () => {
    expect(pointDansLaPage(cadre, taille, 100, 50)).toEqual({ x: 0, y: 0 });
    expect(pointDansLaPage(cadre, taille, 420, 150)).toEqual({ x: 640, y: 200 });
    expect(pointDansLaPage(cadre, taille, 740, 450)).toEqual({ x: 1280, y: 800 });
  });
  it("à côté de l'image, ne touche rien", () => {
    for (const [x, y] of [
      [99, 60],
      [741, 60],
      [200, 49],
      [200, 451],
    ]) {
      expect(pointDansLaPage(cadre, taille, x, y)).toBeNull();
    }
    expect(pointDansLaPage({ ...cadre, width: 0 }, taille, 100, 60)).toBeNull();
    expect(pointDansLaPage({ ...cadre, height: 0 }, taille, 100, 50)).toBeNull();
  });
});

describe("le clavier dans la page", () => {
  const touche = (key: string, p: Partial<KeyboardEvent> = {}) =>
    gesteClavier({
      key,
      ctrlKey: false,
      altKey: false,
      metaKey: false,
      shiftKey: false,
      isComposing: false,
      getModifierState: () => false,
      ...p,
    });
  it("envoie un caractère tel qu'il s'écrit", () => {
    expect(touche("a")).toBe("a");
    expect(touche("A", { shiftKey: true })).toBe("A");
    expect(touche("+")).toBe("+");
    expect(touche("é")).toBe("é");
    expect(touche(" ")).toBe("Space");
  });
  it("envoie les touches nommées et les raccourcis", () => {
    for (const k of ["Backspace", "Tab", "Enter", "PageUp", "PageDown", "End", "Home", "Delete"]) expect(touche(k)).toBe(k);
    for (const k of ["ArrowLeft", "ArrowUp", "ArrowRight", "ArrowDown"]) expect(touche(k)).toBe(k);
    expect(touche("Tab", { shiftKey: true })).toBe("Shift+Tab");
    expect(touche("a", { ctrlKey: true })).toBe("Control+a");
    expect(touche("ArrowLeft", { altKey: true, metaKey: true })).toBe("Alt+Meta+ArrowLeft");
    expect(touche("Z", { ctrlKey: true, shiftKey: true })).toBe("Control+Shift+Z");
  });
  it("AltGr écrit, ce n'est pas un raccourci", () => {
    const altgr = { ctrlKey: true, altKey: true, getModifierState: (m: string) => m === "AltGraph" };
    expect(touche("@", altgr)).toBe("@");
  });
  it("laisse au champ ce qui s'y compose ou s'y colle", () => {
    expect(touche("e", { isComposing: true })).toBeNull();
    for (const k of ["Dead", "Process", "Unidentified", "Shift", "Control", "F5"]) expect(touche(k)).toBeNull();
    expect(touche("v", { ctrlKey: true })).toBeNull();
    expect(touche("V", { metaKey: true })).toBeNull();
    expect(touche("v")).toBe("v");
  });
  it("Maj+Échap sort de la page", () => {
    expect(touche("Escape", { shiftKey: true })).toBe("sortir");
    expect(touche("Escape")).toBe("Escape");
  });
});

class Prise {
  static ouvertes: Prise[] = [];
  static OPEN = 1;
  binaryType = "";
  readyState = 0;
  envoyes: unknown[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(public url: string) {
    Prise.ouvertes.push(this);
  }
  send(t: string) {
    this.envoyes.push(JSON.parse(t));
  }
  close() {
    this.readyState = 3;
    this.onclose?.();
  }
  ouvrir() {
    this.readyState = 1;
    this.onopen?.();
  }
}

describe("la liaison avec le moteur", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    Prise.ouvertes = [];
  });
  const lancer = () => {
    vi.useFakeTimers();
    vi.stubGlobal("WebSocket", Prise);
    const recu: unknown[] = [];
    const lien = suivre("ws://x", {
      etat: (e) => recu.push(["etat", e]),
      image: (i) => recu.push(["image", i]),
      erreur: (t) => recu.push(["erreur", t]),
      liee: (l) => recu.push(["liee", l]),
    });
    return { recu, lien };
  };

  it("trie l'état, les images et les erreurs", () => {
    const { recu } = lancer();
    const [p] = Prise.ouvertes;
    expect(p.binaryType).toBe("blob");
    p.ouvrir();
    const etat = { type: "etat", ouverts: ["a1"], vu: null };
    p.onmessage!({ data: JSON.stringify(etat) });
    p.onmessage!({ data: JSON.stringify({ type: "erreur", texte: "non" }) });
    p.onmessage!({ data: "pas du JSON" });
    p.onmessage!({ data: JSON.stringify({ type: "autre" }) });
    const image = new Blob(["x"]);
    p.onmessage!({ data: image });
    expect(recu).toEqual([
      ["liee", true],
      ["etat", etat],
      ["erreur", "non"],
      ["image", image],
    ]);
  });

  it("n'envoie que reliée, et redit l'agent regardé après une coupure", () => {
    const { recu, lien } = lancer();
    const [p] = Prise.ouvertes;
    lien.dire({ type: "retour" });
    expect(p.envoyes).toEqual([]);
    p.ouvrir();
    expect(p.envoyes).toEqual([]);
    lien.dire({ type: "voir", agent: "a2" });
    lien.dire({ type: "retour" });
    expect(p.envoyes).toEqual([{ type: "voir", agent: "a2" }, { type: "retour" }]);
    p.close();
    expect(recu.at(-1)).toEqual(["liee", false]);
    vi.advanceTimersByTime(1999);
    expect(Prise.ouvertes).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(Prise.ouvertes).toHaveLength(2);
    Prise.ouvertes[1].ouvrir();
    expect(Prise.ouvertes[1].envoyes).toEqual([{ type: "voir", agent: "a2" }]);
  });

  it("fermée par la carte, elle ne revient pas", () => {
    const { lien, recu } = lancer();
    lien.fermer();
    expect(Prise.ouvertes[0].readyState).toBe(3);
    expect(recu).toEqual([]);
    vi.advanceTimersByTime(60_000);
    expect(Prise.ouvertes).toHaveLength(1);
  });

  it("fermée pendant l'attente, elle ne revient pas non plus", () => {
    const { lien } = lancer();
    Prise.ouvertes[0].close();
    lien.fermer();
    vi.advanceTimersByTime(60_000);
    expect(Prise.ouvertes).toHaveLength(1);
  });
});
