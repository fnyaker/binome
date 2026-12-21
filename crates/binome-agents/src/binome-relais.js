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
// d'autre. Une fois tous les ports ouverts, il lance le programme du harness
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
      return { port: Number(entry.slice(0, at)), socket: entry.slice(at + 1) };
    });
}

function relay(client, socket) {
  const upstream = net.connect(socket);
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

const entries = table(process.env.BINOME_RELAIS);
let waiting = entries.length;
if (waiting === 0) launch(process.argv.slice(2));
for (const { port, socket } of entries) {
  const server = net.createServer((client) => relay(client, socket));
  server.on("error", (e) => {
    process.stderr.write(`binome-relais : port ${port} : ${e.message}\n`);
    process.exit(70);
  });
  server.listen(port, "127.0.0.1", () => {
    waiting -= 1;
    if (waiting === 0) launch(process.argv.slice(2));
  });
}
