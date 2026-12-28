import { afterEach, describe, expect, it, vi } from "vitest";

import {
  type ElementPasse,
  type Moment,
  type PageMoments,
  VITESSES,
  arrives,
  aJour,
  creerSuiveur,
  iconePassee,
  marques,
  phraseVue,
  prolonger,
  remonter,
  reunir,
  tempsApi,
} from "./temps";

const moment = (id: number, auteurId = "a", resume = ""): Moment => ({ id, quand: "", auteurId, auteur: "", sorte: "human", resume, elements: [] });
const element = (marque: ElementPasse["marque"]) => ({ marque }) as ElementPasse;
const ids = (l: Moment[]) => l.map((m) => m.id);

afterEach(() => vi.unstubAllGlobals());

describe("les routes", () => {
  it("la page, la vue et la reprise, avec le nom de qui reprend", async () => {
    const fetch = vi.fn((..._: unknown[]) => Promise.resolve(new Response("{}")));
    vi.stubGlobal("fetch", fetch);
    const api = tempsApi("P");
    await api.page("c 1");
    await api.page("c", 7);
    await api.page("c", undefined, "12");
    await api.vue(3, "c");
    await api.reprendre(3, "c");
    expect(fetch.mock.calls.map((c) => c[0])).toEqual([
      "/api/projects/P/moments?canevas=c+1",
      "/api/projects/P/moments?canevas=c&avant=7",
      "/api/projects/P/moments?canevas=c&pair=12",
      "/api/projects/P/moments/3?canevas=c",
      "/api/projects/P/moments/3/reprendre",
    ]);
    const faits = fetch.mock.calls.map((c) => c[1] as RequestInit);
    expect(faits.map((o) => o.method)).toEqual(["GET", "GET", "GET", "GET", "POST"]);
    expect(JSON.parse(faits[4].body as string)).toEqual({ canevas: "c", nom: "Humain" });
  });
});

