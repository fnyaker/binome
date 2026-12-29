import { afterEach, describe, expect, it, vi } from "vitest";

import { api } from "./api";
import {
  type HarnessConnu,
  aInstaller,
  adresses,
  codeMontre,
  direCompte,
  direFin,
  direInstallation,
  enMouvement,
  provenance,
  repliee,
  site,
  texteEcran,
  urlConnexion,
} from "./harness";

const h = (id: string, change: Partial<HarnessConnu> = {}): HarnessConnu => ({
  id,
  nom: id,
  editeur: "x",
  installe: false,
  version: null,
  aInstaller: "1.2.3",
  source: "@x/y",
  installation: null,
  echec: null,
  masqueePar: null,
  compte: null,
  lecture: false,
  connexion: false,
  voies: [],
  note: null,
  avis: null,
  abonnement: null,
  prudence: false,
  ...change,
});
const c = (...harness: HarnessConnu[]) => ({ refus: null, harness });
const installation = { commencee: true, lignes: [] };
const echec = { annulee: false, quoi: "", remede: "", lignes: [] };

afterEach(() => vi.unstubAllGlobals());

describe("les harness à installer", () => {
  it("sont ceux que la détection n'a pas vus", () => {
    expect(aInstaller(c(h("a"), h("b"), h("d")), ["b"]).map((x) => x.id)).toEqual(["a", "d"]);
  });

  it("se relisent tant que l'un d'eux bouge", () => {
    expect(enMouvement(c(h("a"), h("b", { installe: true })), ["b"])).toBe(false);
    for (const change of [{ installation }, { lecture: true }, { connexion: true }, { installe: true }])
      expect(enMouvement(c(h("b"), h("a", change)), ["b"]), JSON.stringify(change)).toBe(true);
  });

  it("se replient s'ils sont nombreux, sauf s'il y a de quoi les regarder", () => {
    const cinq = ["a", "b", "c", "d", "e"].map((id) => h(id));
    expect(repliee(cinq, ["z"])).toBe(true);
    expect(repliee(cinq.slice(1), ["z"])).toBe(false);
    expect(repliee(cinq, [])).toBe(false);
    expect(repliee([...cinq, h("f", { installation })], ["z"])).toBe(false);
    expect(repliee([...cinq, h("f", { echec })], ["z"])).toBe(false);
    expect(repliee([...cinq, h("f", { echec: { ...echec, annulee: true } })], ["z"])).toBe(true);
  });

  it("disent d'où ils viennent", () => {
    expect(provenance(h("a"))).toBe("npm, version 1.2.3");
    expect(provenance(h("a", { source: "https://cursor.com/install", aInstaller: null }))).toBe("installeur de cursor.com, dernière version");
    expect(provenance(h("a", { source: "x-https://y/z" }))).toBe("npm, version 1.2.3");
  });

  it("disent où ils en sont", () => {
    expect(direInstallation({ commencee: false, lignes: ["x"] })).toContain("En attente");
    expect(direInstallation(installation)).toBe("Démarrage…");
    expect(direInstallation({ commencee: true, lignes: ["a", "b", "c"] })).toBe("c");
  });
});

it("l'état du compte se dit, même pendant qu'il se relit", () => {
  expect(direCompte(h("a", { compte: "connecte", lecture: true }))).toBe("Compte connecté");
  expect(direCompte(h("a", { compte: "nonConnecte", lecture: true }))).toBe("Compte : vérification…");
  expect(direCompte(h("a", { compte: "nonConnecte" }))).toBe("Aucun compte connecté");
  expect(direCompte(h("a", { compte: "inconnu" }))).toContain("ne dit pas");
});

it("la fin d'une connexion dit où l'on en est", () => {
  expect(direFin(h("a", { compte: "connecte", lecture: true }))).toContain("Vérification");
  expect(direFin(h("a", { compte: "connecte" }))).toContain("le compte est connecté");
  expect(direFin(h("a", { compte: "nonConnecte" }))).toContain("recommencer");
  expect(direFin(h("a", { compte: "inconnu" }))).toContain("un message à un agent");
});

