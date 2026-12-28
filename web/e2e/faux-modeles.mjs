// Faux serveur de modèles du test navigateur : sert les fichiers d'un dossier,
// sur 127.0.0.1 seulement ; et un faux registre npm (/npm) et un faux GitHub
// (/github) pour les mises à jour (docs/entretien.md § 2) ; l'API de GitHub
// (/github-api, faux-github.mjs) ; et un faux service de notifications (/sonner/,
// docs/sonner.md), qui dit ce qu'il a reçu. Usage : node faux-modeles.mjs <port> <dossier> <dépôts>.
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { basename, join } from "node:path";

import { fauxGithub } from "./faux-github.mjs";

const [port, dossier, depots] = process.argv.slice(2);
const github = fauxGithub(depots);
const sonneries = [];
createServer((req, res) => {
  if (req.url?.startsWith("/sonner/")) {
    if (req.method === "GET") return res.end(JSON.stringify(sonneries.filter((s) => s.adresse === req.url)));
    const morceaux = [];
    req.on("data", (m) => morceaux.push(m));
    return req.on("end", () => {
      sonneries.push({ adresse: req.url, urgence: req.headers.urgency, octets: Buffer.concat(morceaux).length });
      res.writeHead(201).end();
    });
  }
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
