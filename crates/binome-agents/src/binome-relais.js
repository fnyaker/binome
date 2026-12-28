#!/usr/bin/env node
// Relais du réseau filtré de Binome, dans un conteneur lancé avec
// `--network none` (voir docs/conteneurs.md). Sans dépendance : il tourne avec
// le Node de l'image.
//
//   binome-relais <programme> <arguments…>
//
// La variable BINOME_RELAIS donne la table `port=socket,port=socket…` : pour
// chaque entrée, le relais écoute 127.0.0.1:<port> dans le conteneur et passe
// chaque connexion, octet pour octet, à la socket Unix du moteur Binome (montée
// sur /run/binome). Le proxy filtrant, le moteur (pont MCP) et les modèles
// locaux restent ainsi joignables à leurs adresses habituelles, et rien
// d'autre. BINOME_ENTREES, au même format, fait l'inverse : le moteur joint par
// la socket une application qui écoute ce port dans le conteneur (l'aperçu,
// docs/apercu.md) ; avec `hôte:port=socket`, l'application est un autre
// conteneur du même réseau (les services d'un projet). Une fois tous les ports ouverts, il lance le programme du harness
// (entrée, sortie et erreurs partagées) et s'arrête avec lui.
"use strict";

const net = require("node:net");
const { spawn } = require("node:child_process");

function table(text) {
  return (text || "")
    .split(",")
    .filter((entry) => entry.includes("="))
    .map((entry) => {
      const at = entry.indexOf("=");
      const [port, host = "localhost"] = entry.slice(0, at).split(":").reverse();
      return { port: Number(port), host, socket: entry.slice(at + 1) };
    });
}

function relay(client, target) {
  const upstream = net.connect(target);
  client.pipe(upstream);
  upstream.pipe(client);
  client.on("error", () => upstream.destroy());
  upstream.on("error", () => client.destroy());
}

function launch(argv) {
  if (argv.length === 0) {
    process.stderr.write("binome-relais : aucun programme à lancer\n");
    process.exit(64);
  }
  const child = spawn(argv[0], argv.slice(1), { stdio: "inherit" });
  for (const signal of ["SIGTERM", "SIGINT", "SIGHUP"]) process.on(signal, () => child.kill(signal));
  child.on("error", (e) => {
    process.stderr.write(`binome-relais : ${argv[0]} : ${e.message}\n`);
    process.exit(127);
  });
  child.on("exit", (code, signal) => process.exit(code ?? (signal ? 128 : 1)));
}

const servers = [
  ...table(process.env.BINOME_RELAIS).map(({ port, socket }) => ({
    name: `port ${port}`,
    target: socket,
    listen: (server, ready) => server.listen(port, "127.0.0.1", ready),
  })),
  // « localhost » : une application peut n'écouter qu'en IPv4 ou qu'en IPv6.
  ...table(process.env.BINOME_ENTREES).map(({ port, host, socket }) => ({
    name: socket,
    target: { host, port },
    // Le moteur n'est pas root : il doit pouvoir écrire dans la socket. Son
    // dossier, lui, n'est lisible que par l'humain.
    listen: (server, ready) => server.listen({ path: socket, writableAll: true, readableAll: true }, ready),
  })),
];
let waiting = servers.length;
if (waiting === 0) launch(process.argv.slice(2));
for (const { name, target, listen } of servers) {
  const server = net.createServer((client) => relay(client, target));
  server.on("error", (e) => {
    process.stderr.write(`binome-relais : ${name} : ${e.message}\n`);
    process.exit(70);
  });
  listen(server, () => {
    waiting -= 1;
    if (waiting === 0) launch(process.argv.slice(2));
  });
}