describe("les moments", () => {
  const page = (moments: Moment[], avant: number | null): PageMoments => ({ moments, avant, perdus: false });

  it("remonter passe les pages vides, cinq au plus", async () => {
    const lire = vi.fn().mockResolvedValueOnce(page([], 9)).mockResolvedValueOnce(page([moment(4)], 3));
    expect(ids((await remonter(lire, 20)).moments)).toEqual([4]);
    expect(lire.mock.calls).toEqual([[20], [9]]);
    const vide = vi.fn().mockResolvedValue(page([], 9));
    expect((await remonter(vide)).avant).toBe(9);
    expect(vide).toHaveBeenCalledTimes(5);
    const bout = vi.fn().mockResolvedValue(page([], null));
    await remonter(bout);
    expect(bout).toHaveBeenCalledOnce();
  });

  describe("aJour", () => {
    const recus = (n: number): PageMoments => ({ ...page([], null), recus: n });

    it("attend que le moteur ait reçu ce qu'on vient d'écrire", async () => {
      const lire = vi.fn().mockResolvedValueOnce(recus(3)).mockResolvedValueOnce(recus(4)).mockResolvedValueOnce(recus(5));
      const pause = vi.fn(() => Promise.resolve());
      expect(await aJour(lire, () => 5, pause)).toEqual(recus(5));
      expect(pause).toHaveBeenCalledTimes(2);
    });

    it("ne relit rien quand tout est déjà là", async () => {
      const lire = vi.fn().mockResolvedValue(recus(6));
      const pause = vi.fn(() => Promise.resolve());
      await aJour(lire, () => 5, pause);
      await aJour(vi.fn().mockResolvedValue(recus(0)), () => 0, pause);
      // Un moteur qui ne le dit pas.
      await aJour(vi.fn().mockResolvedValue(page([], null)), () => 5, pause);
      expect(lire).toHaveBeenCalledOnce();
      expect(pause).not.toHaveBeenCalled();
    });

    it("hors ligne, montre ce qu'il y a plutôt que d'attendre sans fin", async () => {
      const lire = vi.fn().mockResolvedValue(recus(1));
      const pause = vi.fn(() => Promise.resolve());
      expect(await aJour(lire, () => 2, pause)).toEqual(recus(1));
      expect(lire).toHaveBeenCalledTimes(20);
      expect(pause).toHaveBeenCalledTimes(19);
    });

    it("laisse au geste le temps d'arriver entre deux demandes", async () => {
      vi.useFakeTimers();
      try {
        const lire = vi.fn().mockResolvedValueOnce(recus(1)).mockResolvedValue(recus(2));
        const lu = aJour(lire, () => 2);
        await vi.advanceTimersByTimeAsync(149);
        expect(lire).toHaveBeenCalledOnce();
        await vi.advanceTimersByTimeAsync(1);
        expect(await lu).toEqual(recus(2));
      } finally {
        vi.useRealTimers();
      }
    });
  });

  it("un moment qui continue remplace le dernier connu, les autres restent", () => {
    const connus = [moment(1), moment(2), moment(3)];
    const suite = { ...moment(3), quand: "plus tard" };
    expect(prolonger(connus, [suite, moment(5)])).toEqual([connus[0], connus[1], suite]);
    // Rien de neuf : la même liste.
    expect(prolonger(connus, [moment(3), moment(5)])).toBe(connus);
    expect(prolonger(connus, [moment(5)])).toBe(connus);
    expect(prolonger([], [moment(5)])).toEqual([]);
    const ancien = { ...moment(1), quand: "plus tard" };
    expect(prolonger(connus, [ancien, moment(3)])).toBe(connus);
  });

  it("compte ce qui est arrivé depuis, et le réunit sans doublon", () => {
    const connus = [moment(1), moment(3), moment(5)];
    expect(arrives(connus, [moment(5), moment(6), moment(8)])).toBe(2);
    expect(arrives([], [moment(1)])).toBe(1);
    expect(arrives(connus, [moment(5)])).toBe(0);
    const lus = [moment(3, "a", "suite"), moment(5), moment(8)];
    expect(reunir(connus, lus)).toEqual([moment(1), ...lus]);
    expect(reunir(connus, [])).toBe(connus);
  });

  it("une marque par moment, un tracé par auteur", () => {
    expect(marques([moment(1, "a"), moment(2, "b"), moment(3, "a")])).toEqual([
      { auteurId: "a", trace: "M0 0V1M2 0V1" },
      { auteurId: "b", trace: "M1 0V1" },
    ]);
  });

  it("trois vitesses, du simple au quadruple", () => {
    expect(VITESSES.map((v) => VITESSES[0].ms / v.ms)).toEqual([1, 2, 4]);
  });
});

describe("dire ce qu'on voit", () => {
  const vue = (elements: ElementPasse[], reste = 0, canevas: string | null = "C") => ({ canevas, elements, reste });

  it("ce qui change, accordé ; rien si rien ne change", () => {
    expect(phraseVue(vue([element("neuf"), element("neuf"), element("change"), element("parti"), element(null)]))).toBe("2 ajoutés · 1 changé · 1 parti");
    expect(phraseVue(vue([element(null)]))).toBe("");
    expect(phraseVue(vue([element("change"), element("change"), element("parti"), element("parti")]))).toBe("2 changés · 2 partis");
    expect(phraseVue(vue([element(null)], 3))).toBe("3 éléments de plus, non montrés");
    expect(phraseVue(vue([element("neuf")], 1))).toBe("1 ajouté · 1 élément de plus, non montré");
  });

  it("un canevas vide, ou qui n'existait pas", () => {
    expect(phraseVue(vue([]))).toBe("Le canevas était vide.");
    expect(phraseVue(vue([], 0, null))).toBe("Ce canevas n'existait pas encore.");
  });

  it("l'icône dit ce que c'était", () => {
    expect(iconePassee({ genre: "portal", modele: null })).toBe("sousCanevas");
    expect(iconePassee({ genre: "note", modele: null })).toBe("note");
    expect(iconePassee({ genre: "carte", modele: null })).toBe("carte");
    expect(iconePassee({ genre: "carte", modele: "kanban" })).toBe("colonnes");
    expect(iconePassee({ genre: "carte", modele: "croquis" })).toBe("crayon");
    expect(iconePassee({ genre: "cadre", modele: null })).toBe("cadre");
  });
});

