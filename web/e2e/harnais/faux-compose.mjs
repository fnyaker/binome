// Un faux `podman compose` pour les tests : `faux-compose.mjs <état> <arguments…>`.
// `up` lit la composition que Binome a écrite, dit chaque service « running »
// dans <état>/services, retient ses volumes dans <état>/volumes et répond en HTTP
// à la place des ports, par les sockets de la passerelle. Il tourne jusqu'à un
// signal ; `down` efface l'état ; `build` note chaque service fabriqué dans
// <état>/fabriques (l'étape « casse » échoue). Une image « casse » fait échouer `up`, une image
// « finit » s'arrête aussitôt sans erreur, une image « lente » reste « created ».
import { appendFileSync, copyFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";

const [etat, ...args] = process.argv.slice(2);
const fichier = args[args.indexOf("-f") + 1];
const [services, volumes] = [join(etat, "services"), join(etat, "volumes")];
const lignes = (f) => (existsSync(f) ? readFileSync(f, "utf8").split("\n").filter(Boolean) : []);

if (args[0] === "version") process.exit(existsSync(join(etat, "sans-compose")) ? 1 : 0);
const c = JSON.parse(readFileSync(fichier, "utf8"));
const siens = Object.entries(c.services).map(([nom, s]) => [nom, s.container_name, s.image ?? ""]);
const retirer = () => {
  const noms = siens.map(([, n]) => n);
  writeFileSync(services, lignes(services).filter((l) => !noms.includes(l.split("|")[0])).map((l) => `${l}\n`).join(""));
};
if (args.includes("down")) {
  retirer();
  process.exit(0);
}

if (args.includes("build")) {
  for (const [nom, s] of Object.entries(c.services).filter(([, s]) => s.build)) {
    if (s.build.target === "casse") {
      console.error(`${nom} : COPY : introuvable`);
      process.exit(1);
    }
    appendFileSync(join(etat, "fabriques"), `${nom}\n`);
  }
  process.exit(0);
}

copyFileSync(fichier, join(etat, "composition.json"));
retirer();
for (const v of Object.keys(c.volumes)) {
  const nom = `${c.name}_${v}`;
  if (!lignes(volumes).includes(nom)) appendFileSync(volumes, `${nom}\n`);
}
for (const [nom, conteneur, image] of siens) {
  if (image === "casse") {
    console.error(`${nom}  | Error: base introuvable`);
    process.exit(1);
  }
  const dit = image === "finit" ? "exited|Exited (0) 1 second ago" : image === "lente" ? "created|Created" : "running|Up 2 seconds";
  appendFileSync(services, `${conteneur}|${dit}\n`);
  console.log(`${nom}  | prêt avec ${image || "une image d'ici"}`);
}
const { command, environment, volumes: montes } = c.services["binome-passerelle"];
if (command[0] !== "binome-relais") process.exit(65);
for (const entree of environment.BINOME_ENTREES.split(",").filter(Boolean)) {
  const [service, socket] = entree.split("=");
  createServer((q, r) => {
    r.setHeader("content-type", "text/html; charset=utf-8");
    r.end(`<!doctype html><title>Boutique</title><style>body{font:18px system-ui;margin:3rem;color:#1c2230}</style><h1>Boutique d'essai</h1><p>Servie par ${service}, ${q.url}</p>`);
  }).listen(socket.replace(montes[0].target, montes[0].source));
}
for (const signal of ["SIGTERM", "SIGINT"]) {
  process.on(signal, () => {
    retirer();
    process.exit(0);
  });
}
// Sans aucun port, rien d'autre ne le garderait en vie.
setInterval(() => {}, 60_000);
