import { afterEach, describe, expect, test, vi } from "vitest";

import { sessionToken } from "./api";
import {
  type DuProjet,
  type Fiche,
  type Vu,
  adresseIcone,
  adresseSure,
  cocheesAuDepart,
  direContenu,
  direDeja,
  direManquant,
  direProjets,
  emportables,
  enAttente,
  lignesDuProjet,
  listerContenu,
  nomVersion,
  pluginsApi,
  pourquoiPas,
  signalerPlugins,
  surPlugins,
  versionsDe,
} from "./plugins";

const fiche = (plus: Partial<Fiche> = {}): Fiche => ({
  nom: "meteo",
  version: "1.0.0",
  empreinte: "aaaaaaaaaaaa",
  description: "",
  auteur: "",
  licence: "MIT",
  site: "",
  poids: 1000,
  fichiers: 0,
  redistribuable: true,
  icone: false,
  modeles: [],
  roles: [],
  methodes: [],
  serveurs: [],
  droits: [],
  remarques: [],
  ...plus,
});
const vu = (plus: Partial<Vu> = {}): Vu => ({ ...fiche(), le: "2026-01-01T00:00:00Z", partout: false, projets: [], ...plus });
const du = (plus: Partial<DuProjet> = {}): DuProjet => ({
  nom: "meteo",
  version: "1.0.0",
  empreinte: "aaaaaaaaaaaa",
  allume: true,
  herite: false,
  utilise: true,
  etat: "pret",
  ...plus,
});

afterEach(() => vi.unstubAllGlobals());

describe("les phrases", () => {
  test("le contenu se compte, au singulier comme au pluriel", () => {
    expect(direContenu(fiche())).toBe("Rien que Binome sache utiliser");
    const m = (genre: "carte" | "canevas" | "flux", id: string) => ({ id, nom: id, description: "", genre });
    expect(direContenu(fiche({ modeles: [m("carte", "a")], roles: ["r"], fichiers: 1 }))).toBe("1 carte, 1 rôle, 1 fichier");
    expect(
      direContenu(
        fiche({
          modeles: [m("flux", "f"), m("carte", "a"), m("carte", "b"), m("canevas", "c")],
          roles: ["r", "s"],
          methodes: ["x"],
          serveurs: ["y", "z"],
          fichiers: 12,
        }),
      ),
    ).toBe("2 cartes, 1 canevas, 1 flux, 2 rôles, 1 méthode, 2 serveurs MCP, 12 fichiers");
    const deux = [m("canevas", "a"), m("canevas", "b"), m("flux", "c"), m("flux", "d")];
    expect(direContenu(fiche({ modeles: deux, serveurs: ["y"] }))).toBe("2 canevas, 2 flux, 1 serveur MCP");
  });

  test("le détail du contenu, genre par genre", () => {
    expect(listerContenu(fiche())).toEqual([]);
    const l = listerContenu(
      fiche({
        modeles: [
          { id: "f", nom: "Alerte", description: "", genre: "flux" },
          { id: "c", nom: "Ciel", description: "Le temps.", genre: "carte" },
          { id: "k", nom: "Poste", description: "", genre: "canevas" },
        ],
        roles: ["Marin"],
        methodes: ["lire-un-bulletin"],
        serveurs: ["radar"],
      }),
    );
    expect(l).toEqual([
      { titre: "Cartes", noms: ["Ciel : Le temps."] },
      { titre: "Canevas", noms: ["Poste"] },
      { titre: "Flux", noms: ["Alerte"] },
      { titre: "Rôles", noms: ["Marin"] },
      { titre: "Méthodes, pas encore données aux agents", noms: ["lire-un-bulletin"] },
      { titre: "Serveurs MCP, pas encore donnés aux agents", noms: ["radar"] },
    ]);
  });

  test("ce qui est déjà là", () => {
    expect(direDeja(null)).toBe("");
    expect(direDeja("identique")).toBe("Déjà installé, à l'identique.");
    expect(direDeja("autre-version")).toContain("Une autre version est installée");
    expect(direDeja("autre-contenu")).toContain("même version, avec un autre contenu");
  });

  test("les projets qui s'en servent", () => {
    expect(direProjets([])).toBe("Aucun projet ne s'en sert");
    expect(direProjets([{ id: "a", nom: "Port" }])).toBe("Projet : Port");
    expect(direProjets([{ id: "a", nom: "Port" }, { id: "b", nom: "Mer" }])).toBe("Projets : Port, Mer");
  });

  test("pourquoi une carte manque de son plugin", () => {
    expect(direManquant("eteint")).toContain("éteint dans ce projet");
    expect(direManquant("en-attente")).toContain("attend ton accord");
    expect(direManquant("absent")).toContain("pas installé sur ce PC");
    for (const e of ["eteint", "en-attente", "absent"] as const) expect(direManquant(e)).toContain("garde son contenu");
  });

  test("une version, et deux contenus d'une même version", () => {
    const l = [vu({ version: "1.0.0", empreinte: "aaaaaaaaaaaa" }), vu({ version: "2.0.0", empreinte: "bbbbbbbbbbbb" })];
    expect(l.map((v) => nomVersion(v, l))).toEqual(["1.0.0", "2.0.0"]);
    const m = [...l, vu({ version: "1.0.0", empreinte: "cccccccccccc" })];
    expect(m.map((v) => nomVersion(v, m))).toEqual(["1.0.0 (aaaaaaaa)", "2.0.0", "1.0.0 (cccccccc)"]);
    expect(nomVersion(vu(), [vu(), vu({ nom: "autre", empreinte: "x" })])).toBe("1.0.0");
  });
});

