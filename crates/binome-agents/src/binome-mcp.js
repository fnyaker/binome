#!/usr/bin/env node
// Pont MCP de Binome pour les agents qui tournent dans un conteneur.
//
// Un harness lance ses serveurs MCP comme des programmes qui parlent JSON-RPC
// ligne par ligne sur stdin/stdout. Celui-ci fait la même chose que
// `binome mcp --url … --token …` (crates/binome-server/src/bridge.rs), sans
// dépendance autre que Node : le binaire `binome` du PC ne peut pas être monté
// dans l'image (autre glibc).
//
// Usage : binome-mcp <url> <jeton>
//
// Il envoie chaque ligne reçue au moteur (POST, jeton en en-tête
// `x-binome-token`) et écrit la réponse sur la sortie, une ligne chacune,
// jusqu'à la fin de l'entrée. Une réponse vide (notification) n'écrit rien.
// Si le moteur ne répond pas, une requête reçoit l'erreur JSON-RPC -32603
// « Binome ne répond pas : … » ; une notification qui échoue ne reçoit rien.

"use strict";

const readline = require("node:readline");

const [url, token] = process.argv.slice(2);
if (!url || !token) {
  process.stderr.write("usage : binome-mcp <url> <jeton>\n");
  process.exit(2);
}

// Délai d'une requête au moteur, comme le pont du PC.
const TIMEOUT_MS = 120_000;

/** Envoie une ligne au moteur. Renvoie `null` s'il n'y a pas de réponse. */
async function forward(line) {
  const response = await fetch(url, {
    method: "POST",
    headers: { "x-binome-token": token, "content-type": "application/json" },
    body: line,
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  if (!response.ok) {
    throw new Error(`HTTP ${response.status} ${response.statusText}`.trim());
  }
  const body = await response.text();
  if (body.trim() === "") return null;
  try {
    return JSON.parse(body);
  } catch (e) {
    throw new Error(`réponse illisible (${e.message})`);
  }
}

/** Le `id` de la requête, s'il y en a un (`undefined` pour une notification). */
function idOf(line) {
  try {
    const message = JSON.parse(line);
    if (message !== null && typeof message === "object" && "id" in message) return message.id;
  } catch {
    // Ligne illisible : on la transmet quand même, le moteur répondra -32700.
  }
  return undefined;
}

function reason(error) {
  return error.cause?.message ?? error.message;
}

async function main() {
  const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  for await (const raw of lines) {
    const line = raw.trim();
    if (line === "") continue;
    let answer;
    try {
      answer = await forward(line);
    } catch (error) {
      const id = idOf(line);
      if (id === undefined) continue;
      answer = {
        jsonrpc: "2.0",
        id,
        error: { code: -32603, message: `Binome ne répond pas : ${reason(error)}` },
      };
    }
    if (answer !== null) process.stdout.write(`${JSON.stringify(answer)}\n`);
  }
}

main();
