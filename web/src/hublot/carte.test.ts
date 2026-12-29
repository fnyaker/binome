import { afterEach, describe, expect, it, vi } from "vitest";

import {
  type EtatLien,
  FERME,
  REPRISE_MAX_MS,
  REPRISE_MS,
  avecCourante,
  direErreur,
  direMain,
  ecrireManifeste,
  ecrireTaille,
  estHublot,
  fautDirect,
  lireManifeste,
  lirePaquets,
  lireReglages,
  occupant,
  relierHublot,
  situation,
  urlHublot,
} from "./carte";
import en from "../langues/en.json";
import { choisirLangue, type Catalogue } from "../langues/langue";
import { ErreurHublot, type Transport } from "./flux";

const etat = (p: Partial<EtatLien> = {}): EtatLien => ({ ...FERME, ouvert: true, ...p });

describe("estHublot", () => {
  it("reconnaît un manifeste dont le back-end est un bureau", () => {
    expect(estHublot({ manifeste: { backend: { hublot: {} } } })).toBe(true);
    for (const manifeste of [undefined, null, {}, { backend: null }, { backend: {} }, { backend: { hublot: null } }, { backend: { hublot: true } }, { backend: { hublot: [] } }])
      expect(estHublot({ manifeste })).toBe(false);
  });
});

describe("les réglages de l'état", () => {
  const defaut = { taille: { largeur: 1280, hauteur: 800 }, qualite: { mode: "auto" }, direct: "demande" };
  it("absents ou mal faits, valent ceux par défaut", () => {
    for (const e of [undefined, null, {}, { taille: 12, qualite: 3, direct: "toujours" }, { taille: "grand", qualite: null, direct: null }])
      expect(lireReglages(e)).toEqual(defaut);
    expect(lireReglages({ qualite: { mode: "autre", images: 30, debit: 4000, nettete: 25 } }).qualite).toEqual({ mode: "auto" });
  });
  it("lit une taille, dans ses bornes seulement", () => {
    const taille = (t: string) => lireReglages({ taille: t }).taille;
    expect(taille("1920x1080")).toEqual({ largeur: 1920, hauteur: 1080 });
    expect(taille("320x240")).toEqual({ largeur: 320, hauteur: 240 });
    expect(taille("3840x2160")).toEqual({ largeur: 3840, hauteur: 2160 });
    for (const t of ["319x600", "3841x600", "800x239", "800x2161", "800x600x2", " 800x600", "800x", "800x600.5"]) expect(taille(t)).toEqual(defaut.taille);
  });
  it("lit une qualité à la main, dans ses bornes seulement", () => {
    const lue = (q: object) => lireReglages({ qualite: { mode: "manuelle", images: 30, debit: 4000, nettete: 25, ...q } }).qualite;
    expect(lue({ de: "trop" })).toEqual({ mode: "manuelle", images: 30, debit: 4000, nettete: 25 });
    for (const q of [{ images: 1 }, { images: 60 }, { debit: 0 }, { debit: 100 }, { debit: 50_000 }, { nettete: 10 }, { nettete: 45 }])
      expect(lue(q)).toMatchObject({ mode: "manuelle", ...q });
    for (const q of [{ images: 0 }, { images: 61 }, { images: "30" }, { images: 1.5 }, { debit: 99 }, { debit: -1 }, { debit: 50_001 }, { debit: null }, { nettete: 9 }, { nettete: 46 }, { nettete: undefined }])
      expect(lue(q)).toEqual({ mode: "auto" });
  });
  it("lit quand montrer le direct", () => {
    for (const direct of ["demande", "visible", "agent"]) expect(lireReglages({ direct }).direct).toBe(direct);
  });
  it("écrit une taille que le bureau accepte", () => {
    expect(ecrireTaille(1920, 1080)).toBe("1920x1080");
    expect(ecrireTaille(1367, 769)).toBe("1366x768");
    expect(ecrireTaille(1, 1)).toBe("320x240");
    expect(ecrireTaille(9999, 9999)).toBe("3840x2160");
    expect(ecrireTaille(800.9, 600.9)).toBe("800x600");
    expect(ecrireTaille(NaN, 600)).toBeNull();
    expect(ecrireTaille(800, NaN)).toBeNull();
  });
});

