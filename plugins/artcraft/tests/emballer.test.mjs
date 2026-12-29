// emballer.sh sur un faux build : le paquet a tout ce que Binome et les
// licences demandent, et rien de plus.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

import { ALLEGE, LICENCES, OUTIL, faireBuild } from "./faux-build.mjs";

const ICI = fileURLToPath(new URL("..", import.meta.url));
const PART = "io.github.fnyaker.binome";
const APPLIS = ["wordcraft", "gridcraft", "deckcraft", "photocraft"];
const travail = mkdtempSync(join(tmpdir(), "artcraft-"));
after(() => rmSync(travail, { recursive: true }));

const build = (appli) => faireBuild(appli, join(travail, `build-${appli}`));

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
    assert.equal(plugin.license, "(MIT OR Apache-2.0) AND AGPL-3.0-only");
    assert.match(plugin.description, /non officiel/);
    const [regle, ...autres] = plugin.extensions[PART].ouvre;
    assert.deepEqual(autres, []);
    assert.deepEqual(readdirSync(join(d, PART, "modeles")), [regle.modele]);

    const carte = `${PART}/modeles/${regle.modele}`;
    const modele = json(`${carte}/modele.json`);
    assert.equal(modele.id, regle.modele);
    const [parametre] = modele.parametres;
    assert.deepEqual([parametre.nom, parametre.sorte, parametre.motif], [regle.parametre, "fichier", regle.motif]);
    const siens = reglages.calques ? ["{{fichier}}", "{{fichier}}.psd"] : ["{{fichier}}"];
    assert.deepEqual(modele.manifeste, { fichiers: siens, fichiersEcrits: siens, textes: { en: JSON.parse(readFileSync(join(ICI, "commun/en.json"), "utf8")) } });
    for (const f of reglages.formats) assert.ok(regle.motif.includes(f));

    const js = lire(`${carte}/carte.js`);
    const { APPLI, Logique, Pont } = new Function(`${js.split("// Un logiciel ArtCraft")[0]}\nreturn { APPLI, Logique, Pont };`)();
    const wasm = `${PART}/fichiers/${appli}-web_bg.wasm`;
    assert.equal(APPLI.id, appli);
    assert.equal(APPLI.poids, statSync(join(d, wasm)).size);
    assert.ok(APPLI.memoire > 0);
    assert.equal(typeof Logique.creerSession, "function");
    assert.deepEqual([APPLI.calques, "creerReception" in Pont], reglages.calques ? [true, true] : [undefined, false]);
    assert.ok(js.length < 2 ** 21);

    // Sans les sections de débogage, et rien d'autre en moins.
    assert.deepEqual([...readFileSync(join(d, wasm))], ALLEGE);
    assert.equal(lire(`${PART}/fichiers/snippets/a/inline0.js`), "export {};");

    // Celles du build, qui viennent des sources compilées.
    assert.deepEqual(readdirSync(join(d, "licences")).sort(), [...LICENCES].sort());
    for (const f of LICENCES) assert.equal(lire(`licences/${f}`), `texte de ${f}`);
    for (const f of LICENCES.filter((f) => !f.startsWith("LICENSE"))) assert.ok(lire("AVIS.md").includes(f), f);
    assert.match(lire("AVIS.md"), new RegExp(`${reglages.commit}[\\s\\S]*AGPL-3\\.0`));
    assert.match(lire("AVIS.md"), /non officiel[\s\S]*marques/);
  });

test("les agents ont PhotoCraft sans fenêtre, dans le dossier du projet seulement", () => {
  const d = join(travail, "ouvert-photocraft");
  assert.deepEqual(APPLIS.filter((a) => existsSync(join(travail, `ouvert-${a}`, "mcp.json"))), ["photocraft"]);
  const { mcpServers } = JSON.parse(readFileSync(join(d, "mcp.json"), "utf8"));
  assert.deepEqual(Object.keys(mcpServers), ["photocraft"]);
  const lanceur = join(d, mcpServers.photocraft.command);
  const outil = join(d, "outils", OUTIL);
  for (const f of [lanceur, outil]) assert.equal(statSync(f).mode & 0o777, 0o755);
  assert.equal(statSync(join(d, "plugin.json")).mode & 0o777, 0o644);

  // Le même nom, quel que soit le processeur qui fait l'essai.
  const ici = join(travail, "bin");
  mkdirSync(ici);
  writeFileSync(join(ici, "uname"), "#!/bin/sh\necho $PROCESSEUR\n");
  chmodSync(join(ici, "uname"), 0o755);
  const lancer = (env) => spawnSync(lanceur, { encoding: "utf8", env: { PATH: `${ici}:${process.env.PATH}`, ...env } });
  const projet = "/un projet";
  const bon = lancer({ PROCESSEUR: "x86_64", BINOME_PROJET: projet });
  assert.deepEqual(bon.stdout.trim().split("\n"), ["mcp", "--headless", "--automation-read-root", projet, "--automation-write-root", projet]);
  for (const [env, raison] of [
    [{ PROCESSEUR: "aarch64", BINOME_PROJET: projet }, /pour ce processeur \(aarch64\)/],
    [{ PROCESSEUR: "x86_64" }, /où est le projet/],
  ]) {
    const { status, stderr, stdout } = lancer(env);
    assert.ok(status !== 0 && stdout === "" && raison.test(stderr), stderr);
  }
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
  const sansLicences = faireBuild("gridcraft", join(travail, "sans-licences"));
  rmSync(join(sansLicences, "licences/BIBLIOTHEQUES-RUST.txt"));
  const sansOutil = faireBuild("photocraft", join(travail, "sans-outil"));
  rmSync(join(sansOutil, OUTIL));
  for (const [appli, dossier, raison] of [
    ["paint", build("gridcraft"), /Appli inconnue/],
    ["gridcraft", vide, /gridcraft-web\.js/],
    ["photocraft", sansOutil, /photocraft-cli-x86_64/],
    ["gridcraft", sansLicences, /BIBLIOTHEQUES-RUST\.txt/],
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
