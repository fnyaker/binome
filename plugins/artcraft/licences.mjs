// Rassemble les licences de ce qu'un build embarque :
//   node licences.mjs <sources de l'appli> <craft-i18n ou -> <sortie> <paquet web> [outil des agents]
// Écrit <sortie>/LICENSE-*, NOTICE, ATTRIBUTION.md (ceux de l'appli),
// BIBLIOTHEQUES-RUST.txt (chaque bibliothèque compilée, avec sa licence) et
// CRAFT-I18N.txt (traductions et données de langue), MUSL.txt avec un outil. Une licence qui n'est pas
// dans PERMISES arrête tout : c'est à un humain de la lire.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const WEB = ["wasm32-unknown-unknown"];
/** L'outil des agents, compilé comme le fait compiler.sh. */
const OUTIL = ["x86_64-unknown-linux-musl", "--no-default-features"];
/** Celles qui laissent redistribuer le logiciel compilé, si leur texte le suit.
 * MPL-2.0 demande en plus de dire où sont les sources : chaque ligne le dit.
 * IJG demande une phrase : voir JPEG. */
const PERMISES = new Set(
  (
    "MIT MIT-0 Apache-2.0 BSD-2-Clause BSD-3-Clause ISC Zlib 0BSD CC0-1.0 Unlicense BSL-1.0 Unicode-3.0 Unicode-DFS-2016 " +
    "OFL-1.1 Ubuntu-font-1.0 LLVM-exception MPL-2.0 IJG CDLA-Permissive-2.0"
  ).split(" "),
);
const JPEG = "This software is based in part on the work of the Independent JPEG Group.\n";

/** Peut-on satisfaire cette expression SPDX avec les licences permises ? */
export function permise(expression) {
  const mots = (expression ?? "").replaceAll("/", " OR ").match(/[()]|[^\s()]+/g) ?? [];
  let i = 0;
  const seule = () => {
    if (mots[i] !== "(") {
      const oui = PERMISES.has(mots[i++]);
      return mots[i] === "WITH" ? (i++, PERMISES.has(mots[i++]) && oui) : oui;
    }
    i++;
    const v = ou();
    return mots[i++] === ")" && v;
  };
  const suite = (operateur, sous, reunir) => () => {
    let v = sous();
    while (mots[i] === operateur) {
      i++;
      const w = sous();
      v = reunir(v, w);
    }
    return v;
  };
  const et = suite("AND", seule, (a, b) => a && b);
  const ou = suite("OR", et, (a, b) => a || b);
  return mots.length > 0 && ou() && i === mots.length;
}

const EST_LICENCE = /^(licen[cs]es?|copying|copyright|notice|unlicense)([-_. ].*)?$/i;

/** Les textes de licence d'un dossier : ses fichiers, et ceux de `licenses/`. */
function textes(dossier) {
  return readdirSync(dossier, { withFileTypes: true })
    .filter((e) => EST_LICENCE.test(e.name) && !/\.(rs|py|js|json|toml|ya?ml)$/i.test(e.name))
    .flatMap((e) => {
      const f = join(dossier, e.name);
      if (e.isFile()) return [f];
      return e.isDirectory() ? readdirSync(f, { recursive: true, withFileTypes: true }).filter((x) => x.isFile()).map((x) => join(x.parentPath, x.name)) : [];
    })
    .sort();
}

/** `[{ nom, version, licence, auteurs, source, dossier, racine }]` → un seul texte.
 * `source` : l'adresse de ses sources, à cette version, non modifiées.
 * `racine` : le haut du dépôt d'une bibliothèque prise dans Git. */
export function rassembler(bibliotheques) {
  const refus = bibliotheques.filter((b) => !permise(b.licence)).map((b) => `${b.nom} ${b.version} : « ${b.licence ?? "aucune"} »`);
  if (refus.length > 0) throw new Error(`Licences à lire avant de publier :\n${refus.join("\n")}`);
  const parTexte = new Map();
  const lignes = [];
  for (const b of bibliotheques.toSorted((x, y) => (`${x.nom} ${x.version}` < `${y.nom} ${y.version}` ? -1 : 1))) {
    const siens = new Set([...textes(b.dossier), ...(b.racine ? textes(b.racine) : [])]);
    const quoi = `${b.nom} ${b.version}`;
    lignes.push(`- ${quoi} : ${b.licence}${b.source ? ` (${b.source})` : ""}${siens.size > 0 ? "" : ` ; pas de texte joint par ses auteurs${b.auteurs?.length ? ` : ${b.auteurs.join(", ")}` : ""}`}`);
    for (const f of siens) {
      const texte = readFileSync(f, "utf8").replaceAll("\r\n", "\n").trim();
      if (!parTexte.has(texte)) parTexte.set(texte, []);
      if (!parTexte.get(texte).includes(quoi)) parTexte.get(texte).push(quoi);
    }
  }
  const trait = "=".repeat(78);
  return [
    "Bibliothèques Rust compilées dans ce logiciel, leur licence, et où prendre leurs\nsources, employées sans les modifier. Les textes suivent, chacun une seule fois, avec les bibliothèques qui le portent.\n",
    `${lignes.join("\n")}\n`,
    ...(bibliotheques.some((b) => /\bIJG\b/.test(b.licence)) ? [JPEG] : []),
    ...[...parTexte].map(([texte, noms]) => `${trait}\n${noms.join(", ")}\n${trait}\n\n${texte}\n`),
  ].join("\n");
}