describe("dans un projet", () => {
  const vieux = vu({ version: "1.0.0", empreinte: "a", le: "2026-01-01T00:00:00Z" });
  const neuf = vu({ version: "2.0.0", empreinte: "b", le: "2026-02-01T00:00:00Z" });
  const autre = vu({ nom: "abeille", empreinte: "z" });

  test("les versions installées, la dernière arrivée d'abord", () => {
    expect(versionsDe([vieux, autre, neuf], "meteo").map((v) => v.empreinte)).toEqual(["b", "a"]);
  });

  test("les siens, puis ceux qu'il pourrait allumer, une fois chacun", () => {
    const sien = du({ empreinte: "a" });
    const lignes = lignesDuProjet([sien], [vieux, autre, neuf]);
    expect(lignes.map((l) => [l.nom, l.version, l.empreinte, l.allume, l.dit])).toEqual([
      ["meteo", "1.0.0", "a", true, true],
      ["abeille", "1.0.0", "z", false, false],
    ]);
    expect(lignes[0].fiche).toBe(vieux);
    const vierge = lignesDuProjet([], [vieux, neuf]);
    expect(vierge.map((l) => [l.empreinte, l.etat, l.herite, l.utilise, l.fiche])).toEqual([["b", "pret", false, false, neuf]]);
  });

  test("allumé partout, il l'est ici, dans la version choisie pour tous", () => {
    const l = lignesDuProjet([], [neuf, { ...vieux, partout: true }]);
    expect(l.map((x) => [x.empreinte, x.allume, x.herite])).toEqual([["a", true, true]]);
  });

  test("sa propre fiche passe avant celle des installés", () => {
    const f = fiche({ empreinte: "a" });
    expect(lignesDuProjet([du({ empreinte: "a", fiche: f })], [vieux])[0].fiche).toBe(f);
    expect(lignesDuProjet([du({ empreinte: "zz", etat: "absent" })], [vieux])[0].fiche).toBeUndefined();
  });

  test("en attente : seulement ceux dont on a la fiche", () => {
    const f = fiche();
    const l = [du({ etat: "en-attente", fiche: f }), du({ etat: "en-attente" }), du({ etat: "absent", fiche: f }), du({ fiche: f })];
    expect(enAttente(l)).toEqual([f]);
  });
});

describe("à l'export", () => {
  const donne = du({ nom: "a", fiche: fiche({ nom: "a" }) });
  const ferme = du({ nom: "b", fiche: fiche({ nom: "b", redistribuable: false, licence: "Propriétaire" }) });
  test("ceux dont il se sert et qui sont là", () => {
    const l = [donne, ferme, du({ utilise: false, fiche: fiche() }), du({ etat: "absent", fiche: fiche() }), du({ etat: "en-attente", fiche: fiche() }), du()];
    expect(emportables(l).map((f) => f.nom)).toEqual(["a", "b"]);
    expect(cocheesAuDepart(emportables(l))).toEqual(["a"]);
  });
  test("pourquoi un plugin ne part pas", () => {
    expect(pourquoiPas(donne.fiche!)).toBeNull();
    expect(pourquoiPas(ferme.fiche!)).toContain("Sa licence (Propriétaire) ne permet pas de le donner");
    expect(pourquoiPas(fiche({ redistribuable: false, licence: "" }))).toContain("Il ne dit pas sa licence");
  });
});

