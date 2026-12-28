// @vitest-environment node
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { describe, expect, it } from "vitest";

import { type Demande, type MessageDuBureau, ecrireDemande, lireMessage } from "./messages";

/** Un fichier du dépôt, hors de web/ : Stryker lance les tests d'une copie de
 * web/ rangée dans web/.stryker-tmp, alors on remonte jusqu'à le trouver. */
function lireDuDepot(chemin: string): string {
  let dossier = process.cwd();
  while (!existsSync(join(dossier, chemin))) {
    if (dossier === dirname(dossier)) throw new Error(`${chemin} est introuvable`);
    dossier = dirname(dossier);
  }
  return readFileSync(join(dossier, chemin), "utf8");
}

const vecteurs = JSON.parse(lireDuDepot("crates/binome-hublot/vecteurs.json")) as {
  vers_page: { nom: string; message: Record<string, unknown>; hex: string }[];
  refuses: { nom: string; hex: string }[];
  vers_bureau: Demande[];
};

const octets = (hex: string) => Uint8Array.from(Buffer.from(hex, "hex"));
const hex = (o: Uint8Array) => Buffer.from(o).toString("hex");
const json = (sorte: number, texte: string) => Uint8Array.from([sorte, ...new TextEncoder().encode(texte)]);

/** Le message lu, ses octets en hexadécimal comme dans vecteurs.json. */
const lisible = (m: MessageDuBureau | null) =>
  Object.fromEntries(Object.entries(m!).map(([k, v]) => [k, v instanceof Uint8Array ? hex(v) : v]));

describe("lire un message du bureau", () => {
  it("les vecteurs sont là", () => {
    expect(vecteurs.vers_page.length).toBeGreaterThanOrEqual(8);
    expect(vecteurs.refuses.length).toBeGreaterThanOrEqual(6);
    expect(vecteurs.vers_bureau.length).toBeGreaterThanOrEqual(14);
  });

  it.each(vecteurs.vers_page)("$nom", ({ message, hex }) => {
    expect(lisible(lireMessage(octets(hex)))).toEqual(message);
  });

  it.each(vecteurs.refuses)("refuse : $nom", ({ hex }) => {
    expect(lireMessage(octets(hex))).toBeNull();
  });

  it("lit au bon endroit d'un tampon plus grand", () => {
    const { hex: h, message } = vecteurs.vers_page[1];
    const grand = octets(`ffff${h}ee`);
    expect(lisible(lireMessage(grand.subarray(2, grand.length - 1)))).toEqual(message);
  });

  it("refuse chaque message coupé dans son en-tête, sans exception", () => {
    for (const [i, taille] of [[0, 18], [2, 5], [5, 5]]) {
      const entier = octets(vecteurs.vers_page[i].hex);
      for (let n = 0; n < taille; n++) {
        // L'image et le pointeur sans octets restent lisibles à partir de leur en-tête.
        const lu = lireMessage(entier.subarray(0, n));
        if ((i === 0 && n >= 15) || (i !== 0 && n >= 5)) expect(lu).not.toBeNull();
        else expect(lu).toBeNull();
      }
    }
  });

  /** Une image JPEG : écran de `l` par `h`, bande de `haut` sur `bande`. */
  const image = (l: number, h: number, haut: number, bande: number, drapeaux = 0) => {
    const o = new Uint8Array(16);
    const v = new DataView(o.buffer);
    o.set([1, 2, drapeaux]);
    [l, h, haut, bande].forEach((n, i) => v.setUint16(7 + 2 * i, n));
    return lireMessage(o);
  };

  it("une image tient dans un écran possible", () => {
    expect(image(3840, 2160, 0, 2160)).not.toBeNull();
    expect(image(1, 1, 0, 1)).not.toBeNull();
    expect(image(3841, 2160, 0, 2160)).toBeNull();
    expect(image(3840, 2161, 0, 2160)).toBeNull();
    expect(image(0, 800, 0, 800)).toBeNull();
    expect(image(1280, 0, 0, 0)).toBeNull();
    expect(image(1280, 800, 0, 0)).toBeNull();
    expect(image(1280, 800, 736, 64)).not.toBeNull();
    expect(image(1280, 800, 737, 64)).toBeNull();
  });

  it("laisse à qui l'a demandée une capture sans octets", () => {
    expect(lireMessage(octets("0400000002"))).toEqual({ sorte: "capture", id: 2, png: new Uint8Array() });
  });

  it("ne lit que le premier bit des drapeaux", () => {
    expect(image(10, 10, 0, 10, 0b10)).toMatchObject({ cle: false });
    expect(image(10, 10, 0, 10, 0b11)).toMatchObject({ cle: true });
  });

  it("un état mal fait est refusé", () => {
    const bon = { largeur: 1280, hauteur: 800, codec: "jpeg", images: 30, debit: 0 };
    const lire = (e: unknown) => lireMessage(json(3, JSON.stringify(e)));
    expect(lire(bon)).toEqual({ sorte: "etat", ...bon });
    expect(lire({ ...bon, neuf: 1 })).toEqual({ sorte: "etat", ...bon });
    for (const champ of Object.keys(bon)) {
      expect(lire({ ...bon, [champ]: undefined })).toBeNull();
      expect(lire({ ...bon, [champ]: "8" })).toBeNull();
      expect(lire({ ...bon, [champ]: -1 })).toBeNull();
    }
    for (const autre of [null, 3, "x", []]) expect(lire(autre)).toBeNull();
  });

  it("une réponse mal faite est refusée", () => {
    for (const mauvais of ["{}", '{"id":"3"}', '{"id":1.5}', '{"id":-1}', '{"id":4294967296}', "null", '{"id":3,"erreur":4}'])
      expect(lireMessage(json(5, mauvais))).toBeNull();
    expect(lireMessage(json(5, '{"id":0}'))).toEqual({ sorte: "reponse", id: 0 });
    expect(lireMessage(json(5, '{"id":4294967295,"erreur":null}'))).toEqual({ sorte: "reponse", id: 4294967295 });
    // Du texte qui n'est pas de l'UTF-8.
    expect(lireMessage(Uint8Array.from([5, ...Buffer.from('{"id":3,"erreur":"'), 0xff, ...Buffer.from('"}')]))).toBeNull();
  });
});

describe("écrire une demande", () => {
  it.each(vecteurs.vers_bureau.map((d) => [d.t, d] as const))("%s", (_, demande) => {
    const o = ecrireDemande(demande);
    expect(o[0]).toBe(16);
    expect(new TextDecoder().decode(o.subarray(1))).toBe(JSON.stringify(demande));
  });
});