describe("les réglages du manifeste", () => {
  const defaut = { depart: "foot", paquets: [], veille: null, reseau: false, projet: "aucun", vie: "vue" };
  it("absents ou mal faits, valent ceux par défaut", () => {
    for (const m of [undefined, null, {}, { backend: 1 }, { backend: { hublot: 1 } }, { backend: { hublot: { depart: 3, paquets: "gimp" }, veille: "30", reseau: 1, projet: "tout", vie: 0 } }])
      expect(lireManifeste(m)).toEqual(defaut);
    for (const veille of [0, -1, 1.5]) expect(lireManifeste({ backend: { veille } }).veille).toBeNull();
    expect(lireManifeste({ backend: { hublot: { paquets: ["gimp", 3] } } }).paquets).toEqual(["gimp"]);
  });
  const manifeste = {
    backend: { hublot: { depart: "", paquets: ["gimp"], futur: 1 }, veille: 30, reseau: true, projet: "lire", vie: "ouverte", machine: "pc" },
    tunnels: { ecran: "complet" },
  };
  it("se lisent et se récrivent tels quels", () => {
    const r = { depart: "", paquets: ["gimp"], veille: 30, reseau: true, projet: "lire", vie: "ouverte" } as const;
    expect(lireManifeste(manifeste)).toEqual(r);
    expect(ecrireManifeste(manifeste, { ...r, paquets: [...r.paquets] })).toEqual(manifeste);
    for (const projet of ["aucun", "ecrire"]) expect(lireManifeste({ backend: { projet } }).projet).toBe(projet);
    expect(lireManifeste({ backend: { vie: "toujours", veille: 1 } })).toMatchObject({ vie: "toujours", veille: 1 });
  });
  it("par défaut, ne s'écrivent pas ; les autres clés restent", () => {
    const avant = JSON.stringify(manifeste);
    expect(ecrireManifeste(manifeste, lireManifeste({}))).toEqual({ backend: { hublot: { futur: 1 }, machine: "pc" }, tunnels: { ecran: "complet" } });
    expect(JSON.stringify(manifeste)).toBe(avant);
    expect(ecrireManifeste(undefined, lireManifeste({}))).toEqual({ backend: { hublot: {} } });
  });
  it("les paquets se tapent avec des espaces, des virgules ou des lignes", () => {
    expect(lirePaquets("  gimp, firefox-esr\nvlc gimp,, ")).toEqual(["gimp", "firefox-esr", "vlc"]);
    expect(lirePaquets("  ")).toEqual([]);
  });
});

it("une valeur hors des choix s'y ajoute", () => {
  const choix: [number, string][] = [[1, "un"], [2, "deux"]];
  expect(avecCourante(choix, 2, String)).toEqual(choix);
  expect(avecCourante(choix, 3, (v) => `${v} !`)).toEqual([...choix, [3, "3 !"]]);
});

