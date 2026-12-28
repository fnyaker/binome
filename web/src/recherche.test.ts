import { describe, expect, it } from "vitest";

import { lireDuDepot } from "../essais/depot";
import type { Permission } from "./chat";
import type { Recit } from "./flux/recits";
import { FLUX_RECHERCHE, champFlux, echecDe, enMarkdown, estRecherche, etapesSuivies, lireDemande, lirePlan, lireRapport, morceaux, siteDe, verifiees } from "./recherche";

const SOURCES = [
  { titre: "Un", url: "https://www.un.fr/a?b=1", date: "2026-03-01", verifiee: true },
  { titre: "Deux", url: null, date: "", verifiee: false },
];

describe("ce que la carte garde", () => {
  it("reconnaît la carte Recherche à son manifeste", () => {
    expect(estRecherche({ manifeste: { recherche: true } })).toBe(true);
    for (const manifeste of [undefined, null, {}, { recherche: "oui" }]) expect(estRecherche({ manifeste })).toBe(false);
  });

  it("lit la question, posée par l'humain ou proposée par un agent", () => {
    expect(lireDemande({ question: " Pourquoi ? ", rapide: true })).toEqual({ question: "Pourquoi ?", rapide: true });
    expect(lireDemande({ question: "Pourquoi ?" })).toEqual({ question: "Pourquoi ?", rapide: false });
    for (const v of [undefined, null, "texte", { question: 3 }, { question: "  " }]) expect(lireDemande(v)).toBeNull();
  });

  it("lit le plan, sans ce qui n'est pas du texte", () => {
    expect(lirePlan({ comprise: "Q", piste_1: "un", piste_2: 2, piste_3: "" })).toEqual({ comprise: "Q", pistes: { "Piste 1": "un" } });
    expect(lirePlan(null)).toEqual({ comprise: "", pistes: {} });
  });

  it("lit un rapport complet", () => {
    expect(
      lireRapport({
        reponse: "Oui [1].",
        rapport: "Détail",
        sources: [
          { titre: "Un", url: "https://www.un.fr/a?b=1", date: "2026-03-01", verifiee: true },
          { titre: "Deux", url: "https://pas une adresse" },
        ],
        limites: "Peu de sources",
        confiance: "moyenne",
      }),
    ).toEqual({ reponse: "Oui [1].", rapport: "Détail", sources: SOURCES, limites: "Peu de sources", confiance: "moyenne" });
  });

  it("lit chaque confiance", () => {
    for (const confiance of ["forte", "moyenne", "faible"]) expect(lireRapport({ reponse: "Oui", confiance })?.confiance).toBe(confiance);
  });

  it("garde ce qu'il peut d'un rapport abîmé, et le rang de chaque source", () => {
    const r = lireRapport({ reponse: "Oui", sources: ["https://a.fr/x", null, 5, { url: "javascript:alert('https://a.fr')" }, { url: "http://b.fr", verifiee: "oui" }], confiance: "totale" })!;
    expect(r.sources).toEqual([
      { titre: "a.fr", url: "https://a.fr/x", date: "", verifiee: false },
      { titre: "Source illisible", url: null, date: "", verifiee: false },
      { titre: "Source illisible", url: null, date: "", verifiee: false },
      { titre: "javascript:alert('https://a.fr')", url: null, date: "", verifiee: false },
      { titre: "b.fr", url: "http://b.fr/", date: "", verifiee: false },
    ]);
    expect([r.rapport, r.limites, r.confiance]).toEqual(["", "", null]);
    expect(lireRapport({ rapport: "Seul" })?.rapport).toBe("Seul");
    expect(lireRapport({ reponse: "Oui", sources: "aucune" })?.sources).toEqual([]);
    for (const v of [undefined, null, "texte", {}, { sources: [] }, { reponse: 1 }]) expect(lireRapport(v)).toBeNull();
  });
});

