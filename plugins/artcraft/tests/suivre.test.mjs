// Suivre les versions, ne construire que ce qui manque, publier sans rien écraser.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { basename, delimiter, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

import { comparer, derniere, fusionner, nomDuPaquet, planifier, poser, publie, recette } from "../suivre.mjs";
import { faireBuild } from "./faux-build.mjs";

const ICI = fileURLToPath(new URL("..", import.meta.url));
const travail = mkdtempSync(join(tmpdir(), "suivre-"));
after(() => rmSync(travail, { recursive: true }));
const c = (x) => x.repeat(40);
const copie = (nom) => {
  const d = join(travail, nom);
  cpSync(ICI, d, { recursive: true, filter: (f) => basename(f) !== "tests" });
  return d;
};

test("les versions se rangent par nombres", () => {
  const rangees = ["0.9.0", "0.10.0", "0.10.2", "1.0.0"];
  assert.deepEqual([...rangees].reverse().sort(comparer), rangees);
  assert.equal(comparer("1.2.3", "1.2.3"), 0);
});

test("la dernière étiquette stable est prise, au commit qu'elle montre", () => {
  const liste = [
    `${c("1")}\trefs/tags/v0.9.0`,
    `${c("2")}\trefs/tags/v0.21.0-nightly.20261228.52199333586.1.g4a677dae1687`,
    `${c("3")}\trefs/tags/v0.20.1`,
    `${c("4")}\trefs/tags/v0.20.1^{}`,
    `${c("5")}\trefs/tags/v0.20.0`,
    `${c("6")}\trefs/tags/v9`,
    `${c("7")}\trefs/tags/v99.0.0; rm -rf`,
    "pas-un-commit\trefs/tags/v98.0.0",
    `${c("8")}\trefs/heads/v97.0.0`,
    "",
  ].join("\n");
  assert.deepEqual(derniere(liste), { version: "0.20.1", commit: c("4") });
  assert.deepEqual(derniere(liste.split("\n").reverse().join("\n")), { version: "0.20.1", commit: c("4") });
  assert.deepEqual(derniere(liste, "0.9.0"), { version: "0.9.0", commit: c("1") });
  assert.throws(() => derniere(liste, "0.9.1"), /v0\.9\.1 introuvable/);
  assert.throws(() => derniere(""), /Aucune version stable/);
});

test("la recette change avec le paquet, et seulement avec lui", () => {
  const d = copie("recette");
  const de = () => recette("gridcraft", d);
  const depart = de();
  assert.match(depart, /^[0-9a-f]{64}$/);
  assert.equal(depart, recette("gridcraft"), "le dossier n'y compte pas");
  poser("gridcraft", "9.8.7", c("a"), d);
  writeFileSync(join(d, "LISEZ-MOI.md"), "autre");
  writeFileSync(join(d, "publier.sh"), "autre");
  writeFileSync(join(d, "deckcraft/appli.json"), "{}");
  assert.equal(de(), depart);
  const vues = new Set([depart]);
  for (const f of ["commun/carte.js", "emballer.sh", "licences.mjs", "gridcraft/paquet/io.github.fnyaker.binome/modeles/classeur/modele.json"]) {
    writeFileSync(join(d, f), `${readFileSync(join(d, f), "utf8")}\n`);
    vues.add(de());
  }
  const appli = JSON.parse(readFileSync(join(d, "gridcraft/appli.json"), "utf8"));
  writeFileSync(join(d, "gridcraft/appli.json"), JSON.stringify({ ...appli, memoire: 1 }));
  vues.add(de());
  assert.equal(vues.size, 6);
});

test("poser écrit la version et le commit, et rien de douteux", () => {
  const d = copie("poser");
  const lire = (f) => JSON.parse(readFileSync(join(d, f), "utf8"));
  const avant = [lire("deckcraft/appli.json"), lire("deckcraft/paquet/plugin.json")];
  poser("deckcraft", "1.2.3", c("b"), d);
  assert.deepEqual([lire("deckcraft/appli.json"), lire("deckcraft/paquet/plugin.json")], [{ ...avant[0], commit: c("b") }, { ...avant[1], version: "1.2.3" }]);
  for (const faux of [["paint", "1.2.3", c("b")], ["deckcraft", "1.2", c("b")], ["deckcraft", "1.2.3", "HEAD"]]) assert.throws(() => poser(...faux, d), /invalide/);
});

test("seul ce qui n'est pas publié est à construire", () => {
  const dits = [];
  const v = { version: "0.20.0", commit: c("d") };
  const nom = nomDuPaquet("gridcraft", v, recette("gridcraft"));
  assert.match(nom, /^gridcraft-0\.20\.0-d{8}-[0-9a-f]{8}\.binome-plugin$/);
  const plan = (publie, trouvee = v) => planifier({ gridcraft: trouvee }, publie, ICI, (t) => dits.push(t));
  const ligne = (version, paquet) => [{ nom: "gridcraft", version, adresse: `https://a.fr/${paquet}` }];
  const aFaire = [{ appli: "gridcraft", ...v, paquet: nom }];
  assert.deepEqual(plan([]), aFaire);
  assert.deepEqual(plan(ligne("0.20.0", nom)), []);
  assert.deepEqual(plan(ligne("0.20.0", "autre-recette")), aFaire);
  assert.deepEqual(plan(ligne("0.19.0", "x")), aFaire);
  assert.deepEqual(plan(ligne("0.21.0", "x")), [], "pas en arrière");
  assert.equal(plan(ligne("0.21.0", "x"), { ...v, fixe: "0.20.0" }).length, 1, "sauf si on le demande");
  assert.equal(dits.length, 6);
});