describe("faut-il du direct", () => {
  const r = { direct: "demande", clic: null, visible: true, agent: false, main: false } as const;
  it("à la demande : quand l'humain le lance", () => {
    expect(fautDirect(r)).toBe(false);
    expect(fautDirect({ ...r, agent: true })).toBe(false);
    expect(fautDirect({ ...r, clic: true })).toBe(true);
  });
  it("dès que la carte se voit, sauf s'il l'arrête", () => {
    expect(fautDirect({ ...r, direct: "visible" })).toBe(true);
    expect(fautDirect({ ...r, direct: "visible", clic: false })).toBe(false);
  });
  it("quand un agent s'en sert", () => {
    expect(fautDirect({ ...r, direct: "agent" })).toBe(false);
    expect(fautDirect({ ...r, direct: "agent", agent: true })).toBe(true);
    expect(fautDirect({ ...r, direct: "agent", clic: true })).toBe(true);
    expect(fautDirect({ ...r, direct: "agent", agent: true, clic: false })).toBe(false);
  });
  it("jamais pour une carte qu'on ne voit pas, sauf si on y a la main", () => {
    expect(fautDirect({ ...r, direct: "visible", visible: false })).toBe(false);
    expect(fautDirect({ ...r, clic: true, visible: false })).toBe(false);
    expect(fautDirect({ ...r, main: true, visible: false, clic: false })).toBe(true);
  });
});

describe("qui s'en sert", () => {
  const nom = (id: string) => (id === "a1" ? "Nova" : "Un agent");
  it("nomme celui qui a la main, sinon l'agent qui vient d'agir", () => {
    expect(direMain(etat(), nom)).toBeNull();
    expect(direMain(etat({ main: { sorte: "humain", nom: "Ada", moi: true } }), nom)).toBe("Tu as la main");
    expect(direMain(etat({ main: { sorte: "humain", nom: "Ada", moi: false } }), nom)).toBe("Ada a la main");
    expect(direMain(etat({ main: { sorte: "agent", id: "a1" }, agent: "a1" }), nom)).toBe("Nova a la main");
    expect(direMain(etat({ agent: "a1" }), nom)).toBe("Nova s'en sert");
    expect(direMain(etat({ main: { sorte: "agent", id: "a1@f2" } }), nom)).toBe("Nova a la main");
    expect(direMain(etat({ agent: "a1@f2" }), nom)).toBe("Nova s'en sert");
  });
  it("dit quel agent s'en sert", () => {
    expect(occupant(etat())).toBeNull();
    expect(occupant(etat({ agent: "a2" }))).toBe("a2");
    expect(occupant(etat({ main: { sorte: "agent", id: "a1" }, agent: null }))).toBe("a1");
    expect(occupant(etat({ main: { sorte: "humain", nom: "Ada", moi: true } }))).toBeNull();
  });
});

describe("pourquoi le bureau ne se montre pas", () => {
  it("rien à dire quand il est ouvert", () => {
    expect(situation(true, { phase: "echec" })).toBeNull();
  });
  it("éteint, il se rallume", () => {
    expect(situation(false, { phase: "arrete" })).toEqual({ titre: "Le bureau est éteint.", bouton: { libelle: "Rallumer", geste: "vue" } });
    expect(situation(false, { phase: "arrete", raison: "" })?.bouton?.geste).toBe("vue");
    // Un signe de la page ne rallume pas ce que l'humain a arrêté.
    expect(situation(false, { phase: "arrete", raison: "à la main" })).toEqual({
      titre: "Le bureau est éteint.",
      detail: "À la main.",
      bouton: { libelle: "Rallumer", geste: "relancer" },
    });
  });
  it("dit ce qui se passe, et sa raison", () => {
    expect(situation(false, null)).toEqual({ titre: "Un instant…" });
    expect(situation(false, { phase: "marche" })).toEqual({ titre: "Le bureau s'ouvre…" });
    expect(situation(false, { phase: "preparation", raison: "l'image se prépare…" })).toEqual({ titre: "Le bureau s'allume…", detail: "L'image se prépare…" });
    expect(situation(false, { phase: "accord", raison: "x" })).toEqual({
      titre: "Ce bureau attend ton accord.",
      detail: "La demande t'attend dans la conversation.",
    });
    expect(situation(false, { phase: "echec", raison: "Podman manque." })).toEqual({
      titre: "Le bureau n'a pas pu s'allumer.",
      detail: "Podman manque.",
      bouton: { libelle: "Réessayer", geste: "relancer" },
    });
    expect(situation(false, { phase: "refuse" })).toEqual({
      titre: "Tu as refusé ce que ce bureau demande.",
      bouton: { libelle: "Redemander", geste: "relancer" },
    });
  });
});