describe("les sources", () => {
  it("relie un numéro cité à sa source, seul ou en liste", () => {
    expect(morceaux("Vrai [1], faux[1, 2] et [2;1].", SOURCES)).toEqual([
      "Vrai",
      { n: 1, source: SOURCES[0] },
      ", faux",
      { n: 1, source: SOURCES[0] },
      { n: 2, source: SOURCES[1] },
      " et",
      { n: 2, source: SOURCES[1] },
      { n: 1, source: SOURCES[0] },
      ".",
    ]);
  });

  it("lit les grands numéros et les espaces autour des virgules", () => {
    const douze = Array.from({ length: 12 }, (_, i) => ({ titre: `S${i + 1}`, url: null, date: "", verifiee: false }));
    const numeros = (t: string) => morceaux(t, douze).map((m) => (typeof m === "string" ? m : m.n));
    expect(numeros("a[12] b[1  ,  11;2]")).toEqual(["a", 12, " b", 1, 11, 2]);
  });

  it("colle le numéro au mot, pour qu'il ne parte pas seul à la ligne", () => {
    expect(morceaux(" [1] puis  ", SOURCES)).toEqual([{ n: 1, source: SOURCES[0] }, " puis  "]);
  });

  it("laisse en texte ce qui ne cite rien", () => {
    for (const t of ["", "Rien", "[3]", "[0]", "[1, 3]", "tableau[i]", "[2026]"]) expect(morceaux(t, SOURCES)).toEqual(t ? [t] : []);
  });

  it("nomme le site sans son www", () => {
    expect(siteDe("https://www.un.fr/a")).toBe("un.fr");
    expect(siteDe("https://docs.un.fr:8443/a")).toBe("docs.un.fr:8443");
    expect(siteDe("https://mon.www.fr/a")).toBe("mon.www.fr");
  });

  it("compte celles qui sont recoupées", () => {
    expect(verifiees(SOURCES)).toBe("1 sur 2 recoupée");
    expect(verifiees([SOURCES[0], SOURCES[0]])).toBe("2 sur 2 recoupées");
    expect(verifiees([SOURCES[1]])).toBe("aucune recoupée");
    expect(verifiees([])).toBe("");
  });

  it("se copie en Markdown, avec les adresses", () => {
    const rapport = { reponse: "Oui [1].", rapport: "Détail", sources: SOURCES, limites: "Peu", confiance: "forte" as const };
    expect(enMarkdown("Est-ce vrai ?", rapport)).toBe(
      "# Est-ce vrai ?\n\nOui [1].\n\nDétail\n\n## Ce qui reste incertain\n\nPeu\n\n## Sources\n\n1. Un : https://www.un.fr/a?b=1\n2. Deux",
    );
    expect(enMarkdown("Q", { ...rapport, rapport: "", limites: "", sources: [] })).toBe("# Q\n\nOui [1].");
  });
});

const noeud = (id: string, nom: string, sorte = "agent") => ({ id, nom, sorte, params: {}, x: 0, y: 0 });
const DEFINITION = {
  noeuds: [
    noeud("d", "Départ", "depart"),
    noeud("r", "Réponse rapide"),
    noeud("p", "Plan"),
    noeud("p1", "Piste 1"),
    noeud("s", "Synthèse"),
  ],
} as unknown as Recit["definition"];
const recit = (plus: Partial<Recit>): Recit => ({
  id: "e",
  flux: "f",
  nom: "Recherche approfondie",
  etat: "en-cours",
  debut: "2026-01-01T00:00:00Z",
  origine: { genre: "carte" },
  etapes: {},
  ...plus,
});
const demande = (messageId: string) => ({ requestId: "q", messageId }) as Permission;

