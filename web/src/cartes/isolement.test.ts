// L'isolement côté page (docs/cartes.md § 2) : ce que l'en-tête
// Connection-Allowlist ne ferme pas dans tous les navigateurs.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { isoler } from "./isolement";

const NOMS = ["RTCPeerConnection", "webkitRTCPeerConnection", "mozRTCPeerConnection"];
const f = window as unknown as Record<string, unknown>;
let signaler: ReturnType<typeof vi.fn<(m: string) => void>>;
let arreter: () => void;

beforeEach(() => {
  for (const n of NOMS) f[n] = class {};
  signaler = vi.fn<(m: string) => void>();
  arreter = isoler(window, signaler);
});

afterEach(() => {
  arreter();
  for (const n of NOMS) delete f[n];
  document.body.replaceChildren();
});

/** Laisse passer les observateurs du document (des microtâches). */
const tour = () => Promise.resolve();

describe("l'isolement d'une page de carte", () => {
  it("retire WebRTC avant le code de la carte", () => {
    for (const n of NOMS) expect(n in window, n).toBe(false);
  });

  it.each(["iframe", "frame", "object", "embed"])("retire un cadre imbriqué : %s", async (nom) => {
    document.body.append(document.createElement(nom));
    await tour();
    expect(document.querySelector(nom)).toBeNull();
    expect(signaler).toHaveBeenCalledExactlyOnceWith(
      `Cadre imbriqué retiré (<${nom}>) : une carte ne peut pas contenir d'autre page.`,
    );
  });

  it("retire aussi ceux d'un bloc ajouté d'un coup, et garde le reste", async () => {
    const bloc = document.createElement("div");
    bloc.innerHTML = "texte<p>gardé</p><section><iframe></iframe><iframe></iframe></section>";
    document.body.append("texte seul", bloc);
    await tour();
    expect(bloc.innerHTML).toBe("texte<p>gardé</p><section></section>");
    expect(signaler).toHaveBeenCalledTimes(2);
  });

  it("voit dans un arbre fantôme, même fermé", async () => {
    const hote = document.createElement("div");
    document.body.append(hote);
    const racine = hote.attachShadow({ mode: "closed" });
    racine.append(document.createElement("iframe"), document.createElement("p"));
    await tour();
    expect(racine.innerHTML).toBe("<p></p>");
  });

  it("s'arrête et rend les arbres fantômes comme avant", async () => {
    arreter();
    document.body.append(document.createElement("iframe"));
    const racine = document.createElement("div").attachShadow({ mode: "open" });
    racine.append(document.createElement("iframe"));
    await tour();
    expect(document.querySelector("iframe")).not.toBeNull();
    expect(racine.querySelector("iframe")).not.toBeNull();
    expect(signaler).not.toHaveBeenCalled();
  });
});