it("chaque erreur a sa phrase", () => {
  expect(direErreur(new ErreurHublot("decodage"))).toBe("Ce navigateur ne sait pas lire l'image du bureau.");
  expect(direErreur(new ErreurHublot("toile"))).toBe("Ce navigateur n'arrive pas à dessiner l'image du bureau.");
  expect(direErreur(new ErreurHublot("ferme"))).toBe("Le bureau s'est fermé avant de répondre.");
  expect(direErreur(new ErreurHublot("bureau"))).toBe("Le bureau a refusé.");
  // Les refus écrits par le moteur et le bureau se traduisent ici.
  choisirLangue("en", en as Catalogue);
  expect(direErreur(new ErreurHublot("bureau", "Prends d'abord la main."))).toContain(" : Take control first.");
  expect(direErreur(new ErreurHublot("bureau", "Autre chose."))).toContain(" : Autre chose.");
  choisirLangue("fr", {});
  expect(direErreur(new ErreurHublot("bureau", "zone vide"))).toBe("Le bureau a refusé : zone vide");
  expect(direErreur({ code: "decodage" })).toBe("Ce navigateur ne sait pas lire l'image du bureau.");
  expect(direErreur(new Error("autre"))).toBe("L'image du bureau n'a pas pu s'afficher.");
  expect(direErreur(null)).toBe("L'image du bureau n'a pas pu s'afficher.");
});

it("l'adresse nomme le projet et la carte", () => {
  expect(urlHublot("p 1", "c/2", { protocol: "https:", host: "binome.test" })).toMatch(/^wss:\/\/binome\.test\/ws\/hublot\/p%201\/c%2F2\?token=/);
});

class Prise {
  static toutes: Prise[] = [];
  binaryType = "";
  envoyes: unknown[] = [];
  fermee = false;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(readonly url: string) {
    Prise.toutes.push(this);
  }
  send(o: unknown) {
    this.envoyes.push(o);
  }
  close() {
    this.fermee = true;
    this.onclose?.();
  }
  dire(m: unknown) {
    this.onmessage!({ data: JSON.stringify(m) });
  }
}

