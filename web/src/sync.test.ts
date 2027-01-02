import { LoroDoc, LoroMap } from "loro-crdt";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { entetes, setLocalName } from "./api";
import * as S from "./schema";
import { type Ecriture, ProjectSync, frame } from "./sync";
import { emptyChat } from "./chat";

/** WebSocket simulé : on pilote l'ouverture, les messages et la fermeture. */
class FakeSocket {
  static OPEN = 1;
  static all: FakeSocket[] = [];
  readyState = 0;
  binaryType = "blob";
  sent: (string | Uint8Array)[] = [];
  onopen?: () => void;
  onmessage?: (ev: { data: unknown }) => void;
  onclose?: () => void;
  constructor(readonly url: string) {
    FakeSocket.all.push(this);
  }
  send(data: string | Uint8Array) {
    this.sent.push(data);
  }
  close() {
    this.readyState = 3;
    this.onclose?.();
  }
  // --- pilotage par le test ---
  open() {
    this.readyState = FakeSocket.OPEN;
    this.onopen?.();
  }
  receive(data: string | Uint8Array) {
    this.onmessage?.({ data: typeof data === "string" ? data : data.slice().buffer });
  }
  binary() {
    return this.sent.filter((m): m is Uint8Array => typeof m !== "string");
  }
  json() {
    return this.sent.filter((m): m is string => typeof m === "string").map((m) => JSON.parse(m));
  }
}

const actor = { id: "h-1", name: "Maître", kind: "human" as const };
const last = () => FakeSocket.all[FakeSocket.all.length - 1];

/** Un projet côté « serveur », et sa trame d'instantané. */
function server() {
  const doc = new LoroDoc();
  const root = doc.getMap("canvases").setContainer("root", new LoroMap());
  root.set("name", "Canevas principal");
  root.set("parent", null);
  doc.getMap("meta").set("name", "Sujet");
  doc.commit();
  return doc;
}
const snapshot = (doc: LoroDoc) => frame(2, doc.export({ mode: "snapshot" }));

function connected() {
  const remote = server();
  const sync = new ProjectSync("p1", actor);
  const ws = last();
  ws.open();
  ws.receive(snapshot(remote));
  return { sync, ws, remote };
}

