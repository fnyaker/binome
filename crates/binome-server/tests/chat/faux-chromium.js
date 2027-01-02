#!/usr/bin/env node
// Un faux Chromium : il parle le protocole de pilotage par ses descripteurs 3
// et 4, et va chercher ses pages, en JSON, par le proxy qu'on lui donne. Il
// note chaque ordre reçu à côté de lui, dans chromium.journal. Dans le faux
// conteneur, le proxy est la socket BINOME_PROXY_SOCKET.
//
// Une page : { titre, noeuds: [[rôle, nom, id]], charge: [adresses],
//   cadres: { id: noeuds }, muet: vrai si son titre n'est pas annoncé,
//   renvoi: adresse, console: texte, lente: ms, clic: { va | ouvre | demande } }
const fs = require("fs");
const http = require("http");

const journal = process.argv[1] + ".journal";
const proxy = process.argv.find((a) => a.startsWith("--proxy-server=")).split("http://")[1];
const noter = (v) => fs.appendFileSync(journal, JSON.stringify(v) + "\n");
noter({ demarre: process.pid, proxy, options: process.argv.slice(2) });
const prise = process.env.BINOME_PROXY_SOCKET;

const dire = (v) => fs.writeSync(4, JSON.stringify(v) + "\0");
const onglets = new Map();
let compte = 0;

/** La page à cette adresse, ou rien si le proxy refuse. */
function chercher(adresse) {
  const u = new URL(adresse);
  const [host, port] = proxy.split(":");
  return new Promise((fin) => {
    const tls = u.protocol === "https:";
    const q = http.request({
      ...(prise ? { socketPath: prise } : { host, port }), agent: false, method: tls ? "CONNECT" : "GET",
      path: tls ? `${u.hostname}:${u.port || 443}` : adresse, headers: { host: u.host },
    });
    q.on("connect", (r, s) => { s.destroy(); fin(null); });
    q.on("error", () => fin(null));
    q.on("response", (r) => {
      let t = "";
      r.on("data", (d) => (t += d));
      r.on("end", () => {
        if (r.statusCode >= 400) return fin(null);
        try { fin(JSON.parse(t)); } catch { fin({ titre: t }); }
      });
    });
    q.end();
  });
}

function nouveau(adresse) {
  const id = `cible${++compte}`;
  const o = { id, session: `session${compte}`, page: {}, histoire: [], index: -1, dit: null };
  onglets.set(o.session, o);
  dire({ method: "Target.attachedToTarget", params: {
    sessionId: o.session, waitingForDebugger: true,
    targetInfo: { targetId: id, type: "page", title: "", url: "" } } });
  if (adresse) charger(o, adresse);
  return o;
}

async function charger(o, adresse, neuve = true) {
  const evenement = (method, params) => dire({ method, params, sessionId: o.session });
  evenement("Page.frameStartedLoading", { frameId: o.id });
  const demander = (url, type) => {
    evenement("Network.requestWillBeSent", { frameId: o.id, type, request: { url } });
    return chercher(url);
  };
  // Chromium parle aussi pour lui-même : la page n'y est pour rien.
  await chercher("http://fond.invalid/");
  let page = await demander(adresse, "Document");
  if (page?.renvoi) {
    adresse = page.renvoi;
    page = await demander(adresse, "Document");
  }
  if (page?.lente) await new Promise((f) => setTimeout(f, page.lente));
  o.page = page ?? {};
  o.adresse = adresse;
  if (neuve) {
    o.histoire = [...o.histoire.slice(0, o.index + 1), adresse];
    o.index = o.histoire.length - 1;
  }
  const frame = page
    ? { id: o.id, url: adresse }
    : { id: o.id, url: "chrome-error://chromewebdata/", unreachableUrl: adresse };
  evenement("Page.frameNavigated", { frame });
  if (!o.page.muet) titrer(o, o.page.titre ?? "");
  if (o.page.console) {
    evenement("Runtime.consoleAPICalled", { type: "error", args: [{ value: o.page.console }] });
  }
  for (const a of o.page.charge ?? []) await demander(a, "Image");
  evenement("Page.frameStoppedLoading", { frameId: o.id });
  return page ? {} : { errorText: "net::ERR_TUNNEL_CONNECTION_FAILED" };
}

