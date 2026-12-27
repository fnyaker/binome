import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Fichier } from "./code";
import { codeApi, dejaPris, enregistrer, introuvable } from "./codeApi";

const appels: { route: string; methode: string; corps: unknown; jeton: string }[] = [];
let reponses: { statut: number; corps: unknown }[] = [];

beforeEach(() => {
  appels.length = 0;
  reponses = [];
  sessionStorage.setItem("binome.token", "jeton");
  localStorage.setItem("binome.name", "Ada");
  vi.stubGlobal("fetch", async (route: string, init: RequestInit) => {
    appels.push({
      route,
      methode: init.method ?? "GET",
      corps: init.body === undefined ? undefined : JSON.parse(init.body as string),
      jeton: (init.headers as Record<string, string>)["x-binome-token"],
    });
    const r = reponses.shift() ?? { statut: 200, corps: null };
    const texte = typeof r.corps === "string" ? r.corps : r.corps === null ? "" : JSON.stringify(r.corps);
    return new Response(r.statut === 204 ? null : texte, { status: r.statut });
  });
});
afterEach(() => vi.unstubAllGlobals());

const c = codeApi("p 1");
const base = { texte: "a", empreinte: "e" };
const R = "/api/projects/p%201/code";

describe("les routes du § 5", () => {
  it.each<[string, () => Promise<unknown>, string, string, unknown]>([
    ["un dossier", () => c.dossier("src/a b"), "GET", "/dossier?chemin=src%2Fa+b", undefined],
    ["un fichier", () => c.fichier("a&b"), "GET", "/fichier?chemin=a%26b", undefined],
    ["renommer", () => c.renommer("a", "b"), "POST", "/renommer", { de: "a", vers: "b", nom: "Ada" }],
    ["supprimer", () => c.supprimer("a"), "DELETE", "/fichier?chemin=a&nom=Ada", undefined],
    ["chercher", () => c.chercher("mot", true), "GET", "/chercher?q=mot&casse=true", undefined],
    ["les versions", () => c.versions({}), "GET", "/versions?limite=50", undefined],
    ["la suite d'un fichier", () => c.versions({ chemin: "a", avant: 7 }), "GET", "/versions?limite=50&chemin=a&avant=7", undefined],
    ["ce qu'une version a changé", () => c.paireVersion(3, "a"), "GET", "/versions/3/fichier?chemin=a", undefined],
    ["annuler une version", () => c.annuler(3, null), "POST", "/versions/3/annuler", { chemins: null, nom: "Ada" }],
    ["annuler un fichier", () => c.annuler(3, ["a"]), "POST", "/versions/3/annuler", { chemins: ["a"], nom: "Ada" }],
    ["les propositions", () => c.propositions(), "GET", "/propositions", undefined],
    [
      "proposer",
      () => c.proposer({ chemin: "a", base, texte: "b", commentaire: "mot", agent: "x" }),
      "POST",
      "/propositions",
      { chemin: "a", base, texte: "b", commentaire: "mot", agent: "x", nom: "Ada" },
    ],
    ["les réservations", () => c.reserves(), "GET", "/reserves", undefined],
    ["libérer", () => c.liberer("a/1", "src/a b"), "DELETE", "/reserves?agent=a%2F1&chemin=src%2Fa+b", undefined],
    ["les copies", () => c.copies(), "GET", "/copies", undefined],
    ["un fichier d'une copie", () => c.paireCopie("a/1", "b"), "GET", "/copies/a%2F1/fichier?chemin=b", undefined],
    ["reprendre une copie", () => c.reprendreCopie("a1", ["b"], "s"), "POST", "/copies/a1/reprendre", { chemins: ["b"], sceau: "s" }],
    ["mettre à jour une copie", () => c.mettreAJourCopie("a1"), "POST", "/copies/a1/mettre-a-jour", {}],
    ["effacer une copie", () => c.effacerCopie("a1"), "DELETE", "/copies/a1", undefined],
    ["retirer", () => c.retirer(4), "DELETE", "/propositions/4", undefined],
    ["les diagnostics", () => c.diagnostics("a b"), "GET", "/diagnostics?chemin=a+b", undefined],
    ["Git", () => c.git(), "GET", "/git", undefined],
    ["un fichier de Git", () => c.paireGit("a"), "GET", "/git/fichier?chemin=a", undefined],
    ["un commit", () => c.commit("abc"), "GET", "/git/commits/abc", undefined],
    ["un fichier d'un commit", () => c.paireCommit("abc", "a"), "GET", "/git/commits/abc/fichier?chemin=a", undefined],
    ["créer le dépôt", () => c.creerDepot(), "POST", "/git/depot", {}],
    ["changer de branche", () => c.branche("b", true), "POST", "/git/branche", { nom: "b", creer: true }],
    ["commiter", () => c.commiter("m", ["a"]), "POST", "/git/commit", { message: "m", chemins: ["a"] }],
    [
      "commiter la première fois",
      () => c.commiter("m", ["a"], { nom: "Ada", email: "a@b", projet: true }),
      "POST",
      "/git/commit",
      { message: "m", chemins: ["a"], identite: { nom: "Ada", email: "a@b", projet: true } },
    ],
    ["récupérer", () => c.recuperer(false), "POST", "/git/recuperer", { regarder: false }],
    ["pousser", () => c.pousser(), "POST", "/git/pousser", {}],
    ["pousser vers une adresse", () => c.pousser("https://x/y"), "POST", "/git/pousser", { adresse: "https://x/y" }],
  ])("%s", async (_, appeler, methode, route, corps) => {
    reponses = [{ statut: 200, corps: { ok: 1 } }];
    expect(await appeler()).toEqual({ ok: 1 });
    expect(appels).toEqual([{ route: R + route, methode, corps, jeton: "jeton" }]);
  });

  it("une réponse vide ne rend rien", async () => {
    reponses = [{ statut: 204, corps: null }];
    expect(await c.retirer(1)).toBeUndefined();
  });

  it("une erreur porte le texte du moteur, ou son numéro", async () => {
    reponses = [{ statut: 400, corps: "Chemin refusé" }, { statut: 502, corps: "" }];
    await expect(c.git()).rejects.toThrow(/^Chemin refusé$/);
    await expect(c.git()).rejects.toThrow(/^Erreur 502$/);
  });

  it("reconnaît un fichier qui n'est plus là", async () => {
    reponses = [{ statut: 404, corps: "Introuvable" }, { statut: 400, corps: "Refusé" }];
    expect(introuvable(await c.fichier("a").catch((e) => e))).toBe(true);
    expect(introuvable(await c.fichier("a").catch((e) => e))).toBe(false);
    expect(introuvable(new Error("404"))).toBe(false);
    reponses = [{ statut: 409, corps: "Pris" }, { statut: 404, corps: "Introuvable" }];
    expect(dejaPris(await c.renommer("a", "b").catch((e) => e))).toBe(true);
    expect(dejaPris(await c.renommer("a", "b").catch((e) => e))).toBe(false);
    expect(dejaPris(new Error("409"))).toBe(false);
  });

  it("un moteur muet se dit en français", async () => {
    vi.stubGlobal("fetch", () => Promise.reject(new TypeError("Failed to fetch")));
    await expect(c.git()).rejects.toThrow("Binome ne répond pas.");
  });
});