describe("la liaison avec le moteur", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    Prise.toutes = [];
  });
  const relier = () => {
    vi.useFakeTimers();
    vi.stubGlobal("WebSocket", Prise);
    const recu: unknown[] = [];
    const transports: (Transport | null)[] = [];
    const lien = relierHublot("ws://x", {
      etat: (e) => recu.push(["etat", e]),
      transport: (t) => {
        recu.push(["transport", t !== null]);
        transports.push(t);
      },
      erreur: (t) => recu.push(["erreur", t]),
      liee: (l) => recu.push(["liee", l]),
    });
    return { recu, transports, lien, prise: () => Prise.toutes.at(-1)! };
  };
  const dit = (p: Partial<EtatLien> = {}) => ({ type: "etat", ...etat(p) });
  const octets = (...o: number[]) => Uint8Array.from(o);

  it("dit l'état et les erreurs, ignore le reste", () => {
    const { recu, prise } = relier();
    expect([prise().url, prise().binaryType]).toEqual(["ws://x", "arraybuffer"]);
    prise().dire(dit({ ouvert: false }));
    prise().dire({ type: "erreur", texte: "non" });
    prise().dire({ type: "autre" });
    prise().dire(null);
    prise().onmessage!({ data: "pas du JSON" });
    prise().onmessage!({ data: octets(1).buffer });
    expect(recu).toEqual([["liee", true], ["etat", { ouvert: false, main: null, attend: false, agent: null }], ["erreur", "non"]]);
  });

  it("donne un transport neuf à chaque ouverture du bureau", () => {
    const { recu, transports, prise } = relier();
    prise().dire(dit());
    const [un] = transports;
    const messages = vi.fn();
    const fermeture = vi.fn();
    Object.assign(un!, { surMessage: messages, surFermeture: fermeture });
    prise().onmessage!({ data: octets(1, 2).buffer });
    expect(messages).toHaveBeenCalledWith(octets(1, 2));
    un!.envoyer(octets(16));
    expect(prise().envoyes).toEqual([octets(16)]);
    // Le même bureau : le même transport.
    prise().dire(dit({ attend: true }));
    expect(transports).toHaveLength(1);

    prise().dire(dit({ ouvert: false }));
    expect(fermeture).toHaveBeenCalledOnce();
    un!.envoyer(octets(17));
    expect(prise().envoyes).toHaveLength(1);
    prise().dire(dit({ ouvert: false }));
    expect(transports).toEqual([un, null]);

    prise().dire(dit());
    expect(transports[2]).not.toBe(un);
    un!.envoyer(octets(18));
    expect(prise().envoyes).toHaveLength(1);
    expect(recu.slice(0, 4)).toEqual([["liee", true], ["etat", etat()], ["transport", true], ["etat", etat({ attend: true })]]);
  });

  it("un transport que personne n'écoute encore ne gêne pas", () => {
    const { transports, prise } = relier();
    prise().dire(dit());
    prise().onmessage!({ data: octets(1).buffer });
    prise().dire(dit({ ouvert: false }));
    expect(transports).toHaveLength(2);
  });

  it("prend et rend la main, une fois reliée", () => {
    const { lien, prise } = relier();
    lien.main(true, "Ada");
    expect(prise().envoyes).toEqual([]);
    prise().dire(dit());
    lien.main(true, "Ada");
    lien.main(false, "Ada");
    expect(prise().envoyes).toEqual(['{"type":"main","prendre":true,"nom":"Ada"}', '{"type":"main","prendre":false,"nom":"Ada"}']);
    prise().close();
    lien.main(true, "Ada");
    expect(prise().envoyes).toHaveLength(2);
  });

  it("coupée, dit tout fermé et se relie, de moins en moins vite", () => {
    const { recu, transports, prise } = relier();
    prise().dire(dit());
    const fermeture = vi.fn();
    transports[0]!.surFermeture = fermeture;
    recu.length = 0;
    prise().close();
    expect(fermeture).toHaveBeenCalledOnce();
    expect(recu).toEqual([["transport", false], ["liee", false], ["etat", { ouvert: false, main: null, attend: false, agent: null }]]);
    for (let n = 1, delai = REPRISE_MS; n < 8; n++, delai = Math.min(2 * delai, REPRISE_MAX_MS)) {
      vi.advanceTimersByTime(delai - 1);
      expect(Prise.toutes).toHaveLength(n);
      vi.advanceTimersByTime(1);
      expect(Prise.toutes).toHaveLength(n + 1);
      if (n < 7) prise().close();
    }
    // Reliée pour de bon, la prochaine coupure repart de la première attente.
    prise().dire(dit({ ouvert: false }));
    prise().close();
    vi.advanceTimersByTime(REPRISE_MS);
    expect(Prise.toutes).toHaveLength(9);
  });

  it("fermée par la carte, elle ne revient pas", () => {
    const { lien, recu, prise } = relier();
    prise().dire(dit());
    recu.length = 0;
    lien.fermer();
    expect(prise().fermee).toBe(true);
    expect(recu).toEqual([["transport", false]]);
    vi.advanceTimersByTime(60_000);
    expect(Prise.toutes).toHaveLength(1);
  });

  it("fermée pendant l'attente, elle ne revient pas non plus", () => {
    const { lien, prise } = relier();
    prise().close();
    lien.fermer();
    vi.advanceTimersByTime(60_000);
    expect(Prise.toutes).toHaveLength(1);
  });
});
