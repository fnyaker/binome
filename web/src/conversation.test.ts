import { beforeEach, describe, expect, it } from "vitest";

import type { ChatMessage } from "./chat";
import {
  DEPART,
  type Vu,
  adresse,
  appliquer,
  condenseurs,
  delai,
  dictee,
  enCours,
  fermeture,
  libelle,
  mots,
  phrases,
  premierMot,
  remettre,
  secondes,
} from "./conversation";

const etat = (e: object) => ({ type: "etat", parle: false, transcrit: false, etape: "ecoute", delai: null, brut: "", texte: null, ...e });
const suivre = (...evenements: object[]) => evenements.reduce<Vu>((v, e) => appliquer(v, e as never), DEPART);

describe("ce que montre la conversation", () => {
  it("suit le moteur", () => {
    expect(libelle(DEPART)).toBe("Ouverture du micro…");
    const pret = suivre({ type: "pret", pause: 1000, delai: 800, avis: null });
    expect(libelle(pret)).toBe("J'écoute.");
    expect(pret.avis).toBeNull();
    const dit = (e: object) => libelle(appliquer(pret, etat(e) as never));
    expect(dit({ brut: "a" })).toBe("J'écoute la suite…");
    expect(dit({ parle: true, transcrit: true })).toBe("Tu parles…");
    expect(dit({ transcrit: true, etape: "retenue" })).toBe("Je transcris…");
    expect(dit({ etape: "retenue", brut: "a" })).toBe("J'attends la suite, prends ton temps.");
    expect(dit({ etape: "depart", brut: "a" })).toBe("Je condense…");
    expect(dit({ etape: "depart", brut: "a", texte: "b", delai: 800 })).toBe("Ça part…");
  });

  it("s'annule ou s'envoie dès la première phrase, même pas encore transcrite", () => {
    const pret = suivre({ type: "pret", avis: null });
    const dit = (e: object) => enCours(appliquer(pret, etat(e) as never));
    expect(enCours(pret)).toBe(false);
    expect(dit({ brut: "a" })).toBe(true);
    expect(dit({ parle: true })).toBe(true);
    expect(dit({ transcrit: true })).toBe(true);
  });

  it("garde le texte, exact ou condensé", () => {
    const v = suivre({ type: "pret", avis: "absent" }, etat({ brut: "euh oui", texte: "oui", etape: "depart", delai: 500 }));
    expect([v.brut, v.texte, v.delai, v.avis]).toEqual(["euh oui", "oui", 500, "absent"]);
  });

  it("dit ce qu'est devenue chaque demande", () => {
    const etapes = { transcrite: 400, finie: 1000, condensee: null, envoyee: 1800 };
    const envoyee = suivre({ type: "avis", texte: "x" }, { type: "envoyee", message: "m1", texte: "oui", etapes });
    expect(envoyee.avis).toBeNull();
    expect(envoyee.derniere).toEqual({ message: "m1", etapes });
    expect(envoyee.fait).toBeNull();
    const notee = appliquer(envoyee, { type: "notee", message: "c", texte: "un mode zen", etapes });
    expect(notee.fait).toBe("Noté dans la carte Idées : « un mode zen »");
    expect(notee.derniere).toBeNull();
    expect(appliquer(notee, { type: "arret" }).fait).toBe("Agents arrêtés.");
    expect(appliquer(notee, etat({}) as never).fait).toBe("Noté dans la carte Idées : « un mode zen »");
    expect(appliquer(notee, etat({ brut: "suite" }) as never).fait).toBeNull();
    const ennui = appliquer(notee, { type: "avis", texte: "raté" });
    expect([ennui.avis, ennui.finie]).toEqual(["raté", false]);
  });

  it("s'arrête sur une erreur, ou quand tout est parti", () => {
    const e = suivre({ type: "pret", avis: null }, { type: "erreur", texte: "aucun modèle" });
    expect([e.finie, e.avis]).toEqual([true, "aucun modèle"]);
    expect(suivre({ type: "fini" }).finie).toBe(true);
    expect([DEPART.finie, DEPART.etape]).toEqual([false, "ecoute"]);
  });
});

