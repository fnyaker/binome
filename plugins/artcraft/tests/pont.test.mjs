// Ce que la carte fait des fichiers que PhotoCraft lui donne.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { fauxBinome } from "./faux-binome.mjs";

const source = readFileSync(new URL("../photocraft/pont.js", import.meta.url), "utf8");
const Pont = new Function("binome", `${source}\nreturn Pont;`)(fauxBinome());

/** Un .psd réduit à ce que la carte en lit. */
function psd(nombre, ...reglages) {
  const calques = Buffer.concat([Buffer.alloc(6), ...reglages.map((r) => Buffer.from(`8BIM${r}`)), Buffer.alloc(12)]);
  calques.writeUInt32BE(calques.length - 4, 0);
  calques.writeInt16BE(nombre, 4);
  const longueur = Buffer.alloc(4);
  longueur.writeUInt32BE(calques.length);
  // Après l'en-tête : des couleurs (2 octets), des ressources (un « 8BIMTySh » qui n'est pas un calque).
  const ressources = Buffer.from("8BIMTySh");
  return new Uint8Array(Buffer.concat([Buffer.alloc(26), Buffer.from([0, 0, 0, 2, 9, 9, 0, 0, 0, ressources.length]), ressources, longueur, calques]));
}
const SANS_CALQUES = new Uint8Array(26 + 12);

test("un .psd a des calques à garder, ou pas", () => {
  assert.equal(Pont.aDesCalques(psd(1, "luni")), false);
  assert.equal(Pont.aDesCalques(psd(-1)), false);
  assert.equal(Pont.aDesCalques(psd(0)), false);
  assert.equal(Pont.aDesCalques(SANS_CALQUES), false);
  assert.equal(Pont.aDesCalques(psd(2)), true);
  assert.equal(Pont.aDesCalques(psd(-3)), true);
  assert.equal(Pont.aDesCalques(psd(1, "luni", "TySh")), true);
  assert.equal(Pont.aDesCalques(psd(1, "lfx2")), true);
  // Une partie d'un fichier plus grand se lit à sa place.
  const large = new Uint8Array(500);
  large.set(psd(2), 100);
  assert.equal(Pont.aDesCalques(large.subarray(100)), true);
});

function banc(nom, plus = {}) {
  const b = { rendus: [], demandes: 0, rates: [] };
  b.r = Pont.creerReception({
    nom,
    aPlat: () => b.demandes++,
    convertir: async (o, type) => [...o, type],
    rendre: (d) => b.rendus.push(d),
    rate: (t) => b.rates.push(t),
    patience: 10,
    ...plus,
  });
  return b;
}
const PNG = new Uint8Array([1]);
const attendre = (ms) => new Promise((ok) => setTimeout(ok, ms));

test("une image à plat s'enregistre seule, au format qu'elle avait", async () => {
  const b = banc("a.b.png");
  await b.r.recevoir("a.b.psd", psd(1));
  assert.deepEqual([b.demandes, b.rendus], [1, []]);
  await b.r.recevoir("a.b.png", PNG);
  assert.deepEqual(b.rendus, [{ name: "a.b.png", bytes: PNG, calques: null }]);
  for (const [nom, type] of [["a.JPG", "image/jpeg"], ["a.jpeg", "image/jpeg"], ["a.webp", "image/webp"]]) {
    const c = banc(nom);
    await c.r.recevoir("a.psd", psd(1));
    await c.r.recevoir("a.png", PNG);
    assert.deepEqual(c.rendus, [{ name: nom, bytes: [1, type], calques: null }]);
  }
  await attendre(30);
  assert.deepEqual(b.rates, []);
});

test("ses calques l'accompagnent, et la suivent ensuite", async () => {
  const b = banc("a.png");
  for (const calques of [psd(2), psd(1)]) {
    await b.r.recevoir("a.psd", calques);
    await b.r.recevoir("a.png", PNG);
    assert.equal(b.rendus.at(-1).calques, calques);
  }
  const c = banc("a.png", { rangee: true });
  await c.r.recevoir("a.psd", psd(1));
  await c.r.recevoir("a.png", PNG);
  assert.ok(c.rendus[0].calques);
});

test("un .psd s'enregistre tel quel", async () => {
  const b = banc("a.psd");
  b.r.attendre();
  await b.r.recevoir("a.psd", PNG);
  assert.deepEqual([b.demandes, b.rendus], [0, [{ name: "a.psd", bytes: PNG }]]);
  await attendre(30);
  assert.deepEqual(b.rates, []);
});

test("ce qu'on n'a pas demandé est une copie", async () => {
  const b = banc("a.png");
  await b.r.recevoir("a.png", PNG);
  await b.r.recevoir("b.psd", PNG);
  assert.deepEqual(b.rendus.map((d) => [d.name, d.export]), [["a.png", true], ["b.psd", true]]);
});

test("une image qui ne vient pas, ou ne se convertit pas, se dit", async () => {
  const b = banc("a.png");
  b.r.attendre();
  await attendre(30);
  assert.equal(b.rates.length, 1);
  assert.match(b.rates[0], /fenêtres attend/);
  await b.r.recevoir("a.psd", psd(2));
  await attendre(30);
  assert.equal(b.rates.length, 2);
  // Trop tard : l'image seule n'est plus celle qu'on attendait.
  await b.r.recevoir("a.png", PNG);
  assert.equal(b.rendus[0].export, true);
  const c = banc("a.webp", { convertir: () => Promise.reject(new Error("non")) });
  await c.r.recevoir("a.psd", psd(1));
  await c.r.recevoir("a.png", PNG);
  assert.deepEqual([c.rendus, c.rates], [[], ["l'image n'a pas pu être mise en .webp (non)."]]);
});

test("PhotoCraft reçoit l'image sous un nom qu'il rend toujours en .psd", () => {
  // Une extension qu'il sait écrire lui ferait rendre l'image, sans ses calques.
  assert.equal(Pont.nomDepose("photo.v2.png", false), "photo.v2.png ");
  assert.equal(Pont.nomDepose("affiche.JPG", false), "affiche.JPG ");
  assert.equal(Pont.nomDepose("affiche.jpg", true), "affiche.psd");
  assert.equal(Pont.nomDepose("fiche.psd", false), "fiche.psd");
});