beforeEach(() => {
  FakeSocket.all = [];
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("trames", () => {
  it("préfixe la charge par son étiquette", () => {
    expect(Array.from(frame(1, new Uint8Array([7, 8])))).toEqual([1, 7, 8]);
    expect(Array.from(frame(2, new Uint8Array()))).toEqual([2]);
  });
});

describe("connexion", () => {
  it("se présente puis devient prête à la réception de l'instantané", () => {
    const sync = new ProjectSync("p1", actor);
    const ws = last();
    expect(ws.url).toContain("/ws/projects/p1");
    expect(sync.status()).toBe("connecting");
    expect(ws.binaryType).toBe("arraybuffer");
    ws.open();
    expect(ws.json()[0]).toEqual({ type: "hello", actor });
    expect(sync.ready()).toBe(false);
    ws.receive(snapshot(server()));
    expect(sync.ready()).toBe(true);
    expect(sync.status()).toBe("online");
    expect(sync.state.meta.name).toBe("Sujet");
  });

  it("dit au moteur ce que la page a écrit, que ses demandes attendent", () => {
    const { sync, ws } = connected();
    const dit = () => entetes()["x-binome-ecrits"];
    expect(dit()).toBeUndefined();
    sync.edit((d) => d.getMap("meta").set("name", "Autre"));
    const n = sync.doc.oplogVersion().get(sync.doc.peerIdStr)!;
    expect(n).toBeGreaterThan(0);
    expect(dit()).toBe(`p1 ${sync.doc.peerIdStr} ${n}`);
    // Coupée : rien ne partira, rien à attendre.
    ws.readyState = 3;
    expect(dit()).toBeUndefined();
    ws.close();
    expect(dit()).toBeUndefined();
    vi.advanceTimersByTime(500);
    const neuf = last();
    neuf.open();
    expect(dit()).toBe(`p1 ${sync.doc.peerIdStr} ${n}`);
    // Fermé : son projet ne se dit plus, même si la connexion tarde à tomber.
    neuf.onclose = undefined;
    sync.close();
    neuf.readyState = FakeSocket.OPEN;
    expect(dit()).toBeUndefined();
  });

  it("dit un nouveau nom sans se reconnecter, sauf fermée ou à l'essai", () => {
    const { sync, ws } = connected();
    setLocalName("Léa");
    expect(sync.actor).toEqual({ ...actor, name: "Léa" });
    expect(ws.json().at(-1)).toEqual({ type: "hello", actor: { ...actor, name: "Léa" } });
    sync.close();
    const avant = ws.json().length;
    setLocalName("Tom");
    expect(ws.json()).toHaveLength(avant);
    expect(sync.actor.name).toBe("Léa");
    const essai = new ProjectSync("p1", actor, "billet");
    last().open();
    setLocalName("Zoé");
    expect(essai.actor.name).toBe(actor.name);
    expect(last().json()).toHaveLength(1);
    essai.close();
  });

  it("un nom changé avant la connexion, ou pendant une coupure, se dit en se présentant", () => {
    const sync = new ProjectSync("p1", actor);
    const ws = last();
    setLocalName("Léa");
    expect(ws.json()).toEqual([]);
    ws.open();
    expect(ws.json()).toEqual([{ type: "hello", actor: { ...actor, name: "Léa" } }]);
    ws.close();
    setLocalName("Tom");
    expect(sync.actor.name).toBe("Tom");
    vi.advanceTimersByTime(500);
    last().open();
    expect(last().json()).toEqual([{ type: "hello", actor: { ...actor, name: "Tom" } }]);
    sync.close();
  });

  it("envoie chaque modification locale, que l'autre côté peut importer", () => {
    const { sync, ws, remote } = connected();
    let id = "";
    sync.edit((d) => (id = S.createNote(d, "root", 1, 2, "Idée")), "nouvelle note");
    const frames = ws.binary();
    expect(frames).toHaveLength(1);
    expect(frames[0][0]).toBe(1);
    remote.import(frames[0].subarray(1));
    expect((remote.toJSON() as S.ProjectJSON).elements[id].text).toBe("Idée");
    expect(sync.state.elements[id].text).toBe("Idée");
  });

  it("applique les mises à jour reçues", () => {
    const { sync, remote } = connected();
    const ws = last();
    const before = remote.oplogVersion();
    const id = S.createNote(remote, "root", 0, 0, "De l'agent");
    remote.commit();
    ws.receive(frame(1, remote.export({ mode: "update", from: before })));
    expect(sync.state.elements[id].text).toBe("De l'agent");
    expect(ws.binary()).toHaveLength(0); // pas d'écho
  });

  it("ignore une trame d'étiquette inconnue", () => {
    const { sync, ws } = connected();
    ws.receive(new Uint8Array([9, 1, 2]));
    expect(sync.status()).toBe("online");
  });

  it("se reconnecte et renvoie les modifications faites hors ligne", () => {
    const { sync, ws, remote } = connected();
    ws.close();
    expect(sync.status()).toBe("offline");
    let id = "";
    sync.edit((d) => (id = S.createNote(d, "root", 0, 0, "Hors ligne")));
    expect(ws.binary()).toHaveLength(0);

    vi.advanceTimersByTime(500);
    const ws2 = last();
    expect(ws2).not.toBe(ws);
    ws2.open();
    ws2.receive(snapshot(remote));
    const sent = ws2.binary();
    expect(sent).toHaveLength(1);
    remote.import(sent[0].subarray(1));
    expect((remote.toJSON() as S.ProjectJSON).elements[id].text).toBe("Hors ligne");
    expect(sync.status()).toBe("online");
  });

  it("ne renvoie les modifications hors ligne qu'une fois", () => {
    const { sync, ws, remote } = connected();
    ws.close();
    sync.edit((d) => S.createNote(d, "root", 0, 0, "Hors ligne"));
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    expect(last().binary()).toHaveLength(1);
    remote.import(last().binary()[0].subarray(1));
    last().close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    expect(last().binary()).toHaveLength(0);
  });

  it("n'envoie rien de plus à la reconnexion sans modification hors ligne", () => {
    const { ws, remote } = connected();
    ws.close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    expect(last().binary()).toHaveLength(0);
  });

  it("renvoie ce qui était en route quand la liaison s'est coupée", () => {
    const { sync, ws, remote } = connected();
    const noter = (texte: string) => sync.edit((d) => S.createNote(d, "root", 0, 0, texte));
    noter("arrivée");
    noter("perdue");
    // Le moteur a dit avoir reçu la première ; l'autre est partie avec la liaison.
    remote.import(ws.binary()[0].subarray(1));
    ws.receive(JSON.stringify({ type: "recu" }));
    ws.close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    expect(last().binary()).toHaveLength(1);
    remote.import(last().binary()[0].subarray(1));
    const textes = Object.values((remote.toJSON() as S.ProjectJSON).elements).map((e) => e.text);
    expect(textes.sort()).toEqual(["arrivée", "perdue"]);

    // Ce renvoi aussi peut se perdre.
    last().close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(server()));
    expect(last().binary()).toHaveLength(1);

    // Arrivé, il ne part plus.
    last().receive(JSON.stringify({ type: "recu" }));
    last().close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(server()));
    expect(last().binary()).toHaveLength(0);
  });

  it("ne renvoie pas ce que le moteur a reçu, même sans avoir pu le dire", () => {
    const { sync, ws, remote } = connected();
    sync.edit((d) => S.createNote(d, "root", 0, 0, "Arrivée"));
    remote.import(ws.binary()[0].subarray(1));
    ws.close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    expect(last().binary()).toHaveLength(0);
  });

  it("tout reçu, un moteur revenu en arrière n'est pas remis en avant", () => {
    // Un projet restauré pendant que cette page était coupée.
    const { sync, ws } = connected();
    sync.edit((d) => S.createNote(d, "root", 0, 0, "Défaite par la restauration"));
    ws.receive(JSON.stringify({ type: "recu" }));
    ws.close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(server()));
    expect(last().binary()).toHaveLength(0);
  });

  it("espace les tentatives de reconnexion jusqu'à 5 secondes", () => {
    const sync = new ProjectSync("p1", actor);
    const delays: number[] = [];
    for (let i = 0; i < 6; i++) {
      const ws = last();
      ws.close();
      const n = FakeSocket.all.length;
      let waited = 0;
      while (FakeSocket.all.length === n) {
        vi.advanceTimersByTime(100);
        waited += 100;
      }
      delays.push(waited);
    }
    expect(delays).toEqual([500, 1000, 2000, 4000, 5000, 5000]);
    sync.close();
  });

  it("ne se reconnecte plus après close()", () => {
    const { sync } = connected();
    const ws = last();
    const n = FakeSocket.all.length;
    sync.close();
    expect(ws.readyState).toBe(3);
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(10_000);
    expect(FakeSocket.all.length).toBe(n);
  });

  it("ne se reconnecte plus si close() survient pendant l'attente", () => {
    const { sync, ws } = connected();
    ws.close();
    const n = FakeSocket.all.length;
    expect(() => sync.close()).not.toThrow();
    vi.advanceTimersByTime(10_000);
    expect(FakeSocket.all.length).toBe(n);
  });
});

