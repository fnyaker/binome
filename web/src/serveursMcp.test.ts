import { describe, expect, it } from "vitest";

import type { ProjectAgent, ServeurMcp } from "./api";
import {
  ajouter,
  basculer,
  decouper,
  effectifs,
  herites,
  ligneDeCommande,
  lireConfiguration,
  lireVariables,
  type ServeurSaisi,
  recoit,
  renommer,
  resume,
  saisieDe,
  saisieVide,
  serveurDe,
  sontOutils,
} from "./serveursMcp";

const commande = (name: string, everyone = false): ServeurMcp => ({
  name,
  kind: "command",
  command: "uvx",
  args: [],
  env: [],
  everyone,
});
const web = (name: string, everyone = false): ServeurMcp => ({
  name,
  kind: "http",
  url: "https://h/mcp",
  headers: [],
  everyone,
});
const agent = (id: string, mcp?: string[] | null): ProjectAgent => ({
  id,
  name: id,
  harness: "opencode",
  model: null,
  effort: null,
  ...(mcp === undefined ? {} : { mcp }),
});
const noms = (l: ServeurMcp[]) => l.map((s) => s.name);

describe("ligne de commande", () => {
  it("se découpe comme dans un terminal, sans rien interpréter", () => {
    expect(decouper("  uvx  freecad-mcp\t--port 9875 ")).toEqual(["uvx", "freecad-mcp", "--port", "9875"]);
    expect(decouper(`sh -c 'a "b" $X \\ c' "d 'e' \\" f"g h\\ i ''`)).toEqual([
      "sh",
      "-c",
      'a "b" $X \\ c',
      "d 'e' \" fg",
      "h i",
      "",
    ]);
    expect(decouper("")).toEqual([]);
    expect(decouper("a\\")).toEqual(["a\\"]);
    expect(decouper("\\'a")).toEqual(["'a"]);
    expect(decouper("a 'b")).toBeNull();
    expect(decouper('a "b')).toBeNull();
  });

  it("se réécrit de façon à être relue à l'identique", () => {
    for (const mots of [["uvx", "a"], ["x", "a b", "l'eau", "", 'g"h', "i\\j", "k\nl"]]) {
      const [c, ...args] = mots;
      expect(decouper(ligneDeCommande(c, args))).toEqual(mots);
    }
    expect(ligneDeCommande("uvx", ["a b", "c"])).toBe("uvx 'a b' c");
  });
});

describe("saisie", () => {
  it("part vide", () => {
    expect(saisieVide(true)).toEqual({ name: "", kind: "command", cible: "", variables: "", ports: "", everyone: true });
    expect(saisieVide(false).everyone).toBe(false);
  });

  it("lit les variables, une par ligne", () => {
    expect(lireVariables("A=1=2\n\n  \nB = x y ", "=")).toEqual([
      { name: "A", value: "1=2" },
      { name: "B", value: "x y" },
    ]);
    expect(lireVariables("Authorization: Bearer a:b", ":")).toEqual([{ name: "Authorization", value: "Bearer a:b" }]);
    expect(lireVariables(" rien ", "=")).toBe("« rien » : écris NOM=valeur, une par ligne");
    expect(lireVariables(":x", ":")).toBe("« :x » : écris NOM:valeur, une par ligne");
  });

  it("décrit une commande", () => {
    const s = { name: " cao ", kind: "command" as const, cible: "uvx freecad-mcp", variables: "A=1", ports: "9875, 9876;1", everyone: true };
    expect(serveurDe(s)).toEqual({
      name: "cao",
      kind: "command",
      command: "uvx",
      args: ["freecad-mcp"],
      env: [{ name: "A", value: "1" }],
      ports: [9875, 9876, 1],
      everyone: true,
    });
    expect(serveurDe({ ...s, cible: "" })).toMatchObject({ command: "", args: [] });
    expect(serveurDe({ ...s, cible: "a 'b" })).toBe("un guillemet de la commande n'est pas fermé");
    expect(serveurDe({ ...s, variables: "A" })).toContain("NOM=valeur");
    expect(serveurDe({ ...s, ports: "65535" })).toMatchObject({ ports: [65535] });
    for (const faux of ["0", "65536", "x", "1.5", "80x", "-1"]) {
      expect(serveurDe({ ...s, ports: `1 ${faux}` })).toBe(`« ${faux} » n'est pas un port (1 à 65535)`);
    }
  });

  it("décrit une adresse, avec ses en-têtes", () => {
    for (const kind of ["http", "sse"] as const) {
      const s = { name: "w", kind, cible: " https://h/ ", variables: "X-A: 1", ports: "", everyone: false };
      expect(serveurDe(s)).toEqual({
        name: "w",
        kind,
        url: "https://h/",
        headers: [{ name: "X-A", value: "1" }],
        ports: [],
        everyone: false,
      });
    }
  });

  it("se retrouve en modifiant un serveur", () => {
    const cao: ServeurSaisi = {
      ...(commande("cao", true) as Extract<ServeurMcp, { kind: "command" }>),
      args: ["a b"],
      env: [
        { name: "A", value: "1" },
        { name: "B", value: "2" },
      ],
      ports: [1, 2],
    };
    expect(saisieDe(cao)).toEqual({
      name: "cao",
      kind: "command",
      cible: "uvx 'a b'",
      variables: "A=1\nB=2",
      ports: "1 2",
      everyone: true,
    });
    expect(serveurDe(saisieDe(cao))).toEqual(cao);
    const w = { ...web("w"), headers: [{ name: "X", value: "y" }] } as ServeurSaisi;
    expect(saisieDe(w)).toEqual({ name: "w", kind: "http", cible: "https://h/mcp", variables: "X: y", ports: "", everyone: false });
    expect(serveurDe(saisieDe(w))).toEqual({ ...w, ports: [] });
    expect(resume(cao)).toBe("uvx 'a b'");
    expect(resume(w)).toBe("https://h/mcp");
    const service = (ecriture: boolean): ServeurMcp => ({ name: "gmail", kind: "service", connexion: "google", ecriture, everyone: false });
    expect(resume(service(false))).toBe("Service relié, lecture seule");
    expect(resume(service(true))).toBe("Service relié, lecture et écriture");
  });
});

