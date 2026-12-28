#!/usr/bin/env node
// Un moteur qui sait ouvrir des conteneurs de projet, devant le faux moteur
// (`moteur-seul`, dans le même dossier). Un sous-conteneur part du faux moteur,
// ses chemins remis à ceux de l'ordinateur ; un chemin que le conteneur de projet
// n'a pas reçu est refusé, comme pour de vrai.
import { spawn } from "node:child_process";
import { appendFileSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const d = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const lire = (f) => (existsSync(join(d, f)) ? readFileSync(join(d, f), "utf8") : "");
const finir = (code, dit = "") => {
  if (dit) process.stderr.write(`${dit}\n`);
  process.exit(code);
};
const lancer = (suite) => {
  const p = spawn(join(d, "moteur-seul"), suite, { stdio: "inherit" });
  for (const s of ["SIGTERM", "SIGINT"]) process.on(s, () => p.kill(s));
  p.on("exit", (code) => process.exit(code ?? 1));
};
const maitre = args.find((a) => a.startsWith("binome-maitre-"));

appendFileSync(join(d, "maitre.log"), `${args.join(" ")}\n`);
if (args[0] === "info") {
  const plage = [{ size: 1 }, { size: 65536 }];
  const host = {
    cgroupVersion: "v2",
    // Sans session systemd, Podman ne sait pas limiter un sous-conteneur.
    cgroupManager: existsSync(join(d, "sans-session")) ? "cgroupfs" : "systemd",
    cgroupControllers: ["cpu", "memory"],
    security: { rootless: true },
    idMappings: { uidmap: plage, gidmap: plage },
  };
  console.log(JSON.stringify({ version: { Version: "5.4.2" }, host }));
} else if (args[0] === "image" && args[2].startsWith("binome-maitre:")) {
  finir(existsSync(join(d, "image-maitre")) ? 0 : 1);
} else if (args[0] === "build" && args[2].startsWith("binome-maitre:")) {
  writeFileSync(join(d, "image-maitre"), "");
} else if (args[0] === "save") {
  console.log(args[1]);
} else if (args[0] === "exec" && maitre) {
  dedans(args.slice(args.indexOf("dedans") + 1));
} else if (args[0] === "run" && args[1] === "-d") {
  const montages = args.filter((_, i) => args[i - 1] === "-v").map((v) => v.split(":"));
  for (const [hote] of montages) {
    if (hote.startsWith("/") && !existsSync(hote)) finir(125, `statfs ${hote}: no such file or directory`);
  }
  writeFileSync(join(d, `ouvert.${maitre}`), JSON.stringify(montages));
} else if (maitre) {
  rmSync(join(d, `ouvert.${maitre}`), { force: true });
} else {
  lancer(args);
}

function dedans([programme, ...suite]) {
  const ouvert = lire(`ouvert.${maitre}`);
  if (!ouvert) finir(125, `no such container ${maitre}`);
  const montages = JSON.parse(ouvert).sort((a, b) => b[1].length - a[1].length);
  // Le chemin de l'ordinateur derrière un chemin du conteneur de projet.
  const dehors = (chemin) => {
    const m = montages.find(([, la]) => chemin === la || chemin.startsWith(`${la}/`));
    if (!m) finir(125, `statfs ${chemin}: no such file or directory`);
    return m[0] + chemin.slice(m[1].length);
  };
  if (programme === "true" || suite[0] === "volume" && suite[1] === "create") return;
  if (suite[0] === "image") finir(lire("reserve").split("\n").includes(suite[2]) ? 0 : 1);
  if (suite[0] === "load") return void appendFileSync(join(d, "reserve"), readFileSync(0));
  if (programme === "podman-compose") {
    const fichier = suite.indexOf("-f") + 1;
    if (fichier > 0) {
      const ici = dehors(suite[fichier]);
      const c = JSON.parse(readFileSync(ici, "utf8"));
      writeFileSync(join(d, "compose.recu"), JSON.stringify(c));
      for (const s of Object.values(c.services)) {
        for (const v of s.volumes ?? []) if (v.type === "bind") v.source = dehors(v.source);
        if (s.build) s.build.context = dehors(s.build.context);
      }
      suite[fichier] = `${ici}.dehors`;
      writeFileSync(suite[fichier], JSON.stringify(c));
    }
    return lancer(["compose", ...suite]);
  }
  if (suite[0] === "run") {
    const reserve = lire("reserve").split("\n");
    if (!suite.some((a) => a && reserve.includes(a))) finir(125, "image not known");
    for (let i = 1; i < suite.length && suite[i] !== "-w"; i++) {
      if (suite[i - 1] !== "-v") continue;
      const [source, ...reste] = suite[i].split(":");
      suite[i] = [dehors(source), ...reste].join(":");
    }
  }
  lancer(suite);
}
