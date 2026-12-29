// Chaque texte des cartes a sa traduction, et rien ne traîne dans en.json.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const lire = (chemin) => readFileSync(new URL(`../${chemin}`, import.meta.url), "utf8");
const APPLIS = ["wordcraft", "gridcraft", "deckcraft", "photocraft"];
const en = JSON.parse(lire("commun/en.json"));
const codes = ["commun/logique.js", "commun/pont.js", "commun/carte.js", "photocraft/pont.js"].map(lire);

test("les textes des cartes sont traduits, tous et eux seuls", () => {
  const cles = [
    ...codes.flatMap((code) => [...code.matchAll(/binome\.texte\("([^"]+)"/g)].map((m) => m[1])),
    ...[...lire("commun/carte.html").matchAll(/>([^<>\n]+)</g)].map((m) => m[1]),
    ...APPLIS.map((a) => JSON.parse(lire(`${a}/appli.json`)).exemple),
  ];
  assert.deepEqual(Object.keys(en).sort(), [...new Set(cles)].sort());
});

test("une traduction garde les {noms} de sa clé", () => {
  const noms = (t) => (t.match(/\{\w+\}/g) ?? []).sort();
  for (const [cle, texte] of Object.entries(en)) assert.deepEqual(noms(texte), noms(cle), cle);
});

test("aucune phrase ne reste hors de binome.texte", () => {
  for (const code of codes) {
    const reste = code
      .replace(/^\s*(\/\/|\/?\*).*$/gm, "")
      .replace(/binome\.texte\("[^"]+"/g, "");
    assert.deepEqual(reste.match(/"[^"\n]*[a-zà-ÿ»] [«a-zà-ÿ][^"\n]*"|`[^`\n]*[a-zà-ÿ] [«a-zà-ÿ][^`\n]*`/g) ?? [], []);
  }
});