/** Traductions et données de langue : qui les a faites, et sous quelle licence. */
export function donneesDeLangue(depot) {
  const morceaux = [readFileSync(join(depot, "ATTRIBUTION.md"), "utf8")];
  const donnees = join(depot, "language-data");
  const vus = new Set();
  const tous = existsSync(donnees) ? readdirSync(donnees, { recursive: true, withFileTypes: true }) : [];
  for (const e of tous.filter((e) => e.isFile()).toSorted((a, b) => (join(a.parentPath, a.name) < join(b.parentPath, b.name) ? -1 : 1))) {
    const f = join(e.parentPath, e.name);
    // Les textes types de `licences/` servent aussi à des données pas embarquées.
    if (relative(donnees, f).startsWith("licences/")) continue;
    let texte = "";
    if (EST_LICENCE.test(e.name)) texte = readFileSync(f, "utf8");
    // Les motifs de césure portent leur mention en tête, en commentaire.
    else if (e.name.endsWith(".pat")) texte = /^(?:[ \t]*%.*\n|[ \t]*\n)*/.exec(readFileSync(f, "utf8"))[0];
    if (!texte.trim() || vus.has(texte)) continue;
    vus.add(texte);
    morceaux.push(`${"=".repeat(78)}\n${relative(depot, f)}\n${"=".repeat(78)}\n\n${texte.trim()}\n`);
  }
  return morceaux.join("\n");
}

/** Le haut du dépôt Git où se trouve ce dossier. */
function haut(dossier) {
  for (let d = dossier; d !== dirname(d); d = dirname(d)) if (existsSync(join(d, ".git"))) return d;
  return null;
}

/** Où prendre les sources exactes d'une bibliothèque, d'après Cargo. */
export function origine({ name, version, source }) {
  const git = /^git\+([^?#]+)[^#]*#([0-9a-f]+)$/.exec(source ?? "");
  if (git) return `${git[1].replace(/\.git$/, "")}/tree/${git[2]}`;
  return source?.startsWith("registry+") ? `https://crates.io/crates/${name}/${version}` : null;
}

/** Ce qui est vraiment compilé dans ce paquet : ni outils de build, ni macros. */
function compilees(sources, paquet, [cible, ...options]) {
  const cargo = (...a) => execFileSync("cargo", a, { cwd: sources, encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] });
  const arbre = cargo("tree", "--locked", "-p", paquet, "--target", cible, ...options, "-e", "normal,no-proc-macro", "--prefix", "none", "-f", "{p}");
  // « nom vX.Y.Z », puis entre parenthèses d'où il vient.
  const dedans = new Set(arbre.split("\n").filter(Boolean).map((l) => l.split(" ").slice(0, 2).join(" ")));
  const { packages, workspace_members: siens } = JSON.parse(cargo("metadata", "--locked", "--format-version", "1", "--filter-platform", cible));
  const lues = packages.filter((p) => !siens.includes(p.id) && dedans.has(`${p.name} v${p.version}`));
  return lues.map((p) => {
    const dossier = dirname(p.manifest_path);
    return { nom: p.name, version: p.version, licence: p.license, auteurs: p.authors.map((a) => a.replace(/\s*<.*>$/, "")), source: origine(p), dossier, racine: p.source?.startsWith("git+") ? haut(dossier) : null };
  });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [, , sources, i18n, sortie, web, outil] = process.argv;
  mkdirSync(sortie, { recursive: true });
  for (const f of ["LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"]) copyFileSync(join(sources, f), join(sortie, f));
  const toutes = [...compilees(sources, web, WEB), ...(outil ? compilees(sources, outil, OUTIL) : [])];
  const bibliotheques = [...new Map(toutes.map((b) => [`${b.nom} ${b.version} ${b.source}`, b])).values()];
  writeFileSync(join(sortie, "BIBLIOTHEQUES-RUST.txt"), rassembler(bibliotheques));
  // La bibliothèque C que l'outil emporte.
  if (outil) copyFileSync(new URL("commun/MUSL.txt", import.meta.url), join(sortie, "MUSL.txt"));
  if (i18n !== "-") writeFileSync(join(sortie, "CRAFT-I18N.txt"), donneesDeLangue(i18n));
  console.log(`Licences de ${bibliotheques.length} bibliothèques Rust jointes.`);
}
