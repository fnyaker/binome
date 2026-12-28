// Faux serveur de modèles du test navigateur : sert les fichiers d'un dossier,
// sur 127.0.0.1 seulement ; et un faux registre npm (/npm) et un faux GitHub
// (/github) pour les mises à jour (docs/entretien.md § 2) ; et l'API de GitHub
// (/github-api, faux-github.mjs). Usage : node faux-modeles.mjs <port> <dossier> <dépôts>.
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { basename, join } from "node:path";

import { fauxGithub } from "./faux-github.mjs";

const [port, dossier, depots] = process.argv.slice(2);
const github = fauxGithub(depots);
createServer((req, res) => {
  if (req.url === "/sante") return res.end("ok");
  if (req.url?.startsWith("/github-api/")) {
    const reste = req.url.slice("/github-api".length);
    return void github(req, res, reste).catch((e) => ((res.statusCode = 500), res.end(JSON.stringify({ message: String(e) }))));
  }
  const adresse = decodeURI((req.url ?? "").split("?")[0]);
  if (adresse.startsWith("/npm/")) return res.end(JSON.stringify({ version: "99.1.0" }));
  if (adresse.endsWith("/commits"))
    return res.end(JSON.stringify([{ sha: "f".repeat(64), commit: { committer: { date: "2099-01-01T00:00:00Z" } } }]));
  const chemin = join(dossier, basename(req.url ?? ""));
  if (!existsSync(chemin)) {
    res.statusCode = 404;
    return res.end();
  }
  res.setHeader("content-length", statSync(chemin).size);
  createReadStream(chemin).pipe(res);
}).listen(Number(port), "127.0.0.1");