describe("enregistrer un fichier", () => {
  const disque = (texte: string, empreinte: string): Fichier => ({ chemin: "a", texte, empreinte, ecriture: true, sorte: "texte", dernier: null });

  it("écrit, et rend ce qui est sur le disque", async () => {
    reponses = [{ statut: 200, corps: { empreinte: "e2" } }, { statut: 200, corps: disque("b", "e2") }];
    expect(await enregistrer(c, "a", "b", base)).toEqual({ fichier: disque("b", "e2") });
    expect(appels.map((x) => [x.methode, x.route])).toEqual([["PUT", `${R}/fichier`], ["GET", `${R}/fichier?chemin=a`]]);
    expect(appels[0].corps).toEqual({ chemin: "a", texte: "b", base, nom: "Ada" });
  });

  it("une fusion sans conflit s'enregistre d'elle-même, sur le disque d'à présent", async () => {
    reponses = [
      { statut: 409, corps: { disque: disque("d", "e3"), fusion: { texte: "b+d", conflits: 0 } } },
      { statut: 200, corps: { empreinte: "e4" } },
      { statut: 200, corps: disque("b+d", "e4") },
    ];
    expect(await enregistrer(c, "a", "b", base)).toEqual({ fichier: disque("b+d", "e4") });
    expect(appels[1].corps).toEqual({ chemin: "a", texte: "b+d", base: { texte: "d", empreinte: "e3" }, nom: "Ada" });
  });

  it("un vrai conflit revient à l'humain", async () => {
    reponses = [{ statut: 409, corps: { disque: disque("d", "e3"), fusion: { texte: "?", conflits: 1 } } }];
    expect(await enregistrer(c, "a", "b", base)).toEqual({ conflit: disque("d", "e3") });
    expect(appels).toHaveLength(1);
  });

  it("un fichier qui change sans cesse finit par revenir à l'humain", async () => {
    const encore = { statut: 409, corps: { disque: disque("d", "e3"), fusion: { texte: "x", conflits: 0 } } };
    reponses = Array.from({ length: 9 }, () => encore);
    expect(await enregistrer(c, "a", "b", base)).toEqual({ conflit: disque("d", "e3") });
    expect(appels).toHaveLength(3);
  });

  it("une création sur un fichier qui existe revient à l'humain, même sans fusion", async () => {
    reponses = [{ statut: 409, corps: { disque: disque("d", "e3"), fusion: { texte: "b", conflits: 0 } } }];
    expect(await enregistrer(c, "a", "b", null)).toEqual({ conflit: disque("d", "e3") });
    expect(appels).toHaveLength(1);
  });

  it("un 409 sans détail est une erreur comme une autre", async () => {
    reponses = [{ statut: 409, corps: "Déjà pris" }];
    await expect(enregistrer(c, "a", "b", base)).rejects.toThrow("Déjà pris");
    reponses = [{ statut: 409, corps: { autre: 1 } }];
    await expect(enregistrer(c, "a", "b", base)).rejects.toThrow('{"autre":1}');
  });
});