describe("ce qui n'est pas parti quand la conversation se ferme", () => {
  const COUPEE = "La connexion avec Binome s'est coupée.";
  const RESTE = "Ta demande n'est pas partie : elle est dans le champ, relis-la avant de l'envoyer.";
  const PERDUE = "Ta dernière phrase n'était pas transcrite : redis-la.";
  const pret = suivre({ type: "pret", avis: null });
  const vu = (e: object) => appliquer(pret, etat(e) as never);

  it("revient, exact, avec un avis", () => {
    expect(fermeture(pret, true)).toEqual({ texte: "", avis: COUPEE });
    expect(fermeture(vu({ brut: "euh oui", texte: "oui", etape: "depart" }), true)).toEqual({ texte: "euh oui", avis: `${COUPEE} ${RESTE}` });
    expect(fermeture(vu({ parle: true }), true)).toEqual({ texte: "", avis: `${COUPEE} ${PERDUE}` });
    expect(fermeture(vu({ brut: "a", transcrit: true }), true)).toEqual({ texte: "a", avis: `${COUPEE} ${RESTE} ${PERDUE}` });
  });

  it("revient aussi quand le moteur finit sans l'envoyer", () => {
    expect(fermeture(pret, false)).toEqual({ texte: "", avis: null });
    expect(fermeture(vu({ brut: "a" }), false)).toEqual({ texte: "a", avis: RESTE });
    const manque = appliquer(vu({ brut: "a", etape: "retenue" }), { type: "avis", texte: "Raté." });
    expect(fermeture(manque, false)).toEqual({ texte: "a", avis: `Raté. ${RESTE}` });
  });

  it("ne revient pas s'il vient de partir", () => {
    const etapes = { transcrite: 1, finie: 2, condensee: null, envoyee: 3 };
    for (const type of ["envoyee", "notee"] as const) {
      const v = appliquer(vu({ brut: "a", texte: "a", etape: "depart" }), { type, message: "m", texte: "a", etapes });
      expect([v.texte, fermeture(v, true).texte]).toEqual([null, ""]);
    }
  });

  it("s'ajoute au champ sans rien écraser", () => {
    expect(remettre("", "dit")).toBe("dit");
    expect(remettre("déjà écrit", "dit")).toBe("déjà écrit dit");
    expect(remettre("déjà écrit\n", "dit")).toBe("déjà écrit\ndit");
  });
});

describe("les délais", () => {
  it("s'écrivent en secondes", () => {
    expect(secondes(1849)).toBe("1,8 s");
    expect(secondes(0)).toBe("0,0 s");
  });
  it("vont de la fin de la phrase au premier mot, étape par étape", () => {
    const etapes = { transcrite: 400, finie: 1000, condensee: 1500, envoyee: 1800 };
    expect(delai(etapes, null)).toBe("Envoyée 1,8 s après ta phrase (transcrite 0,4 s, pause 1,0 s, condensée 1,5 s).");
    expect(delai({ ...etapes, condensee: null }, 700)).toBe(
      "Premier mot 2,5 s après ta phrase (transcrite 0,4 s, pause 1,0 s, envoyée 1,8 s).",
    );
    expect(delai(etapes, 0)).toContain("Premier mot 1,8 s");
  });
  const m = (id: string, authorKind: string, text: string, channel = "fil") => ({ id, authorKind, text, channel }) as ChatMessage;
  it("le premier mot est celui d'un agent, après la demande, dans son canal", () => {
    const avant = [m("m0", "agent", "avant"), m("m1", "human", "oui")];
    expect(premierMot(avant, "m1")).toBe(false);
    expect(premierMot([...avant, m("m2", "agent", ""), m("m3", "system", "x"), m("m4", "agent", "y", "autre")], "m1")).toBe(false);
    expect(premierMot([...avant, m("m2", "agent", "D'accord")], "m1")).toBe(true);
    expect(premierMot([m("m1", "human", "oui"), m("m2", "agent", "D'accord")], "m1")).toBe(true);
    expect(premierMot([m("m0", "human", "a"), m("m1", "agent", "b"), m("m2", "human", "c")], "m2")).toBe(false);
    expect(premierMot([m("m1", "human", "a"), m("m2", "agent", "b")], "inconnu")).toBe(false);
  });
});

describe("le reste", () => {
  beforeEach(() => sessionStorage.setItem("binome.token", "jeton"));
  it("l'adresse suit celle de la page", () => {
    expect(adresse("p1", { protocol: "http:", host: "h:1" })).toBe("ws://h:1/ws/voix/p1?token=jeton");
    expect(adresse("p1", { protocol: "https:", host: "h" })).toBe("wss://h/ws/voix/p1?token=jeton");
  });
  it("un message dicté montre le texte exact s'il diffère", () => {
    expect(dictee({ text: "a" } as ChatMessage)).toBeNull();
    expect(dictee({ text: "a", dictee: null } as ChatMessage)).toBeNull();
    expect(dictee({ text: "a", dictee: "a" } as ChatMessage)).toEqual({ exact: null });
    expect(dictee({ text: "a", dictee: "euh a" } as ChatMessage)).toEqual({ exact: "euh a" });
  });
  it("les phrases qui commandent se saisissent séparées par des virgules", () => {
    expect(phrases(["arrête", "stop"])).toBe("arrête, stop");
    expect(mots(" arrête ,, stop tout,")).toEqual(["arrête", "stop tout"]);
    expect(mots("  ")).toEqual([]);
  });
  it("un condenseur est un modèle d'un serveur local, même éteint s'il est choisi", () => {
    const serveurs = [{ id: "ollama", name: "Ollama", baseUrl: "", models: ["qwen3:4b", "a/b"], hasKey: false }];
    const trouves = [
      { valeur: "ollama/qwen3:4b", libelle: "qwen3:4b (Ollama)" },
      { valeur: "ollama/a/b", libelle: "a/b (Ollama)" },
    ];
    expect(condenseurs(serveurs, "")).toEqual(trouves);
    expect(condenseurs(serveurs, "ollama/a/b")).toEqual(trouves);
    expect(condenseurs(serveurs, "ollama/z").length).toBe(3);
    expect(condenseurs([], "x/y")).toEqual([{ valeur: "x/y", libelle: "x/y (introuvable)" }]);
  });
});