describe("suivre la recherche", () => {
  const plan = { comprise: "Q", pistes: { "Piste 1": "le prix" } };

  it("montre chaque agent, sa piste et où il en est", () => {
    const etapes = {
      d: { etat: "finie" as const, fois: 1, passages: [] },
      p: { etat: "finie" as const, fois: 1, passages: [{ debut: "", duree: 12 }] },
      p1: { etat: "en-cours" as const, fois: 1, passages: [{ debut: "", message: "m0" }, { debut: "", message: "m1" }] },
    };
    expect(etapesSuivies(recit({ etapes }), DEFINITION, false, plan, [demande("autre")])).toEqual([
      { nom: "Plan", detail: "", etat: "finie", dit: "12 s", demandes: [] },
      { nom: "Piste 1", detail: "le prix", etat: "en-cours", dit: "En cours", demandes: [] },
      { nom: "Synthèse", detail: "", etat: "a-venir", dit: "À venir", demandes: [] },
    ]);
    const [, piste] = etapesSuivies(recit({ etapes }), DEFINITION, false, plan, [demande("m1"), demande("m0")]);
    expect(piste).toMatchObject({ dit: "Attend ton accord", demandes: [{ messageId: "m1" }] });
  });

  it("dit une étape ratée et compte ses reprises", () => {
    const etapes = {
      p: { etat: "echouee" as const, fois: 2, passages: [{ debut: "", duree: 3, erreur: "Trop long" }] },
      p1: { etat: "finie" as const, fois: 1, passages: [{ debut: "" }] },
    };
    expect(etapesSuivies(recit({ etapes }), DEFINITION, false, plan, []).slice(0, 2)).toMatchObject([
      { etat: "echouee", detail: "Trop long", dit: "Échouée, 2 fois" },
      { etat: "finie", detail: "le prix", dit: "Finie" },
    ]);
  });

  it("une étape qui commence n'a encore aucun passage", () => {
    const etapes = { p: { etat: "en-cours" as const, fois: 0, passages: [] } };
    expect(etapesSuivies(recit({ etapes }), DEFINITION, false, plan, [demande("m")])[0]).toEqual({ nom: "Plan", detail: "", etat: "en-cours", dit: "En cours", demandes: [] });
    const finie = { p: { etat: "finie" as const, fois: 1, passages: [] } };
    expect(etapesSuivies(recit({ etapes: finie }), DEFINITION, false, plan, [])[0].dit).toBe("Finie");
  });

  it("ne montre que l'agent d'une recherche rapide", () => {
    expect(etapesSuivies(recit({}), DEFINITION, true, plan, []).map((e) => e.nom)).toEqual(["Réponse rapide"]);
    expect(etapesSuivies(recit({}), undefined, true, plan, [])).toEqual([]);
  });

  it("dit pourquoi elle s'est arrêtée", () => {
    expect(echecDe(recit({}))).toBeNull();
    expect(echecDe(recit({ etat: "reussie" }))).toBeNull();
    expect(echecDe(recit({ etat: "refusee", sortie: "Aucune piste" }))).toBe("Aucune piste");
    expect(echecDe(recit({ etat: "echouee", erreur: "Panne" }))).toBe("Panne");
    expect(echecDe(recit({ etat: "arretee" }))).toBe("La recherche est arrêtée.");
    expect(echecDe(recit({ etat: "interrompue" }))).toBe("Binome s'est arrêté pendant la recherche.");
  });

  it("lance le flux livré", () => {
    expect(FLUX_RECHERCHE).toBe(JSON.parse(lireDuDepot("crates/binome-flux/livres/recherche-approfondie.json").toString()).nom);
  });

  // La carte retrouve les agents du flux par le nom de leur étape.
  it("nomme les étapes comme le flux, dans chaque langue", () => {
    const lire = (chemin: string) => JSON.parse(lireDuDepot(chemin).toString()) as Record<string, string>;
    const [page, flux] = [lire("web/src/langues/en.json"), lire("crates/binome-flux/livres/en/recherche-approfondie.json")];
    expect(page["Réponse rapide"]).toBe(flux["Réponse rapide"]);
    for (const n of [1, 2, 3]) expect(page["Piste {n}"]!.replace("{n}", String(n))).toBe(flux[`Piste ${n}`]);
  });

  it("donne au flux la question et la carte à remplir", () => {
    expect(champFlux("c1", " Pourquoi ? ", false)).toEqual({ question: "Pourquoi ?", rapide: false, carte: "c1" });
  });
});
