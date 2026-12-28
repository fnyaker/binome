// emballer.sh sur un faux build : le paquet a tout ce que Binome et les
// licences demandent, et rien de plus.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

const ICI = fileURLToPath(new URL("..", import.meta.url));
const PART = "io.github.fnyaker.binome";
const APPLIS = ["wordcraft", "gridcraft", "deckcraft"];
const travail = mkdtempSync(join(tmpdir(), "artcraft-"));
after(() => rmSync(travail, { recursive: true }));

const section = (id, ...octets) => [id, octets.length, ...octets];
const nommee = (nom, ...suite) => section(0, nom.length, ...Buffer.from(nom), ...suite);
const ENTETE = [0, 0x61, 0x73, 0x6d, 1, 0, 0, 0];
const TYPES = section(1, 0);

function build(appli) {
  const d = join(travail, `build-${appli}`);
  mkdirSync(join(d, "snippets/a"), { recursive: true });
  writeFileSync(join(d, `${appli}-web.js`), "export default 1;");
  const outils = nommee("target_features", 7);
  writeFileSync(join(d, `${appli}-web_bg.wasm`), Buffer.from([...ENTETE, ...TYPES, ...nommee("name", 1, 2, 3), ...nommee(".debug_info", 1), ...outils]));
  writeFileSync(join(d, "snippets/a/inline0.js"), "export {};");
  return d;
}

const emballer = (appli, sortie, dossier = build(appli)) =>
  execFileSync(join(ICI, "emballer.sh"), [appli, dossier, sortie], { stdio: "pipe", encoding: "utf8" });

for (const appli of APPLIS)
  test(`le paquet de ${appli}`, () => {
    const paquet = join(travail, `${appli}.binome-plugin`);
    emballer(appli, paquet);
    const d = join(travail, `ouvert-${appli}`);
    execFileSync("unzip", ["-q", paquet, "-d", d]);
    const lire = (c) => readFileSync(join(d, c), "utf8");
    const json = (c) => JSON.parse(lire(c));

    const plugin = json("plugin.json");
    const reglages = JSON.parse(readFileSync(join(ICI, appli, "appli.json"), "utf8"));
    assert.equal(plugin.name, appli);
    assert.equal(plugin.license, "MIT OR Apache-2.0");
    assert.match(plugin.description, /non officiel/);
    const [regle, ...autres] = plugin.extensions[PART].ouvre;
    assert.deepEqual(autres, []);
    assert.deepEqual(readdirSync(join(d, PART, "modeles")), [regle.modele]);

    const carte = `${PART}/modeles/${regle.modele}`;
    const modele = json(`${carte}/modele.json`);
    assert.equal(modele.id, regle.modele);
    const [parametre] = modele.parametres;
    assert.deepEqual([parametre.nom, parametre.sorte, parametre.motif], [regle.parametre, "fichier", regle.motif]);
    assert.deepEqual(modele.manifeste, { fichiers: ["{{fichier}}"], fichiersEcrits: ["{{fichier}}"] });
    for (const f of reglages.formats) assert.ok(regle.motif.includes(f));

    const js = lire(`${carte}/carte.js`);
    const { APPLI, Logique } = new Function(`${js.split("// Un logiciel ArtCraft")[0]}\nreturn { APPLI, Logique };`)();
    const wasm = `${PART}/fichiers/${appli}-web_bg.wasm`;
    assert.equal(APPLI.id, appli);
    assert.equal(APPLI.poids, statSync(join(d, wasm)).size);
    assert.ok(APPLI.memoire > 0);
    assert.equal(typeof Logique.creerSession, "function");
    assert.ok(js.length < 2 ** 21);

    // Sans les sections de débogage, et rien d'autre en moins.
    const attendu = [...ENTETE, ...TYPES, ...nommee("target_features", 7)];
    assert.deepEqual([...readFileSync(join(d, wasm))], attendu);
    assert.equal(lire(`${PART}/fichiers/snippets/a/inline0.js`), "export {};");

    assert.match(lire("licences/LICENSE-MIT"), /MIT License[\s\S]*ArtCraft Team/);
    assert.match(lire("licences/LICENSE-APACHE"), /Apache License/);
    for (const f of ["NOTICE", "ATTRIBUTION.md", "NOTICE-craft-libs"]) assert.ok(lire(`licences/${f}`).length > 1000);
    assert.match(lire("AVIS.md"), /non officiel[\s\S]*marques/);
  });

test("le même build donne le même paquet, à l'octet près", () => {
  const [a, b] = ["a", "b"].map((n) => join(travail, `${n}.binome-plugin`));
  emballer("gridcraft", a);
  emballer("gridcraft", b);
  assert.deepEqual(readFileSync(a), readFileSync(b));
});

test("un appel faux est refusé avec sa raison, sans rien écrire", () => {
  const sortie = join(travail, "non.binome-plugin");
  const vide = join(travail, "vide");
  mkdirSync(vide);
  for (const [appli, dossier, raison] of [
    ["paint", build("gridcraft"), /Appli inconnue/],
    ["gridcraft", vide, /gridcraft-web\.js/],
  ]) {
    assert.throws(() => emballer(appli, sortie, dossier), (e) => raison.test(e.stderr));
    assert.throws(() => statSync(sortie));
  }
  const tronque = build("gridcraft");
  writeFileSync(join(tronque, "gridcraft-web_bg.wasm"), "pas du wasm");
  assert.throws(() => emballer("gridcraft", sortie, tronque), (e) => /WebAssembly/.test(e.stderr));
  assert.throws(() => statSync(sortie));
});

test("le catalogue dit ce qui sera téléchargé et ce que ça ouvre", () => {
  const paquet = join(travail, "gridcraft.binome-plugin");
  emballer("gridcraft", paquet);
  const [ligne, ...autres] = JSON.parse(
    execFileSync(process.execPath, [join(ICI, "cataloguer.mjs"), "https://a.fr/plugins/", paquet], { encoding: "utf8" }),
  );
  assert.deepEqual(autres, []);
  assert.match(ligne.empreinte, /^[0-9a-f]{64}$/);
  assert.deepEqual(
    [ligne.nom, ligne.titre, ligne.adresse, ligne.poids],
    ["gridcraft", "GridCraft", "https://a.fr/plugins/gridcraft.binome-plugin", statSync(paquet).size],
  );
  assert.deepEqual(ligne.ouvre, [{ motif: "**/*.xlsx", modele: "classeur", parametre: "fichier" }]);
});