it("un refus qui ne décrit pas de conflit se dit tel quel", async () => {
  const conflit = { disque: { texte: "x", empreinte: "f" }, fusion: { texte: "y", conflits: 1 } };
  for (const r of [{ statut: 500, corps: conflit }, { statut: 409, corps: "Pris." }, { statut: 409, corps: { disque: conflit.disque } }, { statut: 409, corps: { fusion: conflit.fusion } }]) {
    reponses = [r];
    await expect(enregistrer(c, "a", "b", base)).rejects.toThrow(typeof r.corps === "string" ? r.corps : JSON.stringify(r.corps));
  }
  vi.stubGlobal("fetch", async () => Promise.reject(new Error("coupé")));
  await expect(enregistrer(c, "a", "b", base)).rejects.toThrow("Binome ne répond pas. Réessaie dans un instant.");
});

it("envoie du JSON", async () => {
  const f = vi.fn(async (_r: string, _i: RequestInit) => new Response("null"));
  vi.stubGlobal("fetch", f);
  await c.renommer("a", "b");
  expect((f.mock.calls[0][1].headers as Record<string, string>)["content-type"]).toBe("application/json");
});

it("lit une image telle quelle, et dit pourquoi elle manque", async () => {
  reponses = [{ statut: 200, corps: "octets" }, { statut: 404, corps: "Plus là." }];
  const b = await c.image("a b.png");
  expect(await b.text()).toBe("octets");
  expect(appels[0]).toMatchObject({ methode: "GET", route: `${R}/image?chemin=a+b.png` });
  await expect(c.image("x.png")).rejects.toThrow("Plus là.");
});
