// @vitest-environment node
import { describe, expect, it } from "vitest";

import type { Flux, Noeud, Sorte } from "./modele";
import type { EtatEtape, Etape, Recit } from "./recits";
import { avantElles, departsPossibles, effetsJoues, prets } from "./rejouer";

const n = (id: string, sorte: Sorte): Noeud => ({ id, nom: id.toUpperCase(), sorte, params: {}, x: 0, y: 0 });
const l = (de: string, vers: string) => ({ id: de + vers, de, sortie: "sortie", vers });
/** d → a → c → s → b (boucle) → s, b → w → fin ; p : jamais jouée. */
const flux: Flux = {
  nom: "F",
  description: "",
  noeuds: [n("d", "depart"), n("a", "agent"), n("c", "condition"), n("s", "script"), n("b", "boucle"), n("w", "afficher"), n("p", "publier")],
  liens: [l("d", "a"), l("a", "c"), l("c", "s"), l("s", "b"), l("b", "s"), l("b", "w"), l("c", "p")],
};
const e = (etat: EtatEtape, fois = 1): Etape => ({ etat, fois, passages: [] });
const etapes = { a: e("finie"), c: e("finie"), s: e("finie", 2), b: e("finie", 3), w: e("echouee"), perdue: e("finie") };

describe("rejouer une exécution", () => {
  it("on repart d'une étape atteinte qui existe encore, jamais du départ", () => {
    expect(departsPossibles(flux, { d: e("finie"), ...etapes }).map((x) => x.id)).toEqual(["a", "c", "s", "b", "w"]);
    expect(departsPossibles(flux, {})).toEqual([]);
  });

  it("dit quelles étapes agiraient de nouveau", () => {
    const noms = (depuis: string | null) => effetsJoues(flux, etapes, depuis).map((x) => x.id);
    expect(noms(null)).toEqual(["a", "s", "w"]);
    // Celle d'où l'on repart se refait de toute façon ; celles d'avant se gardent.
    expect(noms("a")).toEqual(["s", "w"]);
    expect(noms("c")).toEqual(["s", "w"]);
    // Une boucle ramène à elle-même sans que ça tourne en rond ici.
    expect(noms("s")).toEqual(["w"]);
    expect(noms("w")).toEqual([]);
  });

  it("chaque sorte qui agit est connue, comme dans le moteur", () => {
    const sortes: Sorte[] = ["agent", "modele", "script", "condition", "boucle", "reunir", "sous_flux", "saisie", "validation", "afficher", "lire", "publier", "resultat"];
    const tout: Flux = { ...flux, noeuds: sortes.map((s) => n(s, s)), liens: [] };
    const jouees = Object.fromEntries(sortes.map((s) => [s, e("finie")]));
    expect(effetsJoues(tout, jouees, null).map((x) => x.id)).toEqual(["agent", "script", "sous_flux", "afficher", "publier"]);
  });

  it("dit les étapes prêtes, et ce qui les précède", () => {
    const r = (etat: Recit["etat"]) => ({ etat, etapes: { ...etapes, s: e("pause"), w: e("pause") } });
    expect(prets(flux, r("en-cours")).map((x) => x.id)).toEqual(["s", "w"]);
    expect(prets(flux, r("arretee"))).toEqual([]);
    expect(avantElles(flux, etapes, "s").map((x) => x.id)).toEqual(["c", "b"]);
    expect(avantElles(flux, etapes, "a")).toEqual([]);
  });
});
