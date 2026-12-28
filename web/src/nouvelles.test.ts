import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  type Centre,
  type DuProjet,
  MAX_VUES,
  type Nouvelle,
  type Resume,
  arrivees,
  centre,
  debutDe,
  enBref,
  lireVisite,
  marquerVues,
  nonVues,
  noterGeste,
  periodes,
  relireCentre,
  relireVues,
} from "./nouvelles";

const n = (cle: string): Nouvelle => ({ cle, texte: `Texte ${cle}` });
const projet = (id: string, attentes: string[], echecs: string[] = []): DuProjet => ({
  id,
  nom: id.toUpperCase(),
  attentes: attentes.map(n),
  echecs: echecs.map(n),
});

beforeEach(() => (localStorage.clear(), relireVues()));

describe("ce qui est déjà vu", () => {
  it("se retient par projet, et une chose nouvelle se remarque", () => {
    const l = [projet("p", ["a"], ["b"]), projet("q", ["a"])];
    expect(nonVues(l)).toEqual(["p/a", "p/b", "q/a"]);
    marquerVues([l[0]]);
    expect(nonVues(l)).toEqual(["q/a"]);
    marquerVues(l);
    expect(JSON.parse(localStorage.getItem("binome.nouvelles-vues")!)).toEqual(["p/a", "p/b", "q/a"]);
    expect(nonVues([projet("p", ["a", "c"])])).toEqual(["p/c"]);
  });

  it("oublie les plus anciennes", () => {
    marquerVues([projet("p", Array.from({ length: MAX_VUES }, (_, i) => String(i)))]);
    expect(nonVues([projet("p", ["0"])])).toEqual([]);
    marquerVues([projet("p", ["de plus"])]);
    expect(nonVues([projet("p", ["0", "1", "de plus"])])).toEqual(["p/0"]);
  });

  it("se retrouve au démarrage, avec un centre encore jamais lu", async () => {
    localStorage.setItem("binome.nouvelles-vues", '["p/a"]');
    vi.resetModules();
    const neuf = await import("./nouvelles");
    expect(neuf.nonVues([projet("p", ["a", "b"])])).toEqual(["p/b"]);
    expect(neuf.centre()).toEqual({ projets: [], erreur: false, lu: false });
    expect(neuf.cible()).toBeNull();
  });

  it("ne réécrit que des clés lisibles", () => {
    localStorage.setItem("binome.nouvelles-vues", '["p/a", 3]');
    marquerVues([projet("p", ["b"])]);
    expect(JSON.parse(localStorage.getItem("binome.nouvelles-vues")!)).toEqual(["p/a", "p/b"]);
  });

  it("suit un autre onglet, et survit à un stockage abîmé", () => {
    localStorage.setItem("binome.nouvelles-vues", '["p/a", 3]');
    relireVues();
    expect(nonVues([projet("p", ["a", "b"])])).toEqual(["p/b"]);
    for (const abime of ["{", '{"a":1}']) {
      localStorage.setItem("binome.nouvelles-vues", abime);
      relireVues();
      expect(nonVues([projet("p", ["a"])])).toEqual(["p/a"]);
    }
  });
});

describe("le centre", () => {
  const avant = (lu: boolean, ...projets: DuProjet[]): Centre => ({ projets, erreur: false, lu });

  it("n'annonce que ce qui arrive dans un autre projet", () => {
    const apres = [projet("p", ["a", "b"]), projet("q", ["a"], ["c"])];
    const dites = (c: Centre, ouvert: string | null) => arrivees(c, apres, ouvert).map((x) => `${x.projet.id}/${x.nouvelle.cle}`);
    expect(dites(avant(false), null)).toEqual([]);
    expect(dites(avant(true), null)).toEqual(["p/a", "p/b", "q/a", "q/c"]);
    expect(dites(avant(true, projet("p", ["a"]), projet("q", [], ["c"])), null)).toEqual(["p/b", "q/a"]);
    expect(dites(avant(true), "p")).toEqual(["q/a", "q/c"]);
  });

  describe("prévient par le système", () => {
    const envoyees: { title: string; options: NotificationOptions }[] = [];
    class Fausse {
      static permission = "granted";
      constructor(title: string, options: NotificationOptions) {
        envoyees.push({ title, options });
      }
    }
    beforeEach(() => {
      envoyees.length = 0;
      vi.stubGlobal("Notification", Fausse);
      localStorage.setItem("binome.notifications", "1");
      vi.spyOn(document, "hasFocus").mockReturnValue(false);
    });
    afterEach(() => (vi.unstubAllGlobals(), vi.restoreAllMocks()));

    it("une fois par chose, avec l'adresse du projet, et garde la liste si le moteur se tait", async () => {
      await relireCentre(async () => [projet("p", ["a"])], () => null);
      expect(centre()).toEqual({ projets: [projet("p", ["a"])], erreur: false, lu: true });
      expect(envoyees).toEqual([]);
      await relireCentre(async () => [projet("p", ["a", "b"])], () => null);
      await relireCentre(async () => [projet("p", ["a", "b"])], () => null);
      await vi.waitFor(() => expect(envoyees).toHaveLength(1));
      expect(envoyees[0]).toEqual({ title: "P", options: { body: "Texte b", tag: "p/b", data: "/?projet=p" } });

      await relireCentre(() => Promise.reject(new Error("coupé")), () => null);
      expect(centre()).toEqual({ projets: [projet("p", ["a", "b"])], erreur: true, lu: true });

      vi.spyOn(document, "hasFocus").mockReturnValue(true);
      await relireCentre(async () => [projet("p", ["c"])], () => null);
      expect(centre().erreur).toBe(false);
      await new Promise((f) => setTimeout(f));
      expect(envoyees).toHaveLength(1);

      // La page a la main mais ne se voit pas : on prévient.
      vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
      await relireCentre(async () => [projet("p", ["d"])], () => null);
      await vi.waitFor(() => expect(envoyees).toHaveLength(2));
    });

    it("pour Binome lui-même, mène à l'accueil", async () => {
      await relireCentre(async () => [], () => null);
      await relireCentre(async () => [projet("binome", ["maj"])], () => null);
      await vi.waitFor(() => expect(envoyees).toHaveLength(1));
      expect(envoyees[0].options.data).toBe("/");
    });
  });
});