describe("un projet en lecture seule", () => {
  it("ne se modifie pas et n'envoie rien", () => {
    const { sync, ws } = connected();
    expect(sync.readOnly()).toBe(false);
    ws.receive(JSON.stringify({ type: "welcome", peers: [], readOnly: true }));
    expect(sync.readOnly()).toBe(true);
    const avant = ws.sent.length;
    let appele = false;
    sync.edit(() => (appele = true));
    expect(appele).toBe(false);
    expect(sync.say("bonjour", "fil")).toBe(false);
    expect(ws.sent.length).toBe(avant);
    // Le même projet après une mise à jour de Binome.
    ws.receive(JSON.stringify({ type: "welcome", peers: [] }));
    expect(sync.readOnly()).toBe(false);
    expect(sync.say("bonjour", "fil")).toBe(true);
  });
});

describe("présence", () => {
  const peer = (id: string, state: object | null = null) => ({ actor: { id, name: id, kind: "human" }, state });

  it("suit les arrivées, changements et départs des autres", () => {
    const { sync, ws } = connected();
    ws.receive(JSON.stringify({ type: "welcome", peers: [peer("a")] }));
    expect(Object.keys(sync.peers())).toEqual(["a"]);
    ws.receive(JSON.stringify({ type: "presence", peer: peer("b", { canvas: "root" }) }));
    ws.receive(JSON.stringify({ type: "presence", peer: peer("h-1") })); // soi-même : ignoré
    expect(Object.keys(sync.peers()).sort()).toEqual(["a", "b"]);
    expect(sync.peers().b.state).toEqual({ canvas: "root" });
    ws.receive(JSON.stringify({ type: "leave", actorId: "a" }));
    expect(Object.keys(sync.peers())).toEqual(["b"]);
    ws.close();
    expect(sync.peers()).toEqual({});
  });

  it("regroupe les envois de présence", () => {
    const { sync, ws } = connected();
    sync.presence({ canvas: "root" });
    sync.presence({ x: 1, y: 2 });
    sync.presence({ x: 3 });
    expect(ws.json().filter((m) => m.type === "presence")).toHaveLength(0);
    vi.advanceTimersByTime(50);
    const sent = ws.json().filter((m) => m.type === "presence");
    expect(sent).toEqual([{ type: "presence", state: { canvas: "root", x: 3, y: 2 } }]);
  });

  it("n'envoie rien hors ligne et renvoie la présence à la reconnexion", () => {
    const { sync, ws, remote } = connected();
    ws.close();
    sync.presence({ canvas: "c1" });
    expect(() => vi.advanceTimersByTime(50)).not.toThrow();
    expect(ws.json().filter((m) => m.type === "presence")).toHaveLength(0);
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    vi.advanceTimersByTime(50);
    expect(last().json().filter((m) => m.type === "presence")).toEqual([
      { type: "presence", state: { canvas: "c1" } },
    ]);
  });

  it("n'envoie pas de présence vide à la reconnexion", () => {
    const { ws, remote } = connected();
    ws.close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    vi.advanceTimersByTime(50);
    expect(last().json().filter((m) => m.type === "presence")).toHaveLength(0);
  });

  it("s'arrête quand le projet est fermé par le moteur", () => {
    const { sync, ws } = connected();
    const n = FakeSocket.all.length;
    ws.receive(JSON.stringify({ type: "closed", reason: "projet supprimé" }));
    expect(sync.status()).toBe("closed");
    expect(sync.closedReason()).toBe("projet supprimé");
    expect(ws.readyState).toBe(3);
    vi.advanceTimersByTime(10_000);
    expect(FakeSocket.all.length).toBe(n);
    expect(sync.status()).toBe("closed");
  });

  it("remet les événements du bus des cartes à ceux qui écoutent", () => {
    const { sync, ws } = connected();
    const vus: unknown[] = [];
    const fin = sync.surBus((m) => vus.push(m));
    const autre = vi.fn();
    sync.surBus(autre);
    const msg = { type: "bus", evenement: { sujet: "x", horodatage: 1 }, cartes: ["c1"] };
    ws.receive(JSON.stringify(msg));
    expect(vus).toEqual([{ evenement: msg.evenement, cartes: ["c1"] }]);
    expect(autre).toHaveBeenCalledTimes(1);
    fin();
    ws.receive(JSON.stringify(msg));
    expect(vus).toHaveLength(1);
    expect(autre).toHaveBeenCalledTimes(2);
    // Ce n'est pas un message de la conversation.
    expect(sync.chat()).toEqual(emptyChat());
  });

  it("remet les fichiers changés sur le disque à ceux qui écoutent", () => {
    const { sync, ws } = connected();
    const vus: unknown[] = [];
    const fin = sync.surFichiers((m) => vus.push(m));
    const changements = [{ carte: "c1", chemins: [{ chemin: "a.md", existe: true }] }];
    ws.receive(JSON.stringify({ type: "fichiers", changements }));
    expect(vus).toEqual([changements]);
    fin();
    ws.receive(JSON.stringify({ type: "fichiers", changements }));
    expect(vus).toHaveLength(1);
    expect(sync.chat()).toEqual(emptyChat());
  });

  it("suit les modules Rust des cartes, jusqu'au départ", () => {
    const { sync, ws } = connected();
    const vus: unknown[] = [];
    const fin = sync.surRust((carte, etat) => vus.push([carte, etat]));
    const etat = { phase: "echec", erreurs: [{ message: "x", ligne: 2, colonne: 1 }], ancien: true };
    ws.receive(JSON.stringify({ type: "rust", carte: "c1", etat }));
    expect(vus).toEqual([["c1", etat]]);
    fin();
    ws.receive(JSON.stringify({ type: "rust", carte: "c1", etat }));
    expect(vus).toHaveLength(1);
  });

  it("annonce l'état du back-end d'une carte jusqu'au désabonnement", () => {
    const { sync, ws } = connected();
    const vus: unknown[] = [];
    const fin = sync.surBackend((carte, etat) => vus.push([carte, etat]));
    const etat = { phase: "echec", raison: "arrêté" };
    ws.receive(JSON.stringify({ type: "backend", carte: "c1", etat }));
    ws.receive(JSON.stringify({ type: "backend", carte: "c1", etat: null }));
    expect(vus).toEqual([["c1", etat], ["c1", null]]);
    fin();
    ws.receive(JSON.stringify({ type: "backend", carte: "c1", etat }));
    expect(vus).toHaveLength(2);
  });

  it("journalise les erreurs du serveur", () => {
    const { ws } = connected();
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    ws.receive(JSON.stringify({ type: "error", message: "refusé" }));
    expect(spy).toHaveBeenCalledWith("Binome :", "refusé");
  });
});

