// @vitest-environment node
import { describe, expect, it } from "vitest";

import { choisirLangue } from "../langues/langue";
import type { ElementJSON } from "../schema";
import {
  recu,
  type Demande,
  type Etat,
  type Recit,
  carteDe,
  dernieres,
  direDuree,
  direEtape,
  direEtat,
  direOrigine,
  enCours,
  enTexte,
  questions,
  recevoir,
} from "./recits";

const r = (id: string, debut: string, plus: Partial<Recit> = {}): Recit => ({
  id, flux: "f", nom: "F", etat: "reussie", debut, origine: { genre: "main" }, etapes: {}, ...plus,
});
const d = (etape: string, debut: string): Demande => ({ etape, titre: etape, genre: "saisie", texte: "?", champs: [], debut });
const ids = (l: Recit[]) => l.map((e) => e.id);

describe("les exécutions en direct", () => {
  it("la nouvelle version remplace l'ancienne, la plus récente en tête", () => {
    const l = [r("b", "2"), r("a", "1")];
    const apres = recevoir(l, { executions: [r("a", "1", { etat: "echouee" }), r("c", "3")], complet: false });
    expect(ids(apres)).toEqual(["c", "b", "a"]);
    expect(apres[2].etat).toBe("echouee");
    expect(ids(recevoir(l, { executions: [r("z", "1"), r("x", "1")], complet: true }))).toEqual(["x", "z"]);
  });

  it("ne garde que les deux cents dernières", () => {
    const l = Array.from({ length: 250 }, (_, i) => r(`${i}`, String(i).padStart(3, "0")));
    const apres = recevoir([], { executions: l, complet: true });
    expect([apres.length, apres[0].id]).toEqual([200, "249"]);
  });

  it("chaque flux a sa dernière", () => {
    expect(dernieres([r("c", "3", { flux: "g" }), r("b", "2"), r("a", "1")])).toMatchObject({ g: { id: "c" }, f: { id: "b" } });
  });
});

describe("dire où elle en est", () => {
  it("dit l'état, et d'abord qu'elle attend l'humain", () => {
    const etats: Etat[] = ["attente", "en-cours", "reussie", "refusee", "echouee", "arretee", "interrompue"];
    expect(etats.map((etat) => direEtat({ etat }))).toEqual(["Attend son tour", "En cours", "Réussi", "Refusé", "Échoué", "Arrêté", "Interrompu"]);
    expect(etats.filter((etat) => enCours({ etat }))).toEqual(["attente", "en-cours"]);
    expect(direEtat({ etat: "en-cours", demandes: [d("a", "1")] })).toBe("T'attend");
    expect(direEtat({ etat: "en-cours", demandes: [] })).toBe("En cours");
    expect(direEtat({ etat: "arretee", demandes: [d("a", "1")] })).toBe("Arrêté");
    const etapes = (etat: "pause" | "en-cours") => ({ a: { etat, fois: 1, passages: [] } });
    expect(direEtat({ etat: "en-cours", etapes: etapes("pause") })).toBe("T'attend");
    expect(direEtat({ etat: "en-cours", etapes: etapes("en-cours") })).toBe("En cours");
    expect(direEtat({ etat: "arretee", etapes: etapes("pause") })).toBe("Arrêté");
  });

  it("dit celui d'une étape", () => {
    const dire = (etat: string, fois = 1) => direEtape({ etat, fois, passages: [] } as never);
    expect(["en-cours", "pause", "humain", "finie", "echouee", "arretee"].map((e) => dire(e))).toEqual(["En cours", "Prête", "T'attend", "Finie", "Échouée", "Arrêtée"]);
    expect(dire("finie", 3)).toBe("Finie, 3 fois");
  });

  it("dit la durée", () => {
    expect([0, 0.449, 9.99, 10, 59.9, 60, 185, 3599, 3600, 7805].map(direDuree)).toEqual([
      "0 s", "0,4 s", "9,9 s", "10 s", "59 s", "1 min 00 s", "3 min 05 s", "59 min 59 s", "1 h 00 min", "2 h 10 min",
    ]);
  });

  it("dit ce qui l'a lancée", () => {
    const dire = (genre: string, nom?: string) => direOrigine({ genre, nom }, "Mon flux");
    const genres = ["main", "agent", "outil", "carte", "flux", "essai", "commande", "avant_push", "fin_de_tour", "minuteur", "evenement", "element", "fichier", "version_montree", "apres_commit", "appel_exterieur", "astre"];
    expect(genres.map((g) => dire(g))).toEqual([
      "à la main", "par un agent", "par un agent", "par la carte", "par le flux", "essai d'une étape", "par /mon-flux", "avant un envoi de code",
      "fin d'un tour", "par le minuteur", "événement", "changement de", "changement d'un fichier", "version montrée", "après le commit", "par un appel de l'extérieur", "astre",
    ]);
    expect(["agent", "outil", "carte", "flux", "fin_de_tour", "evenement", "element", "apres_commit", "version_montree"].map((g) => dire(g, "X"))).toEqual([
      "par X", "par X", "par la carte « X »", "par le flux « X »", "fin du tour de X", "événement « X »", "changement de « X »", "après le commit « X »", "version montrée par X",
    ]);
  });

  it("montre une valeur telle qu'on la lit", () => {
    expect([undefined, null, "é", 3, { a: 1 }].map(enTexte)).toEqual(["", "", "é", "3", '{\n  "a": 1\n}']);
  });
});