describe("ce que montre la connexion", () => {
  const ecran = (...lignes: (string | [string])[]) => ({
    length: lignes.length,
    getLine: (i: number) => {
      const l = lignes[i];
      const texte = Array.isArray(l) ? l[0] : l;
      return { isWrapped: Array.isArray(l), translateToString: (rogner?: boolean) => (rogner ? texte : texte.padEnd(20)) };
    },
  });

  it("une adresse coupée au bord se recolle", () => {
    expect(texteEcran(ecran("ab", "cd"), 80)).toBe("ab\ncd");
    expect(texteEcran(ecran("https://a.b", ["cde"], "f"), 11)).toBe("https://a.bcde\nf");
    // Le programme a compté lui-même les colonnes.
    expect(texteEcran(ecran("https://a.b", "cdefghijklm", "n o"), 11)).toBe("https://a.bcdefghijklmn o");
    expect(texteEcran(ecran("https://a.b", "cde"), 12)).toBe("https://a.b\ncde");
    expect(texteEcran(ecran("https://a.b", " cde"), 11)).toBe("https://a.b\n cde");
    expect(texteEcran(ecran("x https://a", "", "b"), 11)).toBe("x https://a\n\nb");
    expect(texteEcran(ecran("deux mots x", "suite"), 11)).toBe("deux mots x\nsuite");
    expect(texteEcran(ecran("https://a b", "suite"), 11)).toBe("https://a b\nsuite");
    expect(texteEcran(ecran("https:// ab", "suite"), 11)).toBe("https:// ab\nsuite");
  });

  it("les adresses s'ouvrent, sans leur ponctuation ni les vieilles", () => {
    expect(adresses("rien, http://x.y")).toEqual([]);
    expect(adresses("Va sur https://a.b/c?d=e&f=g. Puis (https://a.b/c?d=e&f=g).")).toEqual(["https://a.b/c?d=e&f=g"]);
    expect(adresses("https://un.fr https://deux.fr │https://trois.fr│")).toEqual(["https://deux.fr", "https://trois.fr"]);
    expect(site("https://auth.exemple/a?b")).toBe("auth.exemple");
    expect(site("https://auth.exemple?b")).toBe("auth.exemple");
    expect(site("https://auth.exemple#b")).toBe("auth.exemple");
  });

  it("le code à recopier est le dernier, jamais celui d'une adresse", () => {
    expect(codeMontre("code: ABCD-1234, EFGH-5678, puis WXYZ-98765")).toBe("WXYZ-98765");
    expect(codeMontre("https://a.b/?user_code=ABCD-1234")).toBeNull();
    expect(codeMontre("GPT-5 UTF-8 SHA-256 abcd-1234 ABCDEF-1234 ABCD-123456")).toBeNull();
  });
});

it("les routes", async () => {
  const appel = vi.fn(async (_u: string, _i: RequestInit) => new Response(null, { status: 204 }));
  vi.stubGlobal("fetch", appel);
  await api.harness.installer("codex");
  await api.harness.annuler("codex");
  await api.harness.connecter("codex", { voie: "chatgpt", cols: 80, rows: 24 });
  await api.harness.fermer("codex");
  await api.harness.catalogue();
  expect(appel.mock.calls.map(([u, i]) => [i.method, u, i.body])).toEqual([
    ["POST", "/api/harnesses/codex/installation", undefined],
    ["DELETE", "/api/harnesses/codex/installation", undefined],
    ["POST", "/api/harnesses/codex/connexion", '{"voie":"chatgpt","cols":80,"rows":24}'],
    ["DELETE", "/api/harnesses/codex/connexion", undefined],
    [undefined, "/api/harnesses/catalogue", undefined],
  ]);
  vi.stubGlobal("sessionStorage", { getItem: () => "tok", setItem: () => {} });
  expect(urlConnexion("codex")).toBe(`ws://${location.host}/ws/harnesses/codex/connexion?token=tok`);
});