describe("annuler", () => {
  it("garde le message de la modification", () => {
    const { sync } = connected();
    sync.edit((d) => S.createNote(d, "root", 0, 0, "x"), "nouvelle note");
    const v = sync.doc.frontiers()[0];
    expect(sync.doc.getChangeAt(v).message).toBe("nouvelle note");
  });

  it("regroupe les frappes rapprochées d'un même texte, pas deux gestes distincts", () => {
    const { sync } = connected();
    const notes = () => Object.values(sync.state.elements).map((e) => e.text).sort();
    let id = "";
    sync.edit((d) => (id = S.createNote(d, "root", 0, 0, "a")));
    vi.advanceTimersByTime(100);
    sync.edit((d) => S.createNote(d, "root", 0, 0, "b"));
    for (const texte of ["ab", "abc"])
      sync.edit((d) => S.childText(d, "elements", id, "text").update(texte), undefined, "texte");
    expect(notes()).toEqual(["abc", "b"]);
    sync.undo.undo();
    expect(notes()).toEqual(["a", "b"]);
    sync.undo.undo();
    expect(notes()).toEqual(["a"]);
  });

  it("limite l'historique à 300 étapes", () => {
    const { sync } = connected();
    for (let i = 0; i < 305; i++) {
      sync.edit((d) => S.createNote(d, "root", i, 0, String(i)));
      vi.advanceTimersByTime(1000);
    }
    let steps = 0;
    while (sync.undo.canUndo()) {
      sync.undo.undo();
      steps++;
    }
    expect(steps).toBe(300);
  });

  it("annule ses propres changements, pas ceux reçus", () => {
    const { sync, remote } = connected();
    const ws = last();
    let mine = "";
    sync.edit((d) => (mine = S.createNote(d, "root", 0, 0, "à moi")));
    const before = remote.oplogVersion();
    const theirs = S.createNote(remote, "root", 0, 0, "à l'autre");
    remote.commit();
    ws.receive(frame(1, remote.export({ mode: "update", from: before })));
    vi.advanceTimersByTime(1000);
    sync.undo.undo();
    expect(sync.state.elements[mine]).toBeUndefined();
    expect(sync.state.elements[theirs].text).toBe("à l'autre");
  });
});