describe("l'absence", () => {
  const MIN = 60_000;
  it("se dit au premier geste après la durée réglée", () => {
    expect(noterGeste("p", 1000 * MIN, 30)).toBeNull();
    expect(lireVisite("p")).toEqual({ vu: 1000 * MIN, absence: undefined });
    expect(noterGeste("p", 1029 * MIN, 30)).toBeNull();
    expect(noterGeste("p", 1059 * MIN, 30)).toBe(1029 * MIN);
    // Dite une fois ; elle reste offerte dans la fenêtre.
    expect(noterGeste("p", 1060 * MIN, 30)).toBeNull();
    expect(lireVisite("p")).toEqual({ vu: 1060 * MIN, absence: 1029 * MIN });
    expect(noterGeste("q", 5000 * MIN, 30)).toBeNull();
  });

  it("ne se dit jamais si l'humain l'a voulu, mais se retient", () => {
    noterGeste("p", 1000 * MIN, 0);
    expect(noterGeste("p", 1001 * MIN - 1, 0)).toBeNull();
    expect(lireVisite("p")!.absence).toBeUndefined();
    expect(noterGeste("p", 2000 * MIN, 0)).toBeNull();
    expect(lireVisite("p")!.absence).toBe(1001 * MIN - 1);
  });

  it("survit à un stockage abîmé", () => {
    for (const abime of ["{", "3", '{"vu":"hier"}']) {
      localStorage.setItem("binome.visite:p", abime);
      expect(lireVisite("p")).toBeNull();
    }
    localStorage.setItem("binome.visite:p", '{"vu":3,"absence":"x"}');
    expect(lireVisite("p")).toEqual({ vu: 3, absence: undefined });
  });
});

describe("les mots", () => {
  const resume = (changements: number, attentes: number, echecs: number) =>
    ({
      changements: Array(changements).fill(n("c")),
      attentes: Array(attentes).fill(n("a")),
      echecs: Array(echecs).fill(n("e")),
    }) as unknown as Resume;

  it("disent en bref ce qu'il y a", () => {
    expect(enBref(resume(0, 0, 0))).toBeNull();
    expect(enBref(resume(1, 0, 0))).toBe("1 nouveauté");
    expect(enBref(resume(0, 1, 1))).toBe("1 chose t'attend, 1 échec");
    expect(enBref(resume(2, 3, 4))).toBe("2 nouveautés, 3 choses t'attendent, 4 échecs");
  });

  it("donnent les périodes et leur début", () => {
    const la = Date.parse("2026-03-31T12:00:00Z");
    const visite = { vu: la, absence: la - 5000 };
    expect(periodes(null).map((p) => p.valeur)).toEqual(["jour", "semaine", "mois", "tout"]);
    expect(periodes(visite)).toEqual([
      { valeur: "absence", libelle: "Depuis ma dernière absence" },
      { valeur: "jour", libelle: "Dernières 24 heures" },
      { valeur: "semaine", libelle: "7 derniers jours" },
      { valeur: "mois", libelle: "30 derniers jours" },
      { valeur: "tout", libelle: "Depuis le début" },
    ]);
    expect(debutDe("absence", visite, la)).toBe("2026-03-31T11:59:55.000Z");
    expect(debutDe("absence", null, la)).toBe("2026-03-30T12:00:00.000Z");
    expect(debutDe("jour", visite, la)).toBe("2026-03-30T12:00:00.000Z");
    expect(debutDe("semaine", null, la)).toBe("2026-03-24T12:00:00.000Z");
    expect(debutDe("mois", null, la)).toBe("2026-03-01T12:00:00.000Z");
    expect(debutDe("tout", visite, la)).toBeUndefined();
  });
});