const titrer = (o, title) => {
  o.page.titre = title;
  dire({ method: "Target.targetInfoChanged", params: {
    targetInfo: { targetId: o.id, title, url: o.adresse } } });
};

async function repondre({ method, params, sessionId }) {
  const o = onglets.get(sessionId);
  switch (method) {
    case "Target.setAutoAttach":
      nouveau();
      return {};
    case "Target.closeTarget": {
      const f = [...onglets.values()].find((x) => x.id === params.targetId);
      onglets.delete(f.session);
      // Fermé tout de suite, dit plus tard : un vrai Chromium occupé fait pareil.
      setTimeout(() => dire({ method: "Target.detachedFromTarget", params: { sessionId: f.session } }), 400);
      return {};
    }
    case "Page.navigate":
      return charger(o, params.url);
    case "Page.reload":
      charger(o, o.adresse, false);
      return {};
    case "Page.getNavigationHistory":
      return { currentIndex: o.index, entries: o.histoire.map((url, id) => ({ id, url })) };
    case "Page.navigateToHistoryEntry":
      o.index = params.entryId;
      charger(o, o.histoire[o.index], false);
      return {};
    case "Page.getFrameTree":
      return { frameTree: { frame: { id: o.id }, childFrames: Object.keys(o.page.cadres ?? {})
        .map((id) => ({ frame: { id, parentId: o.id } })) } };
    case "Accessibility.getFullAXTree": {
      const noeuds = ((params.frameId === o.id ? o.page.noeuds : o.page.cadres[params.frameId]) ?? []).map(([role, nom, id], i) => ({
        nodeId: `n${i}`, role: { value: role }, name: { value: nom }, backendDOMNodeId: id }));
      const racine = { nodeId: "r", role: { value: "RootWebArea" }, childIds: noeuds.map((n) => n.nodeId) };
      return { nodes: [racine, ...noeuds] };
    }
    case "DOM.getContentQuads":
      return { quads: [[10, 20, 30, 20, 30, 40, 10, 40]] };
    case "DOM.resolveNode":
      return { object: { objectId: `o${params.backendNodeId}` } };
    case "Runtime.callFunctionOn": {
      const v = params.arguments[0].value;
      const value = v === "refusé" ? "non:option:a, b" : v === "liste" ? "fait" : "taper";
      return { result: { value } };
    }
    case "Runtime.evaluate":
      return { result: { value: o.page.titre ?? "" } };
    case "Page.captureScreenshot":
      return { data: Buffer.from("png").toString("base64") };
    case "Page.startScreencast":
      dire({ method: "Page.screencastFrame", sessionId, params: {
        sessionId: 1, data: Buffer.from(`image ${o.page.titre ?? ""}`).toString("base64") } });
      return {};
    case "Page.handleJavaScriptDialog":
      titrer(o, params.accept ? "accepté" : "refusé");
      o.dit?.();
      return {};
    case "Input.dispatchMouseEvent": {
      const clic = o.page.clic;
      if (params.type !== "mousePressed" || !clic) return {};
      if (clic.va) charger(o, clic.va);
      if (clic.ouvre) nouveau(clic.ouvre);
      if (clic.demande) {
        const dit = new Promise((f) => (o.dit = f));
        dire({ method: "Page.javascriptDialogOpening", sessionId,
          params: { type: "confirm", message: clic.demande } });
        await dit;
      }
      return {};
    }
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
    const ordre = JSON.parse(m);
    noter({ m: ordre.method, p: ordre.params });
    repondre(ordre).then(
      (result) => dire({ id: ordre.id, result, sessionId: ordre.sessionId }),
      (e) => dire({ id: ordre.id, error: { message: String(e) }, sessionId: ordre.sessionId }),
    );
  }
});
lecture.on("end", () => process.exit(0));