describe("ce que le moteur écrit", () => {
  /** Le moteur écrit : la mise à jour arrive, puis ses versions. */
  const recevoir = (remote: LoroDoc, f: () => void) => {
    const avant = remote.frontiers();
    const vv = remote.oplogVersion();
    f();
    remote.commit();
    last().receive(frame(1, remote.export({ mode: "update", from: vv })));
    return { avant, apres: remote.frontiers() };
  };
  const agent = { id: "a1", name: "Assistant", kind: "agent" };

  it("annule d'un geste ce que l'humain a fait poser, qu'il arrive avant ou après la réponse", async () => {
    const { sync, remote } = connected();
    let un = "";
    const deux = "deux";
    recevoir(remote, () => (un = S.createNote(remote, "root", 0, 0, "un")));
    await sync.pose([un]);
    let pose = false;
    const creer = (id: string) =>
      recevoir(remote, () => remote.getMap("elements").setContainer(id, new LoroMap()).set("canvas", "root"));
    const attente = sync.pose(["trois", deux]).then(() => (pose = true));
    creer("trois");
    await Promise.resolve();
    await Promise.resolve();
    expect(pose).toBe(false);
    creer(deux);
    await attente;
    sync.undo.undo();
    expect(sync.state.elements[deux] ?? sync.state.elements.trois).toBeUndefined();
    expect(sync.state.elements[un]).toBeDefined();
    sync.undo.undo();
    expect(sync.state.elements[un]).toBeUndefined();
    sync.undo.redo();
    expect(sync.state.elements[un].text).toBe("un");
    // Déjà supprimé par un autre : rien à retirer, et pas d'erreur.
    recevoir(remote, () => {
      remote.import(sync.doc.export({ mode: "snapshot" }));
      S.deleteElement(remote, un);
    });
    expect(() => sync.undo.undo()).not.toThrow();
  });

  it("défait tout ce qu'un ajout a écrit, entre ses deux versions, et ce qui est ailleurs", async () => {
    const { sync, remote } = connected();
    const marque = remote.getMap("modeleDeProjet");
    recevoir(remote, () => marque.set("options", ["a"]));
    let id = "";
    const ecrire = () => {
      id = S.createNote(remote, "root", 0, 0, "un");
      remote.getMap("flux").set("f", 1);
      marque.set("options", ["a", "b"]);
    };
    const dehors = vi.fn();
    const entre = recevoir(remote, ecrire);
    await sync.pose([id], entre, dehors);
    expect(dehors).not.toHaveBeenCalled();
    const options = () => sync.doc.getMap("modeleDeProjet").get("options");
    sync.undo.undo();
    expect(sync.state).toMatchObject({ elements: {}, flux: {} });
    expect([Object.keys(sync.state.elements), options()]).toEqual([[], ["a"]]);
    sync.undo.redo();
    expect(sync.state).toMatchObject({ elements: { [id]: { text: "un" } }, flux: { f: 1 } });
    expect(options()).toEqual(["a", "b"]);
    sync.undo.undo();
    expect(sync.state.elements).toEqual({});
    expect(dehors.mock.calls).toEqual([[true], [false], [true]]);
  });

  it("attend les versions d'un ajout qui ne pose aucun élément", async () => {
    const { sync, remote } = connected();
    const avant = remote.frontiers();
    const vv = remote.oplogVersion();
    const flux = remote.getMap("flux");
    flux.set("f", 1);
    remote.commit();
    const milieu = remote.oplogVersion();
    flux.set("g", 1);
    remote.commit();
    let pose = false;
    const attente = sync.pose([], { avant, apres: remote.frontiers() }).then(() => (pose = true));
    const arrive = async (from: typeof vv, m?: typeof vv) => {
      const mise = m
        ? remote.export({ mode: "updates-in-range", spans: [{ id: { peer: remote.peerIdStr, counter: 0 }, len: m.get(remote.peerIdStr)! }] })
        : remote.export({ mode: "update", from });
      last().receive(frame(1, mise));
      await Promise.resolve();
      await Promise.resolve();
    };
    await arrive(vv, milieu);
    expect([pose, sync.state.flux]).toEqual([false, { f: 1 }]);
    await arrive(milieu);
    await attente;
    sync.undo.undo();
    expect(sync.state.flux).toEqual({});
  });

  it("annule ce qui reste d'une pose dont un autre a déjà supprimé une partie", async () => {
    const { sync, remote } = connected();
    let ids: string[] = [];
    recevoir(remote, () => (ids = ["a", "b"].map((t) => S.createNote(remote, "root", 0, 0, t))));
    await sync.pose(ids);
    recevoir(remote, () => S.deleteElement(remote, ids[0]));
    sync.undo.undo();
    expect(sync.state.elements).toEqual({});
  });

  it("annule plusieurs écritures d'un agent en remontant le temps, suppression comprise", () => {
    const { sync, remote } = connected();
    let id = "";
    recevoir(remote, () => (id = S.createNote(remote, "root", 5, 0, "à moi")));
    const e = [
      recevoir(remote, () => S.moveElement(remote, id, 50, 0)),
      recevoir(remote, () => S.moveElement(remote, id, 80, 0)),
      recevoir(remote, () => S.deleteElement(remote, id)),
    ] as Ecriture[];
    expect(sync.touches([e[2]])).toEqual([id]);
    expect(sync.touches(e)).toEqual([id]);
    sync.annulerEcritures(e);
    expect(sync.state.elements[id]).toMatchObject({ x: 5, text: "à moi" });
  });

  it("annule des écritures séparées par celles d'un autre, la plus récente d'abord", () => {
    const { sync, remote } = connected();
    let id = "";
    recevoir(remote, () => (id = S.createNote(remote, "root", 5, 0, "à moi")));
    const a = recevoir(remote, () => S.moveElement(remote, id, 50, 0));
    recevoir(remote, () => S.childText(remote, "elements", id, "text").update("changé par un autre"));
    const b = recevoir(remote, () => S.moveElement(remote, id, 80, 0));
    sync.annulerEcritures([a, b] as Ecriture[]);
    expect(sync.state.elements[id]).toMatchObject({ x: 5, text: "changé par un autre" });
  });

  it("transmet l'état des recettes à qui s'y est abonné", () => {
    const { sync } = connected();
    const recues: unknown[] = [];
    const fin = sync.surRecettes((x) => recues.push(x));
    last().receive(JSON.stringify({ type: "recettes", executions: [] }));
    fin();
    last().receive(JSON.stringify({ type: "recettes", executions: [] }));
    expect(recues).toEqual([[]]);
  });

  it("suit les exécutions des flux et prévient de la fin de l'une d'elles", async () => {
    const { sync } = connected();
    const dire = (id: string, etat: string, debut: string, complet = false) =>
      last().receive(JSON.stringify({ type: "flux", executions: [{ id, etat, debut }], complet }));
    expect(sync.flux()).toEqual([]);
    const finies: string[] = [];
    const attendre = (id: string) => sync.finDuFlux(id).then(() => finies.push(id));
    dire("deja", "reussie", "1");
    void attendre("deja");
    await Promise.resolve();
    await Promise.resolve();
    expect(finies).toEqual(["deja"]);
    void attendre("x");
    void attendre("y");
    dire("x", "en-cours", "2");
    dire("y", "attente", "3");
    await Promise.resolve();
    await Promise.resolve();
    expect(finies).toEqual(["deja"]);
    dire("x", "echouee", "2");
    dire("x", "echouee", "2");
    await Promise.resolve();
    await Promise.resolve();
    expect(finies).toEqual(["deja", "x"]);
    expect(sync.flux().map((e) => [e.id, e.etat])).toEqual([["y", "attente"], ["x", "echouee"], ["deja", "reussie"]]);
    dire("z", "reussie", "4", true);
    expect(sync.flux().map((e) => e.id)).toEqual(["z"]);
  });

  it("dit ce qu'un agent a touché, et l'annule ; annuler se rétablit", () => {
    const { sync, remote } = connected();
    const recues: unknown[] = [];
    const fin = sync.surEcritures((e) => recues.push(e.summary));
    const dire = (summary: string, v: object) => {
      const e = { actor: agent, summary, ...v } as Ecriture;
      last().receive(JSON.stringify({ type: "ecriture", ...e }));
      return e;
    };
    let note = "";
    let autre = "";
    const a = dire("note ajoutée", recevoir(remote, () => (note = S.createNote(remote, "root", 5, 6, "avant"))));
    recevoir(remote, () => (autre = S.createNote(remote, "root", 0, 0, "d'un autre")));
    const b = dire(
      "élément modifié",
      recevoir(remote, () => {
        S.moveElement(remote, note, 50, 60);
        S.childText(remote, "elements", autre, "text").update("changé");
        S.renameProject(remote, "Renommé");
      }),
    );
    expect(recues).toEqual(["note ajoutée", "élément modifié"]);
    expect(sync.touches([a])).toEqual([note]);
    expect(sync.touches([a, b]).sort()).toEqual([note, autre].sort());
    sync.annulerEcritures([b]);
    expect(sync.state.elements[note]).toMatchObject({ x: 5, y: 6 });
    expect(sync.state.elements[autre].text).toBe("d'un autre");
    vi.advanceTimersByTime(1000);
    sync.undo.undo();
    expect(sync.state.elements[note]).toMatchObject({ x: 50, y: 60 });
    vi.advanceTimersByTime(1000);
    sync.annulerEcritures([a, b]);
    expect(sync.state.elements[note]).toBeUndefined();
    expect(sync.state.elements[autre].text).toBe("d'un autre");
    expect(sync.doc.getChangeAt(sync.doc.frontiers()[0]).message).toBe("écriture d'un agent annulée");
    fin();
    dire("après", b);
    expect(recues).toHaveLength(2);
  });
});

