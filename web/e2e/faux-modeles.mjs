// Faux serveur de modèles du test navigateur : sert les fichiers d'un dossier,
// sur 127.0.0.1 seulement. Usage : node faux-modeles.mjs <port> <dossier>.
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { basename, join } from "node:path";

const [port, dossier] = process.argv.slice(2);
createServer((req, res) => {
  if (req.url === "/sante") return res.end("ok");
  const chemin = join(dossier, basename(req.url ?? ""));
  if (!existsSync(chemin)) {
    res.statusCode = 404;
    return res.end();
  }
  res.setHeader("content-length", statSync(chemin).size);
  createReadStream(chemin).pipe(res);
}).listen(Number(port), "127.0.0.1");