describe("suivre la barre", () => {
  /** Des réponses qui attendent qu'on les donne. */
  const banc = () => {
    const attente = new Map<number, { ok: (v: string) => void; non: (e: Error) => void }>();
    const lire = vi.fn((id: number) => new Promise<string>((ok, non) => attente.set(id, { ok, non })));
    const montrer = vi.fn();
    const echec = vi.fn();
    const s = creerSuiveur({ lire, montrer, echec });
    const rendre = async (id: number) => {
      attente.get(id)!.ok(`v${id}`);
      await new Promise((r) => setTimeout(r));
    };
    const rater = async (id: number) => {
      attente.get(id)!.non(new Error("perdu"));
      await new Promise((r) => setTimeout(r));
    };
    return { s, lire, montrer, echec, rendre, rater, demandes: () => lire.mock.calls.map((c) => c[0]) };
  };

  it("une demande à la fois : après elle, le dernier voulu seulement", async () => {
    const b = banc();
    for (const id of [1, 2, 3, 4]) b.s.aller(id);
    expect(b.demandes()).toEqual([1]);
    await b.rendre(1);
    expect(b.demandes()).toEqual([1, 4]);
    await b.rendre(4);
    expect(b.montrer.mock.calls).toEqual([[1, "v1"], [4, "v4"]]);
    expect(b.demandes()).toEqual([1, 4]);
  });

  it("un moment déjà lu se montre aussitôt, sauf s'il a changé", async () => {
    const b = banc();
    b.s.aller(1);
    await b.rendre(1);
    b.s.aller(1);
    expect(b.montrer).toHaveBeenCalledTimes(2);
    b.s.oublier(1);
    b.s.aller(1);
    expect(b.demandes()).toEqual([1, 1]);
  });

  it("un moment oublié pendant qu'il se lit se relit, et seul le neuf se montre", async () => {
    const b = banc();
    b.s.aller(1);
    b.s.oublier(1);
    b.s.aller(1);
    await b.rendre(1);
    expect(b.montrer).not.toHaveBeenCalled();
    expect(b.demandes()).toEqual([1, 1]);
    await b.rendre(1);
    expect(b.montrer.mock.calls).toEqual([[1, "v1"]]);
    expect(b.demandes()).toEqual([1, 1]);
    // En oublier un autre ne change rien à celui qui se lit.
    b.s.aller(2);
    b.s.oublier(1);
    await b.rendre(2);
    expect(b.montrer.mock.calls.at(-1)).toEqual([2, "v2"]);
    expect(b.demandes()).toEqual([1, 1, 2]);
  });

  it("une réponse en retard ne recouvre pas celle qu'on regarde", async () => {
    const b = banc();
    b.s.aller(1);
    await b.rendre(1);
    b.s.aller(2);
    b.s.aller(1);
    await b.rendre(2);
    expect(b.montrer.mock.calls.at(-1)).toEqual([1, "v1"]);
    expect(b.demandes()).toEqual([1, 2]);
  });

  it("un échec se dit s'il compte encore, et la suite repart", async () => {
    const b = banc();
    b.s.aller(1);
    b.s.aller(2);
    await b.rater(1);
    expect(b.echec).not.toHaveBeenCalled();
    await b.rater(2);
    expect(b.echec.mock.calls).toEqual([[2, new Error("perdu")]]);
    b.s.aller(3);
    await b.rendre(3);
    expect(b.montrer.mock.calls).toEqual([[3, "v3"]]);
  });

  it("arrêté, il ne montre plus rien et ne demande plus rien", async () => {
    const b = banc();
    b.s.aller(1);
    b.s.aller(2);
    b.s.arreter();
    await b.rendre(1);
    expect(b.montrer).not.toHaveBeenCalled();
    expect(b.demandes()).toEqual([1]);
  });

  it("garde les soixante derniers", async () => {
    const b = banc();
    for (let id = 1; id <= 61; id++) {
      b.s.aller(id);
      await b.rendre(id);
    }
    b.s.aller(2);
    expect(b.lire).toHaveBeenCalledTimes(61);
    b.s.aller(1);
    expect(b.lire).toHaveBeenCalledTimes(62);
  });
});