describe("conversation", () => {
  const message = {
    id: "m1", channel: "fil", authorId: "a1", authorName: "Assistant", authorKind: "agent",
    text: "", thought: "", at: "2026-01-01T10:00:00Z", status: "streaming", activities: [],
  };

  it("part d'une conversation vide", () => {
    const { sync } = connected();
    expect(sync.chat()).toEqual(emptyChat());
  });

  it("applique les messages du moteur au fil", () => {
    const { sync, ws } = connected();
    ws.receive(JSON.stringify({ type: "history", messages: [], agents: [{ agentId: "a1", state: "idle", detail: null }], permissions: [] }));
    ws.receive(JSON.stringify({ type: "message", message }));
    ws.receive(JSON.stringify({ type: "chunk", messageId: "m1", kind: "text", text: "Salut" }));
    ws.receive(JSON.stringify({ type: "activity", messageId: "m1", activity: { kind: "tool", id: "t", title: "Lecture", status: "pending" } }));
    ws.receive(JSON.stringify({ type: "agentState", agentId: "a1", state: "thinking", detail: null }));
    ws.receive(JSON.stringify({ type: "permission", requestId: "r1", agentId: "a1", messageId: "m1", title: "Écrire", options: [] }));
    const c = sync.chat();
    expect(c.messages[0].text).toBe("Salut");
    expect(c.messages[0].activities).toHaveLength(1);
    expect(c.agents.a1.state).toBe("thinking");
    expect(c.permissions.map((p) => p.requestId)).toEqual(["r1"]);
    ws.receive(JSON.stringify({ type: "permissionDone", requestId: "r1" }));
    expect(sync.chat().permissions).toEqual([]);
  });

  it("garde la conversation à la déconnexion, et history la remplace à la reconnexion", () => {
    const { sync, ws, remote } = connected();
    ws.receive(JSON.stringify({ type: "message", message }));
    ws.close();
    expect(sync.chat().messages).toHaveLength(1);
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    last().receive(JSON.stringify({ type: "history", messages: [], agents: [], permissions: [] }));
    expect(sync.chat().messages).toEqual([]);
  });

  it("say envoie le message au fil et renvoie true", () => {
    const { sync, ws } = connected();
    expect(sync.say("Bonjour @Assistant", "fil")).toBe(true);
    expect(ws.json().pop()).toEqual({ type: "say", channel: "fil", text: "Bonjour @Assistant" });
  });

  it("say vise un canal et joint le contexte s'il y en a", () => {
    const { sync, ws } = connected();
    const ctx = [{ id: "n1", kind: "note" as const, title: "T", text: "x" }];
    sync.say("hop", "c1", ctx);
    sync.say("sans", "c1", []);
    const sent = ws.json().slice(-2);
    expect(sent[0]).toEqual({ type: "say", channel: "c1", text: "hop", context: ctx });
    expect("context" in sent[1]).toBe(false);
  });

  it("say cite les images déjà envoyées", () => {
    const { sync, ws } = connected();
    const image = { id: "i1.png", name: "a.png", mime: "image/png", size: 3 };
    sync.say("", "fil", undefined, [image]);
    sync.say("sans", "fil", undefined, []);
    const sent = ws.json().slice(-2);
    expect(sent[0]).toEqual({ type: "say", channel: "fil", text: "", images: [image] });
    expect("images" in sent[1]).toBe(false);
  });

  it("say dit s'il corrige en route ou demande un plan", () => {
    const { sync, ws } = connected();
    sync.say("non", "fil", undefined, undefined, { corriger: true, plan: false });
    sync.say("prépare", "fil", undefined, undefined, { plan: true });
    expect(ws.json().slice(-2)).toEqual([
      { type: "say", channel: "fil", text: "non", now: true },
      { type: "say", channel: "fil", text: "prépare", plan: true },
    ]);
  });

  it("fork repart d'un message", () => {
    const { sync, ws } = connected();
    expect(sync.fork("m1")).toBe(true);
    expect(ws.json().pop()).toEqual({ type: "fork", message: "m1" });
  });

  it("openChannel envoie les membres, avec le nom s'il est donné", () => {
    const { sync, ws } = connected();
    expect(sync.openChannel(["a1", "a2"], "Duo")).toBe(true);
    sync.openChannel(["a1"]);
    sync.openChannel(["a1"], "");
    const sent = ws.json().slice(-3);
    expect(sent[0]).toEqual({ type: "openChannel", members: ["a1", "a2"], name: "Duo" });
    expect(sent[1]).toEqual({ type: "openChannel", members: ["a1"] });
    expect("name" in sent[1]).toBe(false);
    expect("name" in sent[2]).toBe(false);
    expect("settings" in sent[2]).toBe(false);
    sync.openChannel(["a1"], "", { effort: "high", copy: true });
    expect(ws.json().at(-1)).toEqual({ type: "openChannel", members: ["a1"], settings: { effort: "high", copy: true } });
  });

  it("closeChannel range un fil ou le rouvre", () => {
    const { sync, ws } = connected();
    expect(sync.closeChannel("c1", true)).toBe(true);
    sync.closeChannel("c1", false);
    expect(ws.json().slice(-2)).toEqual([
      { type: "closeChannel", channel: "c1", closed: true },
      { type: "closeChannel", channel: "c1", closed: false },
    ]);
  });

  it("un message channel du moteur alimente chat().channels", () => {
    const { sync, ws } = connected();
    ws.receive(JSON.stringify({ type: "channel", channel: { id: "c1", name: "Duo", members: ["a1"], createdBy: "h-1", at: "x" } }));
    expect(sync.chat().channels.map((c) => c.id)).toEqual(["c1"]);
  });

  it("stop vise un agent ou tous", () => {
    const { sync, ws } = connected();
    sync.stop("a1");
    sync.stop();
    const sent = ws.json().slice(-2);
    expect(sent[0]).toEqual({ type: "stop", agentId: "a1" });
    expect(sent[1]).toEqual({ type: "stop" });
    expect("agentId" in sent[1]).toBe(false);
    expect("thread" in sent[1]).toBe(false);
    sync.stop("a1", "c1");
    sync.stop(undefined, "c1");
    expect(ws.json().slice(-2)).toEqual([{ type: "stop", agentId: "a1", thread: "c1" }, { type: "stop", thread: "c1" }]);
  });

  it("annonce ce qui change dans le code, jusqu'à ce qu'on parte", () => {
    const { sync, ws } = connected();
    const recu = vi.fn();
    const partir = sync.surCode(recu);
    const m = { type: "code", fichiers: ["src/a.rs"], versions: true, git: false, propositions: false };
    ws.receive(JSON.stringify(m));
    expect(recu.mock.calls).toEqual([[m]]);
    // Ce n'est pas un message de la conversation.
    expect(sync.chat()).toEqual(emptyChat());
    partir();
    ws.receive(JSON.stringify(m));
    expect(recu).toHaveBeenCalledTimes(1);
  });

  it("annonce le fichier qu'un agent montre, jusqu'à ce qu'on parte", () => {
    const { sync, ws } = connected();
    const recu = vi.fn();
    const partir = sync.surMontrer(recu);
    const m = { type: "montrerFichier", carte: "c1", chemin: "a.pdf", page: 3 };
    ws.receive(JSON.stringify(m));
    expect(recu.mock.calls).toEqual([[m]]);
    expect(sync.chat()).toEqual(emptyChat());
    partir();
    ws.receive(JSON.stringify(m));
    expect(recu).toHaveBeenCalledTimes(1);
  });

  it("annonce où en est l'index des connaissances, jusqu'à ce qu'on parte", () => {
    const { sync, ws } = connected();
    const recu = vi.fn();
    const partir = sync.surConnaissances(recu);
    const m = { type: "connaissances", etat: { actif: true, passages: 3 }, memoire: true };
    ws.receive(JSON.stringify(m));
    expect(recu.mock.calls).toEqual([[m]]);
    expect(sync.chat()).toEqual(emptyChat());
    partir();
    ws.receive(JSON.stringify(m));
    expect(recu).toHaveBeenCalledTimes(1);
  });

  it("annonce que des méthodes ont changé, jusqu'à ce qu'on parte", () => {
    const { sync, ws } = connected();
    const recu = vi.fn();
    const partir = sync.surMethodes(recu);
    ws.receive(JSON.stringify({ type: "methodes" }));
    expect(recu.mock.calls).toEqual([[]]);
    expect(sync.chat()).toEqual(emptyChat());
    partir();
    ws.receive(JSON.stringify({ type: "methodes" }));
    expect(recu).toHaveBeenCalledTimes(1);
  });

  it("annonce les étapes d'un travail d'image, jusqu'à ce qu'on parte", () => {
    const { sync, ws } = connected();
    const recu = vi.fn();
    const partir = sync.surTravail(recu);
    const travail = { id: "t", etat: "encours" };
    ws.receive(JSON.stringify({ type: "imageTravail", travail }));
    expect(recu.mock.calls).toEqual([[travail]]);
    expect(sync.chat()).toEqual(emptyChat());
    partir();
    ws.receive(JSON.stringify({ type: "imageTravail", travail }));
    expect(recu).toHaveBeenCalledTimes(1);
  });

  it("annonce où en est un document de bureau, jusqu'à ce qu'on parte", () => {
    const { sync, ws } = connected();
    const recu = vi.fn();
    const partir = sync.surDocument(recu);
    const m = { type: "document", chemin: "a.docx", etat: "conversion", raison: null };
    ws.receive(JSON.stringify(m));
    expect(recu.mock.calls).toEqual([[m]]);
    partir();
    ws.receive(JSON.stringify(m));
    expect(recu).toHaveBeenCalledTimes(1);
  });

  it("de retour après une coupure, tout le code est à relire", () => {
    const { sync, ws, remote } = connected();
    const recu = vi.fn();
    sync.surCode(recu);
    ws.close();
    vi.advanceTimersByTime(500);
    last().open();
    expect(recu).not.toHaveBeenCalled();
    last().receive(snapshot(remote));
    expect(recu.mock.calls).toEqual([[{ type: "code", fichiers: null, versions: true, git: true, propositions: true }]]);
  });

  it("dit que les coûts ont changé, et de retour après une coupure qu'ils sont à relire", () => {
    const { sync, ws, remote } = connected();
    const recu = vi.fn();
    const partir = sync.surCouts(recu);
    ws.receive(JSON.stringify({ type: "costs" }));
    expect(recu).toHaveBeenCalledTimes(1);
    expect(sync.chat()).toEqual(emptyChat());
    ws.close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(snapshot(remote));
    expect(recu).toHaveBeenCalledTimes(2);
    partir();
    last().receive(JSON.stringify({ type: "costs" }));
    expect(recu).toHaveBeenCalledTimes(2);
  });

  it("annonce l'état des recettes à qui s'y abonne, jusqu'à ce qu'il parte", () => {
    const { sync, ws } = connected();
    const recu = vi.fn();
    const partir = sync.surRecettes(recu);
    ws.receive(JSON.stringify({ type: "recettes", executions: [{ recette: "montrer" }] }));
    expect(recu.mock.calls).toEqual([[[{ recette: "montrer" }]]]);
    partir();
    ws.receive(JSON.stringify({ type: "recettes", executions: [] }));
    expect(recu).toHaveBeenCalledTimes(1);
  });

  it("garde les recettes annoncées, et les oublie si le moteur n'en a plus au retour", () => {
    expect(new ProjectSync("p1", actor).executions()).toEqual([]);
    const { sync, ws, remote } = connected();
    const executions = [{ recette: "montrer" }];
    const accueil = JSON.stringify({ type: "welcome", peers: [] });
    expect(sync.executions()).toEqual([]);
    ws.receive(JSON.stringify({ type: "recettes", executions }));
    expect(sync.executions()).toEqual(executions);

    ws.close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(accueil);
    last().receive(JSON.stringify({ type: "recettes", executions }));
    last().receive(snapshot(remote));
    expect(sync.executions()).toEqual(executions);

    last().close();
    vi.advanceTimersByTime(500);
    last().open();
    last().receive(accueil);
    // Pas encore : une coupure d'un instant ne fait pas clignoter les demandes.
    expect(sync.executions()).toEqual(executions);
    last().receive(snapshot(remote));
    expect(sync.executions()).toEqual([]);
  });

  it("garde les versions montrées annoncées", () => {
    const { sync, ws } = connected();
    expect(sync.montrees()).toEqual([]);
    ws.receive(JSON.stringify({ type: "montrees", versions: [{ id: "v1" }] }));
    expect(sync.montrees()).toEqual([{ id: "v1" }]);
  });

  it("avis envoie le choix de l'humain, avec son texte et ses images", () => {
    const { sync, ws } = connected();
    const image = { id: "i.png", name: "apercu.png", mime: "image/png", size: 3 };
    expect(sync.avis("montrer", "bon")).toBe(true);
    sync.avis("montrer", "changer", "Plus grand", [image]);
    sync.avis("montrer", "bon", "", [], "b");
    sync.avis("montrer", "changer", "Faux", [], null, true);
    expect(ws.json().slice(-4)).toEqual([
      { type: "avis", recette: "montrer", choix: "bon", texte: "", images: [], variante: null, bug: false },
      { type: "avis", recette: "montrer", choix: "changer", texte: "Plus grand", images: [image], variante: null, bug: false },
      { type: "avis", recette: "montrer", choix: "bon", texte: "", images: [], variante: "b", bug: false },
      { type: "avis", recette: "montrer", choix: "changer", texte: "Faux", images: [], variante: null, bug: true },
    ]);
  });

  it("notify vise l'agent par défaut, un agent ou tous ; le compteur arrive du moteur", () => {
    const { sync, ws } = connected();
    expect(sync.notify("")).toBe(true);
    sync.notify("a2");
    sync.notify("tous");
    expect(ws.json().slice(-3)).toEqual([
      { type: "notify" },
      { type: "notify", agentId: "a2" },
      { type: "notify", all: true },
    ]);
    ws.receive(JSON.stringify({ type: "pending", counts: { a1: 3 } }));
    expect(sync.chat().pending).toEqual({ a1: 3 });
  });

  it("permit envoie le choix, ou null pour refuser", () => {
    const { sync, ws } = connected();
    sync.permit("r1", "ok");
    sync.permit("r2", null);
    const sent = ws.json().slice(-2);
    expect(sent[0]).toEqual({ type: "permit", requestId: "r1", optionId: "ok" });
    expect(sent[1]).toEqual({ type: "permit", requestId: "r2", optionId: null });
  });

  it("après une coupure (pas de socket), rien n'est envoyé", () => {
    const { sync, ws } = connected();
    ws.close();
    expect(sync.say("x", "fil")).toBe(false);
  });

  it("hors ligne, rien n'est envoyé et say renvoie false", () => {
    const sync = new ProjectSync("p1", actor);
    const ws = last(); // pas encore ouvert
    expect(sync.say("x", "fil")).toBe(false);
    expect(sync.openChannel(["a1"])).toBe(false);
    expect(sync.stop()).toBe(false);
    expect(sync.permit("r", null)).toBe(false);
    expect(sync.notify("")).toBe(false);
    expect(ws.json()).toEqual([]);
  });
});
