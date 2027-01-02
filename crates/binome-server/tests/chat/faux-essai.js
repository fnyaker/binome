#!/usr/bin/env node
// Un faux Chromium pour `essayer_carte` : il parle le protocole de pilotage
// par ses descripteurs 3 et 4 et fait comme si la page d'essai montrait ses
// cartes. Il note chaque ordre à côté de lui, dans chromium.journal, et lit ce
// qu'il doit faire de travers dans chromium.scenario :
// { sansPage, refus: errorText, dit: texte, jamais, sansCadre, bavard: lignes }.
const fs = require("fs");
const journal = process.argv[1] + ".journal";
const noter = (v) => fs.appendFileSync(journal, JSON.stringify(v) + "\n");
const scenario = fs.existsSync(process.argv[1] + ".scenario")
  ? JSON.parse(fs.readFileSync(process.argv[1] + ".scenario", "utf8")) : {};
const profil = process.argv.find((a) => a.startsWith("--user-data-dir=")).split("=")[1];
noter({ demarre: process.pid, options: process.argv.slice(2), profil: fs.existsSync(profil) && profil });

const dire = (v) => fs.writeSync(4, JSON.stringify(v) + "\0");
const attacher = (session, type) =>
  dire({ method: "Target.attachedToTarget", sessionId: "page", params: { sessionId: session, targetInfo: { type, url: "" } } });
const console_ = (sessionId, type, args) =>
  dire({ method: "Runtime.consoleAPICalled", sessionId, params: { type, args } });
let cartes = [];
let lectures = 0;

/** Ce que la page d'essai montre : vide, puis en chargement, puis prête. */
function etat() {
  lectures += 1;
  if (lectures === 1) return null;
  if (lectures === 2) {
    // Un cadre d'avant, parti ; un autre qui n'est pas celui d'une carte.
    attacher("vieux", "iframe");
    dire({ method: "Target.detachedFromTarget", sessionId: "page", params: { sessionId: "vieux" } });
    attacher("ouvrier", "worker");
    for (const c of cartes) attacher(`cadre-${c}`, "iframe");
  }
  return { pret: lectures > 2 && !scenario.jamais, cartes: cartes.map((id, i) => ({
    id, cadre: scenario.sansCadre ? null : [16, 60 + 300 * i, 300, 200], adresse: `http://cadre/${id}`,
    dit: lectures > 2 ? (scenario.dit ?? null) : null })) };
}

function repondre({ method, params: p, sessionId }) {
  switch (method) {
    case "Target.getTargets":
      return { targetInfos: [{ type: "browser", targetId: "b" }, ...(scenario.sansPage ? [] : [{ type: "page", targetId: "p" }])] };
    case "Target.attachToTarget":
      return { sessionId: "page" };
    case "Page.navigate":
      cartes = new URL(p.url).searchParams.get("cartes").split(",");
      return scenario.refus ? { errorText: scenario.refus } : {};
    case "Runtime.enable":
      // Il parle encore après son départ : on ne l'écoute plus.
      if (sessionId === "vieux") return console_("vieux", "log", [{ value: "un cadre parti" }]) ?? {};
      console_(sessionId, "log", [{ value: `bonjour de ${sessionId}` }, { value: 3 }, { description: "Array(2)" }, {}]);
      for (let i = 1; i <= (scenario.bavard ?? 0); i++) console_(sessionId, "log", [{ value: `ligne ${i}.` }]);
      console_(sessionId, "error", [{ value: "déjà dans les erreurs" }]);
      console_("ouvrier", "log", [{ value: "pas une carte" }]);
      return {};
    case "Runtime.evaluate": {
      if (sessionId === "page") return { result: { value: etat() } };
      if (sessionId === "vieux") throw new Error("cadre parti");
      if (p.expression === "location.href") return { result: { value: `http://cadre/${sessionId.slice(6)}` } };
      if (p.expression === "document.body.innerText") return { result: { value: `  Texte de ${sessionId}  \n\n  fin ` } };
      const cible = JSON.parse(p.expression.slice(p.expression.lastIndexOf(")(") + 2, -1));
      if (cible === "absent") return { result: { type: "string", value: "button « Ajouter »" } };
      if (cible === "vide") return { result: { type: "string", value: "" } };
      return { result: { type: "object", objectId: `${sessionId}:${cible}` } };
    }
    case "Runtime.callFunctionOn": {
      const v = p.arguments[0]?.value;
      if (v === undefined) return { result: { value: [10, 20] } };
      return { result: { value: v === "refusé" ? "non:option:a, b" : v === "liste" ? "fait" : v === "bizarre" ? "?" : "taper" } };
    }
    case "Page.captureScreenshot":
      return { data: Buffer.from("png").toString("base64") };
    default:
      return {};
  }
}

let reste = "";
const lecture = fs.createReadStream(null, { fd: 3 });
lecture.on("data", (d) => {
  const morceaux = (reste + d).split("\0");
  reste = morceaux.pop();
  for (const m of morceaux) {
    const o = JSON.parse(m);
    noter({ m: o.method, s: o.sessionId ?? "", p: o.params });
    let r;
    try { r = { result: repondre(o) }; } catch (e) { r = { error: { message: e.message } }; }
    dire({ id: o.id, sessionId: o.sessionId, ...r });
  }
});
lecture.on("end", () => process.exit(0));
