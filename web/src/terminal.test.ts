import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { api } from "./api";
import { iconeDe } from "./cartes/liste";
import {
  AIDE_DIAGNOSTICS,
  AIDE_TERMINAL_PC,
  COULEURS,
  type EtatTerminal,
  TOUCHES,
  carteTerminal,
  direTerminal,
  estTerminal,
  estReponse,
  gesteTouche,
  redresser,
  suivreTerminal,
  urlTerminal,
} from "./terminal";

const terminal = (change: Partial<EtatTerminal> = {}): EtatTerminal => ({
  lieu: { sorte: "projet" },
  nom: "Conteneur du projet",
  phase: "ouvert",
  code: null,
  raison: null,
  ...change,
});

describe("carte Terminal", () => {
  it("se reconnaît à son manifeste", () => {
    expect(estTerminal({ manifeste: { terminal: true } })).toBe(true);
    for (const manifeste of [undefined, null, {}, { terminal: 1 }, { code: true }]) expect(estTerminal({ manifeste })).toBe(false);
  });

  it("a son icône et ses routes", async () => {
    expect(iconeDe({ kind: "carte", manifeste: { terminal: true }, modele: null } as never)).toBe("terminal");
    const appel = vi.fn(async (_u: string, _i: RequestInit) => new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", appel);
    await api.terminal.lieux("p", "c");
    await api.terminal.ouvrir("p", "c", { lieu: { sorte: "pc" }, accord: true, cols: 80, rows: 24 });
    await api.terminal.fermer("p", "c");
    vi.unstubAllGlobals();
    const route = "/api/projects/p/terminal/c";
    expect(appel.mock.calls.map(([u, i]) => [i.method, u, i.body])).toEqual([
      [undefined, route, undefined],
      ["POST", route, '{"lieu":{"sorte":"pc"},"accord":true,"cols":80,"rows":24}'],
      ["DELETE", route, undefined],
    ]);
  });

  it("préfère celle du canevas affiché", () => {
    const m = { terminal: true };
    const elements = { n: { canvas: "root" }, a: { canvas: "autre", manifeste: m }, b: { canvas: "root", manifeste: m } };
    expect(carteTerminal(elements, "root")).toBe("b");
    expect(carteTerminal(elements, "ailleurs")).toBe("a");
    expect(carteTerminal({ n: { canvas: "root" } }, "root")).toBeNull();
  });

  it("dit où il est, et comment il a fini", () => {
    expect(direTerminal(terminal())).toBe("Conteneur du projet");
    expect(direTerminal(terminal({ phase: "preparation" }))).toBe("Conteneur du projet : préparation…");
    expect(direTerminal(terminal({ phase: "fini", code: 0 }))).toBe("Terminé");
    expect(direTerminal(terminal({ phase: "fini" }))).toBe("Terminé");
    expect(direTerminal(terminal({ phase: "fini", code: 2 }))).toBe("Terminé (code 2)");
    expect(direTerminal(terminal({ phase: "fini", raison: "Pas d'image." }))).toBe("Pas d'image.");
  });

  it("laisse le shell prendre les touches, sauf copier, coller et sortir", () => {
    const t = (key: string, change = {}, choisi = false) =>
      gesteTouche(
        { key, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false, defaultPrevented: false, ...change },
        choisi,
      );
    const ctrl = { ctrlKey: true };
    expect(t("a")).toBe("shell");
    expect(t("c")).toBe("shell");
    expect(t("Escape")).toBe("shell");
    expect(t("Escape", { shiftKey: true })).toBe("sortir");
    expect(t("c", ctrl)).toBe("shell");
    expect(t("c", ctrl, true)).toBe("copier");
    expect(t("C", { ...ctrl, shiftKey: true })).toBe("copier");
    expect(t("c", { metaKey: true })).toBe("copier");
    expect(t("v", ctrl)).toBe("coller");
    expect(t("V", { ...ctrl, shiftKey: true })).toBe("coller");
    expect(t("v", { ...ctrl, altKey: true })).toBe("shell");
    expect(t("v")).toBe("shell");
    expect(t("v", { ...ctrl, metaKey: true })).toBe("shell");
    expect(t("k", ctrl, true)).toBe("shell");
    expect(t("Backspace", { ...ctrl, shiftKey: true, defaultPrevented: true })).toBe("rien");
  });

  it("retrouve l'endroit d'un clic sur une carte réduite", () => {
    expect(redresser(150, 100, 0.5)).toBe(200);
    expect(redresser(150, 100, 1)).toBe(150);
  });

  it("prend ses couleurs au thème et donne au téléphone ses touches", () => {
    expect(Object.values(COULEURS).every((c) => c.startsWith("--"))).toBe(true);
    expect(TOUCHES.map((t) => t.nom)).toEqual(["Échap", "Tab", "Ctrl+C", "Ctrl+D", "↑", "↓", "←", "→"]);
    expect(COULEURS.background).not.toBe(COULEURS.foreground);
    expect(Object.fromEntries(TOUCHES.map((t) => [t.titre, t.envoi]))).toEqual({
      Échap: "\x1b",
      Tabulation: "\t",
      Interrompre: "\x03",
      "Fin de saisie": "\x04",
      Haut: "\x1b[A",
      Bas: "\x1b[B",
      Gauche: "\x1b[D",
      Droite: "\x1b[C",
    });
  });
});

class Prise {
  static OPEN = 1;
  static ouvertes: Prise[] = [];
  readyState = 0;
  binaryType = "";
  envoyes: (string | Uint8Array)[] = [];
  onopen?: () => void;
  onmessage?: (e: { data: unknown }) => void;
  onclose?: () => void;
  constructor(public url: string) {
    Prise.ouvertes.push(this);
  }
  ouvrir() {
    this.readyState = 1;
    this.onopen!();
  }
  send(m: string | Uint8Array) {
    this.envoyes.push(m);
  }
  close() {
    this.readyState = 3;
    this.onclose!();
  }
}

describe("suivreTerminal", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    Prise.ouvertes = [];
    vi.stubGlobal("WebSocket", Prise);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
  const lancer = () => {
    const recu: unknown[] = [];
    const lien = suivreTerminal("ws://x", {
      etat: (t) => recu.push(["etat", t]),
      rejoue: () => recu.push("rejoue"),
      direct: () => recu.push("direct"),
      sortie: (o) => recu.push([...o]),
      liee: (l) => recu.push(["liee", l]),
    });
    return { recu, lien };
  };

  it("trie ce que dit le moteur", () => {
    const { recu } = lancer();
    const [p] = Prise.ouvertes;
    expect(p.binaryType).toBe("arraybuffer");
    p.ouvrir();
    const dire = (m: unknown) => p.onmessage!({ data: JSON.stringify(m) });
    dire({ t: "etat", terminal: null });
    dire({ t: "rejoue" });
    p.onmessage!({ data: new Uint8Array([104, 105]).buffer });
    dire({ t: "direct" });
    expect(recu).toEqual([["liee", true], ["etat", null], "rejoue", [104, 105], "direct"]);
  });

  it("envoie la frappe en octets, la taille en JSON, une fois relié", () => {
    const { lien } = lancer();
    const [p] = Prise.ouvertes;
    lien.taper("perdu");
    p.ouvrir();
    lien.taper("é");
    lien.octets("\x1b\xff");
    lien.tailler({ cols: 80, rows: 24 });
    expect(p.envoyes.slice(0, 2).map((o) => [...(o as Uint8Array)])).toEqual([[195, 169], [27, 255]]);
    expect(p.envoyes[2]).toBe('{"cols":80,"rows":24}');
  });

  it("se relie après une coupure, pas après sa fermeture", () => {
    const { recu, lien } = lancer();
    Prise.ouvertes[0].ouvrir();
    Prise.ouvertes[0].close();
    expect(recu.at(-1)).toEqual(["liee", false]);
    vi.advanceTimersByTime(1999);
    expect(Prise.ouvertes).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(Prise.ouvertes).toHaveLength(2);
    Prise.ouvertes[1].close();
    lien.fermer();
    vi.advanceTimersByTime(5000);
    expect(Prise.ouvertes).toHaveLength(2);
    // Relié, fermer ferme aussi la prise.
    const autre = suivreTerminal("ws://x", new Proxy({}, { get: () => () => {} }) as Parameters<typeof suivreTerminal>[1]);
    Prise.ouvertes[2].ouvrir();
    autre.fermer();
    expect(Prise.ouvertes[2].readyState).toBe(3);
  });

  it("joint le moteur comme la page, avec le jeton", () => {
    vi.stubGlobal("sessionStorage", { getItem: (cle: string) => (cle === "binome.token" ? "tok" : null), setItem: () => {} });
    expect(urlTerminal("p1", "c1")).toBe(`ws://${location.host}/ws/projects/p1/terminal/c1?token=tok`);
    const u = (protocol: string) => urlTerminal("p1", "c1", { protocol, host: "pc:7070" });
    expect(u("http:")).toMatch(/^ws:\/\/pc:7070\/ws\/projects\/p1\/terminal\/c1\?token=/);
    expect(u("https:")).toMatch(/^wss:/);
  });
});

it("les réglages disent ce que chacun permet", () => {
  expect(AIDE_TERMINAL_PC).toContain("après un accord à chaque fois");
  expect(AIDE_DIAGNOSTICS).toContain("s'il est déjà installé");
});

it("une réponse de xterm n'est pas une frappe", () => {
  expect(estReponse("\x1b[?1;2c")).toBe(true);
  expect(estReponse("\x1b[A")).toBe(true);
  expect(estReponse("ls\r")).toBe(false);
  expect(estReponse("\r")).toBe(false);
});
