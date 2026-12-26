// Le SDK des cartes dit la vérité (docs/sdk-cartes.md) : les types donnés à
// qui écrit une carte sont ceux du pont, et la documentation nomme tout.

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { type Binome as Pont, type Fenetre, installerPont } from "../pont-carte";
import type { Binome } from "./binome";

// Vérifié par `tsc` : l'un vaut l'autre, dans les deux sens.
const versSdk = (p: Pont): Binome => p;
const versPont = (s: Binome): Pont => s;
type Memes<A, B> = [keyof A, keyof B] extends [keyof B, keyof A] ? true : false;
const memesNoms: Memes<Pont, Binome> & Memes<Pont["fichiers"], Binome["fichiers"]> & Memes<Pont["etat"], Binome["etat"]> = true;

const lire = (chemin: string) => readFileSync(new URL(chemin, import.meta.url), "utf8");

describe("le SDK des cartes", () => {
  it("nomme tout ce que le pont offre", () => {
    expect(memesNoms && versPont(versSdk({} as Pont))).toEqual({});
    const parent = { postMessage: () => {} };
    const init = { carte: "c", titre: "C", etat: {}, theme: "encre", lignes: { html: 1, js: 2 } };
    const pont = installerPont(init, { fenetre: window as Fenetre, parent });
    const offert = Object.keys(pont.binome);
    pont.arreter();
    const types = lire("./binome.d.ts");
    const doc = lire("../../../../docs/sdk-cartes.md");
    expect(offert.length).toBeGreaterThan(10);
    for (const nom of offert) {
      expect(types).toMatch(new RegExp(`^  ${nom}[:(]`, "m"));
      expect(doc).toContain(`binome.${nom}`);
    }
  });
});