test("seul un site https se suit", () => {
  expect(adresseSure("https://exemple.fr/x")).toBe("https://exemple.fr/x");
  for (const a of ["javascript:alert(1)", "http://exemple.fr", "exemple.fr", ""]) expect(adresseSure(a)).toBeNull();
});

test("un changement se dit à qui écoute, jusqu'à ce qu'il cesse", () => {
  const f = vi.fn();
  const fin = surPlugins(f);
  signalerPlugins();
  fin();
  signalerPlugins();
  expect(f).toHaveBeenCalledOnce();
});

describe("les appels", () => {
  const suivre = (corps: unknown = {}) => {
    const f = vi.fn(async (_url: string, _init: RequestInit = {}) => new Response(corps === null ? null : JSON.stringify(corps)));
    vi.stubGlobal("fetch", f);
    return () => f.mock.calls.map((c) => [c[1]?.method ?? "GET", c[0], c[1]?.body]);
  };

  test("lire", async () => {
    let faits = suivre({ plugins: [vu()] });
    expect(await pluginsApi.lister()).toEqual([vu()]);
    expect(faits()).toEqual([["GET", "/api/plugins", undefined]]);
    faits = suivre({ plugins: [du()] });
    expect(await pluginsApi.duProjet("p 1")).toEqual([du()]);
    expect(faits()).toEqual([["GET", "/api/projects/p%201/plugins", undefined]]);
  });

  test("examiner un fichier, une adresse, un dossier", async () => {
    const examen = { plugin: fiche(), deja: null };
    const faits = suivre(examen);
    const fichier = new File(["zip"], "a.binome-plugin");
    expect(await pluginsApi.examiner(fichier)).toEqual(examen);
    await pluginsApi.adresse("https://x.fr/a.zip");
    await pluginsApi.dossier("/home/a");
    expect(faits()).toEqual([
      ["POST", "/api/plugins/examiner", fichier],
      ["POST", "/api/plugins/adresse", '{"adresse":"https://x.fr/a.zip"}'],
      ["POST", "/api/plugins/dossier", '{"chemin":"/home/a"}'],
    ]);
    // Sans ce type, le navigateur annoncerait celui qu'il devine du fichier.
    const [, envoi] = vi.mocked(fetch).mock.calls[0];
    expect(new Headers(envoi?.headers).get("content-type")).toBe("application/octet-stream");
  });

  test("installer, oublier, retirer, partout, ses rôles", async () => {
    const faits = suivre({ ajoutes: ["Marin"] });
    await pluginsApi.installer("e", "p");
    await pluginsApi.installer("e");
    expect(await pluginsApi.roles("a.b", "e")).toEqual(["Marin"]);
    await pluginsApi.oublier("e");
    await pluginsApi.retirer("a.b", "e");
    await pluginsApi.partout("a.b", "e");
    await pluginsApi.partout("a.b", null);
    expect(faits()).toEqual([
      ["POST", "/api/plugins/installer", '{"empreinte":"e","projet":"p"}'],
      ["POST", "/api/plugins/installer", '{"empreinte":"e"}'],
      ["POST", "/api/plugins/a.b/e/roles", undefined],
      ["DELETE", "/api/plugins/attente/e", undefined],
      ["DELETE", "/api/plugins/a.b/e", undefined],
      ["PUT", "/api/plugins/a.b/partout", '{"empreinte":"e"}'],
      ["PUT", "/api/plugins/a.b/partout", '{"empreinte":null}'],
    ]);
  });

  test("dans un projet : allumer, changer de version, ne plus rien en dire", async () => {
    const faits = suivre(null);
    await pluginsApi.regler("p", "a.b", { allume: true, empreinte: "e" });
    await pluginsApi.regler("p", "a.b", { allume: false });
    await pluginsApi.suivre("p", "a.b");
    expect(faits()).toEqual([
      ["PUT", "/api/projects/p/plugins/a.b", '{"allume":true,"empreinte":"e"}'],
      ["PUT", "/api/projects/p/plugins/a.b", '{"allume":false}'],
      ["DELETE", "/api/projects/p/plugins/a.b", undefined],
    ]);
  });

  test("un refus porte la phrase du moteur", async () => {
    vi.stubGlobal("fetch", async () => new Response("Ce paquet demande un Binome plus récent.", { status: 400 }));
    await expect(pluginsApi.adresse("https://x.fr")).rejects.toThrow("Ce paquet demande un Binome plus récent.");
  });

  test("l'icône se lit avec le jeton", () => {
    expect(adresseIcone(fiche({ nom: "a.b", empreinte: "e" }))).toBe(`/api/plugins/a.b/e/icone?token=${sessionToken()}`);
  });
});