describe("les questions posées à l'humain", () => {
  it("viennent des seules exécutions en cours, la plus ancienne d'abord", () => {
    const l = [
      r("x", "1", { etat: "en-cours", demandes: [d("b", "5"), d("a", "3")] }),
      r("y", "2", { etat: "arretee", demandes: [d("c", "1")] }),
      r("z", "0", { etat: "en-cours" }),
    ];
    const q = questions(l);
    expect(q.map((e) => e.etape)).toEqual(["a", "b"]);
    expect(q[0]).toMatchObject({ execution: "x", flux: "f", nom: "F", texte: "?" });
  });

  it("retrouvent leur carte sur le canevas", () => {
    const e = (execution: string, etape: string) => ({ manifeste: { demandeFlux: { execution, etape } } }) as unknown as ElementJSON;
    const elements = { n: {} as ElementJSON, a: e("x", "1"), b: e("x", "2"), c: e("y", "2") };
    expect(carteDe({ execution: "x", etape: "2" }, elements)).toBe("b");
    expect(carteDe({ execution: "z", etape: "2" }, elements)).toBeNull();
  });
});

describe("ce qu'une étape a reçu", () => {
  it("sans ses réglages, et nu s'il ne reste qu'une chose", () => {
    expect(recu({ agent: "Zoé", neuf: true, champs: [], consigne: "Relis" })).toBe("Relis");
    expect(recu({ consigne: "Résume", texte: "Long", modele: "m", effort: "", harness: "h", serveur: "s", essais: 2, delai: 60 })).toEqual({ consigne: "Résume", texte: "Long" });
    expect(recu({ langage: "shell", code: "ls", dossier: "x" })).toBeUndefined();
    expect(recu({ declencheur: "main", sujet: "x" }, true)).toEqual({ sujet: "x" });
    expect(recu({ declencheur: "main" }, true)).toBeUndefined();
    expect(recu("texte")).toBe("texte");
    expect(recu([1])).toEqual([1]);
    expect(recu(null)).toBeUndefined();
    expect(recu(undefined)).toBeUndefined();
  });
});

it("dit chaque état, d'une exécution et d'une étape", () => {
  const etats: Etat[] = ["attente", "en-cours", "reussie", "refusee", "echouee", "arretee", "interrompue"];
  expect(etats.map((etat) => direEtat({ etat, demandes: [] }))).toEqual(["Attend son tour", "En cours", "Réussi", "Refusé", "Échoué", "Arrêté", "Interrompu"]);
  const etapes = ["en-cours", "humain", "finie", "echouee", "arretee"] as const;
  expect(etapes.map((etat) => direEtape({ etat, fois: 1 } as never))).toEqual(["En cours", "T'attend", "Finie", "Échouée", "Arrêtée"]);
});

it("ne dit reçu que ce qui n'est pas un réglage", () => {
  const reglages = ["agent", "neuf", "copie", "role", "serveur", "harness", "modele", "effort", "champs", "essais", "delai", "langage", "code", "crates", "dossier", "carte", "portee", "declencheur"];
  expect(recu(Object.fromEntries(reglages.map((c) => [c, 1])))).toBeUndefined();
});

it("un réglage seul n'est jamais ce qu'on a reçu, dix secondes se disent rond", () => {
  for (const c of ["carte", "portee", "declencheur"]) expect(recu({ [c]: 1 })).toBeUndefined();
  expect(direDuree(10)).toBe("10 s");
});

it("écrit les dixièmes à la façon de la région, et nomme l'origine en une phrase", () => {
  choisirLangue("en", { "par la carte « {nom} »": "by the card “{nom}”" });
  try {
    expect(direDuree(0.44)).toBe("0.4 s");
    expect(direOrigine({ genre: "carte", nom: "Météo" }, "x")).toBe("by the card “Météo”");
  } finally {
    choisirLangue("fr", {});
  }
});
