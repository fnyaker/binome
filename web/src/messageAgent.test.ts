import { describe, expect, it } from "vitest";

import { consigneALAgent } from "./messageAgent";

describe("consigne à un agent", () => {
  it("se résume à sa première ligne, la suite à la demande", () => {
    expect(consigneALAgent("[carte « File »] Cette tâche est pour toi : « Un » (t:1).\nLe détail.\nAppelle finir_tache\n")).toEqual({
      debut: "[carte « File »] Cette tâche est pour toi : « Un » (t:1).",
      suite: "Le détail.\nAppelle finir_tache",
    });
  });

  it("reconnaît une carte quand le moteur parle anglais", () => {
    expect(consigneALAgent("[card “Queue”] This task is for you: “One” (t:1).\nThe detail.")).toEqual({
      debut: "[card “Queue”] This task is for you: “One” (t:1).",
      suite: "The detail.",
    });
    for (const t of ["[card] Hello.\nBye.", "Seen [card “Queue”] here.\nBye.", "[“Queue”] Hello.\nBye."]) expect(consigneALAgent(t)).toBeNull();
  });

  it("se résume à sa première phrase quand elle parle des tests d'une version", () => {
    const echec = "Les tests complets ont échoué (recette « tester »). Corrige, puis relance avec tester_version.\n\nerror: a.b";
    expect(consigneALAgent(echec)).toEqual({
      debut: "Les tests complets ont échoué (recette « tester »).",
      suite: "Corrige, puis relance avec tester_version.\n\nerror: a.b",
    });
    const defauts = "Aucun test n'a vu ceux-ci :\n- calcul.py ligne 2 : `a.b`\n\nRelance avec tester_version.";
    expect(consigneALAgent(defauts)).toEqual({
      debut: "Aucun test n'a vu ceux-ci :",
      suite: "- calcul.py ligne 2 : `a.b`\n\nRelance avec tester_version.",
    });
    // Sans ponctuation, ou d'une seule phrase : rien à replier.
    expect(consigneALAgent("relance avec tester_version")).toBeNull();
    expect(consigneALAgent("Relance avec tester_version.")).toBeNull();
    expect(consigneALAgent("Une ligne sans point\nRelance avec tester_version. Merci")).toBeNull();
  });

  it("laisse entier ce qui tient en une ligne ou ne vient pas d'une carte", () => {
    for (const t of ["[carte « File »] Que faire ?", "Tournoi fini.\nCompare.", "Vu dans\n[carte « File »] ceci", "[carte « File »] Oui\n"])
      expect(consigneALAgent(t)).toBeNull();
  });
});
