// Recopie un module WebAssembly sans ses sections de débogage : noms des
// fonctions, DWARF, outils qui l'ont produit. Le code n'est pas touché.
// Usage : node sections.mjs <entrée.wasm> <sortie.wasm>
import { readFileSync, writeFileSync } from "node:fs";

const [, , entree, sortie] = process.argv;
const b = readFileSync(entree);
if (b.length < 8 || b.readUInt32LE(0) !== 0x6d736100) {
  console.error(`« ${entree} » n'est pas un module WebAssembly.`);
  process.exit(1);
}
let p = 8;
const entier = () => {
  let [n, rang, o] = [0, 1, 0];
  do {
    o = b[p++];
    n += (o & 127) * rang;
    rang *= 128;
  } while (o & 128);
  return n;
};
const enTrop = (nom) => nom === "name" || nom === "producers" || nom === "sourceMappingURL" || nom.startsWith(".debug");
const gardes = [b.subarray(0, 8)];
while (p < b.length) {
  const debut = p;
  const id = b[p++];
  const longueur = entier();
  const fin = p + longueur;
  let nom = "";
  if (id === 0) {
    const n = entier();
    nom = b.toString("utf8", p, p + n);
  }
  if (!enTrop(nom)) gardes.push(b.subarray(debut, fin));
  p = fin;
}
writeFileSync(sortie, Buffer.concat(gardes));