test("une appli pas reconstruite garde sa ligne", () => {
  const l = (nom, version) => ({ nom, version });
  assert.deepEqual(fusionner([l("wordcraft", 1), l("deckcraft", 1)], [l("gridcraft", 2), l("deckcraft", 2)]), [l("deckcraft", 2), l("gridcraft", 2), l("wordcraft", 1)]);
});

/** Un faux GitHub : `statut` et le catalogue qu'il montre. */
async function servir(f) {
  const etat = { statut: 200, corps: "[]" };
  const serveur = createServer((_, r) => r.writeHead(etat.statut).end(etat.corps));
  await new Promise((ok) => serveur.listen(0, "127.0.0.1", ok));
  try {
    await f(`http://127.0.0.1:${serveur.address().port}`, etat);
  } finally {
    serveur.close();
  }
}

test("une panne n'est pas un catalogue vide", () =>
  servir(async (base, etat) => {
    etat.corps = '[{"nom":"a"}]';
    assert.deepEqual(await publie(base), [{ nom: "a" }]);
    etat.corps = "{}";
    await assert.rejects(publie(base), /illisible/);
    etat.statut = 500;
    await assert.rejects(publie(base), /répond 500/);
    etat.statut = 404;
    assert.deepEqual(await publie(base), []);
  }));

/** Un faux `gh` : une release est un dossier ; chaque appel est noté. */
const GH = `#!/usr/bin/env bash
set -eu
echo "$*" >>"$JOURNAL"
geste=$2; shift 5
case $geste in
  view) [ -d "$RELEASE" ] || exit 1; [ $# -eq 0 ] || ls "$RELEASE" ;;
  create) mkdir "$RELEASE" ;;
  upload) [ ! -e "$RELEASE/$(basename "$1")" ] || [ "\${2:-}" = --clobber ] || exit 1; cp "$1" "$RELEASE/" ;;
  download) cp "$RELEASE/$2" "$4" ;;
esac
`;

test("publier sort ce qui a réussi, sans toucher à ce qui est publié", () =>
  servir(async (base, etat) => {
    const d = copie("publier");
    const outils = join(travail, "outils");
    mkdirSync(outils);
    writeFileSync(join(outils, "gh"), GH);
    chmodSync(join(outils, "gh"), 0o755);
    const [release, journal, builds, plan] = ["release", "journal", "builds", "plan.json"].map((n) => join(travail, n));
    const env = { ...process.env, PATH: outils + delimiter + process.env.PATH, RELEASE: release, JOURNAL: journal, GITHUB_REPOSITORY: "a/b", GITHUB_SERVER_URL: base };
    const lancer = (f, ...a) => promisify(execFile)(join(d, f), a, { env, cwd: travail });
    // Des chemins relatifs, comme plugins.yml.
    const publier = () => lancer("publier.sh", "plan.json", "builds");

    const v = { version: "3.0.0", commit: c("e") };
    const nom = (appli) => nomDuPaquet(appli, v, recette(appli, d));
    writeFileSync(plan, JSON.stringify(["gridcraft", "deckcraft"].map((appli) => ({ appli, ...v, paquet: nom(appli) }))));
    mkdirSync(builds);
    await assert.rejects(publier(), (e) => /Aucun paquet/.test(e.stderr));
    assert.ok(!existsSync(release));

    // DeckCraft n'a pas de build : GridCraft sort seul, après WordCraft.
    const build = faireBuild("gridcraft", join(builds, "build-gridcraft"));
    writeFileSync(join(build, "essaye.sha256"), `${"0".repeat(64)}  x\n`);
    await assert.rejects(publier(), (e) => /n'est pas celui qui a été essayé/.test(e.stderr));
    assert.ok(!existsSync(release));
    const essaye = join(travail, "essaye.binome-plugin");
    poser("gridcraft", v.version, v.commit, d);
    await lancer("emballer.sh", "gridcraft", build, essaye);
    const { stdout: somme } = await promisify(execFile)("sha256sum", [essaye]);
    writeFileSync(join(build, "essaye.sha256"), somme);
    etat.corps = JSON.stringify([{ nom: "wordcraft", version: "1.0.0" }]);
    await publier();
    assert.deepEqual(readdirSync(release).sort(), ["catalogue.json", nom("gridcraft")]);
    const catalogue = () => JSON.parse(readFileSync(join(release, "catalogue.json"), "utf8"));
    const [grid, word] = catalogue();
    assert.deepEqual([grid.nom, grid.version, word], ["gridcraft", "3.0.0", { nom: "wordcraft", version: "1.0.0" }]);
    assert.equal(grid.adresse, `${base}/a/b/releases/download/plugins/${nom("gridcraft")}`);
    const appels = readFileSync(journal, "utf8");
    assert.match(appels, /release create plugins --repo a\/b --prerelease --latest=false/);
    assert.ok(appels.trimEnd().split("\n").at(-1).endsWith("catalogue.json --clobber"), "le catalogue en dernier");

    // Déjà là, d'un passage coupé : c'est lui qui est annoncé, inchangé.
    const publie = readFileSync(join(release, nom("gridcraft")));
    rmSync(join(release, "catalogue.json"));
    await publier();
    assert.deepEqual(readFileSync(join(release, nom("gridcraft"))), publie);
    assert.equal(catalogue()[0].empreinte, grid.empreinte);
    // Le catalogue publié ne se lit pas : on n'y touche pas.
    etat.statut = 500;
    writeFileSync(join(release, "catalogue.json"), "intact");
    await assert.rejects(publier());
    assert.equal(readFileSync(join(release, "catalogue.json"), "utf8"), "intact");
  }));
