// Faux serveur de modèles du test navigateur : sert les fichiers d'un dossier,
// sur 127.0.0.1 seulement ; et un faux registre npm (/npm) et un faux GitHub
// (/github) pour les mises à jour (docs/entretien.md § 2) ; et un faux service de
// notifications (/sonner/, docs/sonner.md), qui dit ce qu'il a reçu. Usage : node faux-modeles.mjs <port> <dossier>.
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { basename, join } from "node:path";

const [port, dossier] = process.argv.slice(2);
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
