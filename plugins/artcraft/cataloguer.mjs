// Écrit le catalogue des plugins proposés (docs/plugins.md § 7) :
//   node cataloguer.mjs <adresse du dossier> <paquet>... >../catalogue.json
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, relative } from "node:path";

const PART = "io.github.fnyaker.binome";
const sha = () => createHash("sha256");

/** La même que celle du moteur (crates/binome-server/src/plugins/paquet.rs). */
function empreinte(dossier) {
  const h = sha();
  const chemins = readdirSync(dossier, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => Buffer.from(relative(dossier, join(e.parentPath, e.name))))
    .sort(Buffer.compare);
  for (const c of chemins) {
    const f = join(dossier, c.toString());
    const longueur = Buffer.alloc(8);
    longueur.writeBigUInt64LE(BigInt(c.length));
    h.update(longueur).update(c);
    h.update(Buffer.of(statSync(f).mode & 0o100 ? 1 : 0));
    h.update(sha().update(readFileSync(f)).digest());
  }
  return h.digest("hex");
}

const [base, ...paquets] = process.argv.slice(2);
const lignes = paquets.map((paquet) => {
  const d = mkdtempSync(join(tmpdir(), "catalogue-"));
  try {
    execFileSync("unzip", ["-q", paquet, "-d", d]);
    const p = JSON.parse(readFileSync(join(d, "plugin.json"), "utf8"));
    const { nom } = JSON.parse(readFileSync(new URL(`${p.name}/appli.json`, import.meta.url), "utf8"));
    return {
      nom: p.name,
      titre: nom,
      version: p.version,
      empreinte: empreinte(d),
      adresse: `${base.replace(/\/$/, "")}/${basename(paquet)}`,
      description: p.description,
      licence: p.license,
      poids: statSync(paquet).size,
      ouvre: p.extensions[PART].ouvre,
    };
  } finally {
    rmSync(d, { recursive: true });
  }
});
console.log(JSON.stringify(lignes, null, 2));
