// Suit les versions des logiciels et ce qui est déjà publié (voir LISEZ-MOI.md) :
//   node suivre.mjs plan <base>                      ce qui reste à construire, en JSON
//   node suivre.mjs poser <appli> <version> <commit>  écrit la version dans ses fichiers
//   node suivre.mjs fusionner <base> <neuf.json>     le catalogue d'après
// <base> : l'adresse où sont publiés catalogue.json et les paquets.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const ICI = fileURLToPath(new URL(".", import.meta.url));
export const APPLIS = ["deckcraft", "gridcraft", "photocraft", "wordcraft"];

const lire = (f) => JSON.parse(readFileSync(f, "utf8"));
const ecrire = (f, v) => writeFileSync(f, `${JSON.stringify(v, null, 2)}\n`);

const VERSION = /^(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})$/;
const COMMIT = /^([0-9a-f]{40}|[0-9a-f]{64})$/;

/** Négatif : `a` est plus ancienne que `b`. */
export function comparer(a, b) {
  const [x, y] = [a, b].map((v) => VERSION.exec(v).slice(1).map(Number));
  const i = x.findIndex((n, i) => n !== y[i]);
  return i < 0 ? 0 : x[i] - y[i];
}

/** La plus récente étiquette stable `vX.Y.Z` d'un `git ls-remote --tags`, ou
 * celle que `fixe` impose. */
export function derniere(texte, fixe) {
  const vues = new Map();
  for (const ligne of texte.split("\n")) {
    const [commit, ref = ""] = ligne.split("\t");
    const [, version, pointe] = /^refs\/tags\/v([^^]+)(\^\{\})?$/.exec(ref) ?? [];
    if (!version || !VERSION.test(version) || !COMMIT.test(commit)) continue;
    // Une étiquette annotée a son propre objet ; `^{}` donne le commit.
    if (pointe || !vues.has(version)) vues.set(version, commit);
  }
  const version = fixe ?? [...vues.keys()].sort(comparer).at(-1);
  if (!vues.has(version)) throw new Error(fixe ? `Étiquette v${fixe} introuvable.` : "Aucune version stable.");
  return { version, commit: vues.get(version) };
}

/** L'empreinte de ce qui, ici, change le paquet d'une appli : ni sa version, qui
 * vient de ses auteurs, ni les essais, ni ce qui publie. */
export function recette(appli, racine = ICI) {
  const h = createHash("sha256");
  const fichiers = ["compiler.sh", "emballer.sh", "sections.mjs", "licences.mjs"].map((f) => join(racine, f));
  for (const d of ["commun", appli])
    for (const e of readdirSync(join(racine, d), { recursive: true, withFileTypes: true })) if (e.isFile()) fichiers.push(join(e.parentPath, e.name));
  for (const f of fichiers.sort()) {
    let contenu = readFileSync(f);
    const nom = relative(racine, f);
    if (nom === `${appli}/appli.json`) contenu = JSON.stringify({ ...lire(f), commit: null, fixe: null });
    if (nom === `${appli}/paquet/plugin.json`) contenu = JSON.stringify({ ...lire(f), version: null });
    h.update(`${nom}\0${createHash("sha256").update(contenu).digest("hex")}\n`);
  }
  return h.digest("hex");
}

/** Le nom dit tout ce qui fait le paquet : le même nom, le même contenu. */
export const nomDuPaquet = (appli, { version, commit }, r) => `${appli}-${version}-${commit.slice(0, 8)}-${r.slice(0, 8)}.binome-plugin`;

/** Ce qui n'est pas encore publié. `trouvees` : la dernière version de chaque appli. */
export function planifier(trouvees, publie, racine = ICI, dire = () => {}) {
  const aFaire = [];
  for (const [appli, { version, commit, fixe }] of Object.entries(trouvees)) {
    const paquet = nomDuPaquet(appli, { version, commit }, recette(appli, racine));
    const la = publie.find((l) => l.nom === appli);
    if (la && basename(la.adresse) === paquet) dire(`${appli} ${version} : déjà publié.`);
    // Une étiquette retirée par ses auteurs ne fait pas revenir en arrière.
    else if (la && !fixe && VERSION.test(la.version) && comparer(version, la.version) < 0) dire(`${appli} : ${la.version} est publiée, ${version} est plus ancienne.`);
    else {
      dire(`${appli} ${version} : à construire.`);
      aFaire.push({ appli, version, commit, paquet });
    }
  }
  return aFaire;
}

export function poser(appli, version, commit, racine = ICI) {
  if (!APPLIS.includes(appli) || !VERSION.test(version) || !COMMIT.test(commit)) throw new Error("Appli, version ou commit invalide.");
  const [a, p] = [join(racine, appli, "appli.json"), join(racine, appli, "paquet/plugin.json")];
  ecrire(a, { ...lire(a), commit });
  ecrire(p, { ...lire(p), version });
}

/** Les lignes neuves remplacent celles des mêmes applis ; les autres restent. */
export const fusionner = (ancien, neuf) =>
  [...ancien.filter((l) => !neuf.some((n) => n.nom === l.nom)), ...neuf].sort((a, b) => (a.nom < b.nom ? -1 : 1));

/** Le catalogue publié ; vide s'il n'existe pas encore. Toute autre réponse est
 * une panne : la prendre pour « rien » effacerait les lignes des autres. */
export async function publie(base) {
  const r = await fetch(`${base}/catalogue.json`, { signal: AbortSignal.timeout(60_000) });
  if (r.status === 404) return [];
  if (!r.ok) throw new Error(`Le catalogue publié répond ${r.status}.`);
  const lu = await r.json();
  if (!Array.isArray(lu)) throw new Error("Le catalogue publié est illisible.");
  return lu;
}

function chercher(appli) {
  const { fixe } = lire(join(ICI, appli, "appli.json"));
  const { repository } = lire(join(ICI, appli, "paquet/plugin.json"));
  const texte = execFileSync("git", ["ls-remote", "--tags", repository, "refs/tags/v*"], { encoding: "utf8", timeout: 120_000, maxBuffer: 1 << 26 });
  return { ...derniere(texte, fixe), fixe };
}

const COMMANDES = {
  plan: async (base) => {
    const trouvees = Object.fromEntries(APPLIS.map((a) => [a, chercher(a)]));
    console.log(JSON.stringify(planifier(trouvees, await publie(base), ICI, (t) => console.error(t))));
  },
  poser: (appli, version, commit) => poser(appli, version, commit),
  fusionner: async (base, neuf) => console.log(JSON.stringify(fusionner(await publie(base), lire(neuf)), null, 2)),
};
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [, , commande, ...reste] = process.argv;
  if (!COMMANDES[commande]) throw new Error("usage : suivre.mjs <plan|poser|fusionner> …");
  await COMMANDES[commande](...reste);
}
