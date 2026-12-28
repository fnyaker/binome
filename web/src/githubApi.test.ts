import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { aRelier } from "./codeApi";
import { githubApi } from "./githubApi";

const appels: unknown[] = [];
let statut = 200;
let corps = "";
beforeEach(() => {
  appels.length = 0;
  [statut, corps] = [200, ""];
  vi.stubGlobal("fetch", async (route: string, init: RequestInit) => {
    appels.push([init.method, route, init.body === undefined ? undefined : JSON.parse(init.body as string)]);
    return new Response(corps, { status: statut });
  });
});
afterEach(() => vi.unstubAllGlobals());

const g = githubApi("p 1");
const d = g.dans({ proprietaire: "a/b", nom: "ma.chine" });
const R = "/api/projects/p%201/code/github";
const D = `${R}/a%2Fb/ma.chine`;
const fichier = { chemin: "a b", genre: "modifie" as const, de: null, plus: 1, moins: 0, plages: [] };
const neuve = { titre: "t", corps: "", de: "x", vers: "main", brouillon: true };
const remarques = [{ chemin: "a", de: 1, a: 2, texte: "x" }];

it.each<[string, () => Promise<unknown>, string, string, unknown]>([
  ["où en est GitHub", () => g.etat(), "GET", R, undefined],
  ["relier avec ce PC", () => g.relier(), "POST", "/api/github/connexion", {}],
  ["relier avec un jeton", () => g.relier("j"), "POST", "/api/github/connexion", { jeton: "j" }],
  ["délier", () => g.delier(), "DELETE", "/api/github/connexion", {}],
  ["les branches qui reçoivent", () => d.bases(), "GET", `${D}/bases`, undefined],
  ["les demandes", () => d.demandes(true), "GET", `${D}/demandes?fermees=true`, undefined],
  ["ouvrir", () => d.ouvrir(neuve), "POST", `${D}/demandes`, neuve],
  ["lire", () => d.detail(7), "GET", `${D}/demandes/7`, undefined],
  ["un fichier", () => d.paire(7, fichier, "b", "t"), "GET", `${D}/demandes/7/fichier?chemin=a+b&base=b&tete=t`, undefined],
  [
    "un fichier renommé",
    () => d.paire(7, { ...fichier, de: "vieux" }, "b", "t"),
    "GET",
    `${D}/demandes/7/fichier?chemin=a+b&de=vieux&base=b&tete=t`,
    undefined,
  ],
  ["le journal d'un test", () => d.journal(5), "GET", `${D}/tests/5/journal`, undefined],
  [
    "relire",
    () => d.relire(7, "changements", "mot", "t", remarques),
    "POST",
    `${D}/demandes/7/relecture`,
    { verdict: "changements", texte: "mot", tete: "t", remarques },
  ],
  ["sortir du brouillon", () => d.prete(7), "POST", `${D}/demandes/7/prete`, {}],
  ["mettre à jour", () => d.mettreAJour(7, "t"), "POST", `${D}/demandes/7/mettre-a-jour`, { tete: "t" }],
  ["fermer", () => d.fermer(7, true), "POST", `${D}/demandes/7/fermer`, { fermee: true }],
  [
    "fusionner",
    () => d.fusionner(7, "squash", "t", true),
    "POST",
    `${D}/demandes/7/fusionner`,
    { methode: "squash", tete: "t", effacerBranche: true },
  ],
  ["aller sur la branche", () => d.branche(7, "x", "main"), "POST", `${D}/demandes/7/branche`, { nom: "x", aussi: "main" }],
  ["répondre", () => d.repondre("F/1", "oui"), "POST", `${D}/fils/F%2F1/repondre`, { texte: "oui" }],
  ["régler", () => d.regler("F1", false), "POST", `${D}/fils/F1/regler`, { regle: false }],
])("%s", async (_, faire, methode, route, envoye) => {
  await faire();
  expect(appels).toEqual([[methode, route, envoye]]);
});

it("rend le journal tel quel, même s'il ressemble à du JSON", async () => {
  corps = "12\n";
  expect(await d.journal(5)).toBe("12\n");
});

it("reconnaît un accès à relier", async () => {
  statut = 424;
  expect(aRelier(await d.detail(7).catch((e) => e))).toBe(true);
  statut = 409;
  expect(aRelier(await d.detail(7).catch((e) => e))).toBe(false);
  expect(aRelier(new Error("424"))).toBe(false);
});