describe("configuration collée", () => {
  it("lit la forme habituelle, avec ou sans enveloppe", () => {
    const serveurs = {
      cao: { command: "uvx", args: ["freecad-mcp", 1], env: { A: 1 } },
      nu: { command: "x" },
      web: { url: "https://h", headers: { X: "y" } },
      vieux: { type: "sse", url: "https://s" },
      gemini: { httpUrl: "https://g" },
      antigravity: { serverUrl: "https://a" },
    };
    const attendu: ServeurMcp[] = [
      { name: "cao", kind: "command", command: "uvx", args: ["freecad-mcp", "1"], env: [{ name: "A", value: "1" }], everyone: true },
      { name: "nu", kind: "command", command: "x", args: [], env: [], everyone: true },
      { name: "web", kind: "http", url: "https://h", headers: [{ name: "X", value: "y" }], everyone: true },
      { name: "vieux", kind: "sse", url: "https://s", headers: [], everyone: true },
      { name: "gemini", kind: "http", url: "https://g", headers: [], everyone: true },
      { name: "antigravity", kind: "http", url: "https://a", headers: [], everyone: true },
    ];
    for (const racine of [{ mcpServers: serveurs }, { servers: serveurs }, serveurs]) {
      expect(lireConfiguration(JSON.stringify(racine), true)).toEqual(attendu);
    }
    expect((lireConfiguration(JSON.stringify(serveurs), false) as ServeurMcp[])[0].everyone).toBe(false);
  });

  it("dit ce qui ne va pas", () => {
    expect(lireConfiguration("{", true)).toBe("Ce texte n'est pas du JSON : copie tout le bloc, accolades comprises.");
    for (const vide of ["{}", "[]", '["a"]', "null", "3", '"abc"', '{"mcpServers":{}}']) {
      expect(lireConfiguration(vide, true)).toBe("Aucun serveur dans cette configuration.");
    }
    for (const faux of ['{"a":{}}', '{"a":3}', '{"a":null}', '{"a":["x"]}']) {
      expect(lireConfiguration(faux, true)).toBe("« a » n'a ni commande ni adresse");
    }
  });
});

describe("listes et sélections", () => {
  it("un ajout du même nom remplace, à sa place", () => {
    const liste = [commande("a"), commande("b")];
    expect(ajouter(liste, [web("A"), web("c")])).toEqual([web("A"), commande("b"), web("c")]);
    expect(effectifs(liste, [web("B")])).toEqual([commande("a"), web("B")]);
    expect(noms(herites(liste, [web(" B ")]))).toEqual(["a"]);
    expect(noms(herites(liste, [web("b"), web("c")]))).toEqual(["a"]);
    expect(noms(herites(liste, []))).toEqual(["a", "b"]);
  });

  it("un agent sans sélection reçoit ceux donnés d'office", () => {
    expect(recoit(agent("x"), commande("a", true))).toBe(true);
    expect(recoit(agent("x", null), commande("a", false))).toBe(false);
    expect(recoit(agent("x", ["A"]), commande("a", false))).toBe(true);
    expect(recoit(agent("x", []), commande("a", true))).toBe(false);
  });

  it("cocher part de ce que l'agent reçoit, et revient au défaut", () => {
    const serveurs = [commande("a", true), commande("b"), commande("c", true)];
    const y = agent("y");
    let agents = basculer([agent("x"), y], "x", serveurs, serveurs[1]);
    expect(agents[0].mcp).toEqual(["a", "b", "c"]);
    expect(agents[1]).toBe(y);
    agents = basculer(agents, "x", serveurs, serveurs[0]);
    expect(agents[0].mcp).toEqual(["b", "c"]);
    agents = basculer(agents, "x", serveurs, serveurs[1]);
    expect(agents[0].mcp).toEqual(["c"]);
    agents = basculer(agents, "x", serveurs, serveurs[0]);
    expect(agents[0].mcp).toBeNull();
  });

  it("les sélections suivent un nouveau nom", () => {
    const [x, y] = renommer([agent("x", ["A", "b"]), agent("y")], "a", "z");
    expect(x.mcp).toEqual(["z", "b"]);
    expect(y).toEqual(agent("y"));
  });
});

it("compte les outils d'un essai", () => {
  expect([0, 1, 2].map(sontOutils)).toEqual(["aucun outil", "1 outil", "2 outils"]);
});
