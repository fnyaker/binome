// Lance une suite de commandes Git dans le conteneur : un seul démarrage de
// conteneur pour toutes. Entrée : [{ args, entree (base64), facultative }].
// Sortie, par commande : une ligne JSON { code, coupee, sortie, erreur }
// (des longueurs), puis les octets des deux sorties. La suite s'arrête à la
// première commande qui échoue, sauf si elle est facultative.
const { spawnSync } = require("node:child_process");
const [max] = process.argv.slice(1).map(Number);
for (const c of JSON.parse(require("node:fs").readFileSync(0, "utf8"))) {
  const r = spawnSync("git", c.args, { input: Buffer.from(c.entree, "base64"), maxBuffer: max });
  const coupee = r.error?.code === "ENOBUFS";
  const sortie = r.stdout ?? Buffer.alloc(0);
  const erreur = r.error && !coupee ? Buffer.from(String(r.error)) : r.stderr.subarray(0, 65536);
  const code = r.status ?? -1;
  const tete = JSON.stringify({ code, coupee, sortie: sortie.length, erreur: erreur.length });
  for (const b of [Buffer.from(tete + "\n"), sortie, erreur]) process.stdout.write(b);
  if (code !== 0 && !c.facultative) break;
}
