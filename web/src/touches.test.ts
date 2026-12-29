import { afterEach, describe, expect, it } from "vitest";

import { combinaisons, ariaDe, ecritUnSigne, normale, pressee } from "./touches";
import { dite, refusDe } from "./touches-dites";
import { choisirLangue } from "./langues/langue";

const t = (key: string, plus: Partial<KeyboardEvent> = {}) => ({ key, code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...plus });

describe("les touches pressées", () => {
  it("se disent comme on les lit sur un clavier français", () => {
    expect(combinaisons(t("k", { ctrlKey: true }))).toEqual(["Ctrl+K"]);
    expect(combinaisons(t("Z", { ctrlKey: true, shiftKey: true }))).toEqual(["Ctrl+Maj+Z"]);
    expect(combinaisons(t("é", { altKey: true, ctrlKey: true }))).toEqual(["Ctrl+Alt+É"]);
    expect(combinaisons(t("Delete"))).toEqual(["Suppr"]);
    expect(combinaisons(t(" ", { ctrlKey: true }))).toEqual(["Ctrl+Espace"]);
    expect(combinaisons(t("F2", { shiftKey: true }))).toEqual(["Maj+F2"]);
    expect(combinaisons(t("ArrowUp"))).toEqual(["Flèche haut"]);
  });

  it("Cmd, sur un Mac, vaut Ctrl", () => {
    expect(combinaisons(t("k", { metaKey: true }))).toEqual(["Ctrl+K"]);
  });

  it("Maj ne se dit pas d'un signe qu'elle sert à écrire", () => {
    expect(combinaisons(t("?", { shiftKey: true, code: "Slash" }))).toEqual(["?"]);
    expect(combinaisons(t("?", { shiftKey: true, ctrlKey: true }))).toEqual(["Ctrl+?"]);
  });

  it("un chiffre se lit à sa place, quel que soit le clavier", () => {
    // Clavier américain, puis français : la même touche.
    expect(combinaisons(t("!", { shiftKey: true, code: "Digit1" }))).toEqual(["Maj+1", "!"]);
    expect(combinaisons(t("1", { shiftKey: true, code: "Digit1" }))).toEqual(["Maj+1"]);
    expect(combinaisons(t("&", { code: "Digit1" }))).toEqual(["1", "&"]);
    expect(combinaisons(t("0", { ctrlKey: true, code: "Numpad0" }))).toEqual(["Ctrl+0"]);
    // F1 n'est pas un chiffre, ni une touche dont le code finit autrement.
    expect(combinaisons(t("End", { code: "Numpad1" }))).toEqual(["Fin"]);
  });

  it("une touche de modification seule, ou un accent en attente, ne disent rien", () => {
    for (const k of ["Control", "Shift", "Alt", "Meta", "AltGraph", "CapsLock", "Dead", "Unidentified", "Process"]) expect(combinaisons(t(k, { ctrlKey: true })), k).toEqual([]);
  });

  it("une des combinaisons attendues suffit", () => {
    expect(pressee(t("y", { ctrlKey: true }), ["Ctrl+Maj+Z", "Ctrl+Y"])).toBe(true);
    expect(pressee(t("y"), ["Ctrl+Maj+Z", "Ctrl+Y"])).toBe(false);
    expect(pressee(t("y", { ctrlKey: true }), [])).toBe(false);
  });
});

it("ce qui écrit un caractère", () => {
  expect(ecritUnSigne(t("P", { shiftKey: true }))).toBe(true);
  for (const e of [t("F2"), t("p", { ctrlKey: true }), t("p", { metaKey: true }), t("p", { altKey: true })]) expect(ecritUnSigne(e)).toBe(false);
});

describe("une combinaison écrite", () => {
  it("se ramène à une seule écriture", () => {
    expect(normale("Ctrl+Shift+Backspace")).toBe("Ctrl+Maj+Retour arrière");
    expect(normale("Shift+Meta+k")).toBe("Ctrl+Maj+K");
    expect(normale("Alt+Ctrl+Space")).toBe("Ctrl+Alt+Espace");
    expect(normale(" ctrl + maj + z ")).toBe("Ctrl+Maj+Z");
    expect(normale("Suppr")).toBe("Suppr");
    expect(normale("Shift+?")).toBe("?");
    expect(normale("Ctrl++")).toBe("Ctrl++");
    expect(normale("")).toBe("");
  });

  it("telle quelle si elle est déjà bien écrite", () => {
    for (const c of ["Ctrl+Maj+Z", "?", "Maj+1", "Suppr", "Ctrl+Alt+Flèche haut", "F5"]) expect(normale(c)).toBe(c);
  });
});

it("dite à un lecteur d'écran, dans les mots de la norme", () => {
  expect(ariaDe("Ctrl+K")).toBe("Control+K");
  expect(ariaDe("Ctrl+Alt+Maj+Suppr")).toBe("Control+Alt+Shift+Delete");
  expect(ariaDe("Alt+Espace")).toBe("Alt+Space");
  expect(ariaDe("F2")).toBe("F2");
});

describe("ce qui ne peut pas être un raccourci", () => {
  it("une touche qui sert à écrire ou aux outils des cartes", () => {
    for (const c of ["A", "7", "+", "Espace", "É", "!"]) expect(refusDe(c), c).toBe(`« ${c} » seule sert à écrire et aux outils des cartes : ajoute Ctrl, Alt ou Maj.`);
    for (const c of ["?", "Suppr", "Retour arrière", "F2", "F12", "Maj+A", "Alt+A", "Ctrl+A", "Inser"]) expect(refusDe(c), c).toBeNull();
  });

  it("ce qui sert à circuler et à copier", () => {
    for (const c of ["Entrée", "Maj+Entrée", "Ctrl+Entrée", "Tab", "Maj+Tab", "Échap", "Flèche haut", "Maj+Flèche bas", "Ctrl+C", "Ctrl+X", "Ctrl+V"])
      expect(refusDe(c), c).toBe(`« ${c} » sert déjà à circuler, à valider ou à copier.`);
  });

  it("ce que le navigateur garde pour lui", () => {
    for (const c of ["Ctrl+T", "Ctrl+N", "Ctrl+W", "Ctrl+Maj+T", "Ctrl+Maj+N", "Ctrl+Maj+W"]) expect(refusDe(c), c).toBe(`« ${c} » est gardé par le navigateur : Binome ne le verrait pas.`);
    expect(refusDe("Ctrl+Alt+T")).toBeNull();
  });
});

describe("chaque touche qui a un nom", () => {
  const NOMMEES = [
    ["Delete", "Suppr"],
    ["Backspace", "Retour arrière"],
    ["Enter", "Entrée"],
    ["Escape", "Échap"],
    ["Insert", "Inser"],
    ["Home", "Début"],
    ["End", "Fin"],
    ["PageUp", "Page haut"],
    ["PageDown", "Page bas"],
    ["ArrowUp", "Flèche haut"],
    ["ArrowDown", "Flèche bas"],
    ["ArrowLeft", "Flèche gauche"],
    ["ArrowRight", "Flèche droite"],
  ];

  it("est dite en français, et redite en anglais au lecteur d'écran", () => {
    for (const [touche, nom] of NOMMEES) {
      expect(combinaisons(t(touche)), touche).toEqual([nom]);
      expect(ariaDe(`Ctrl+${nom}`), nom).toBe(`Control+${touche}`);
    }
    expect(normale("Ctrl+Space")).toBe("Ctrl+Espace");
  });

  it("« + » reste lui-même, et des blancs seuls ne sont aucune touche", () => {
    expect(ariaDe("Ctrl++")).toBe("Control++");
    expect(normale("   ")).toBe("");
  });

  it("se règle seule si elle n'écrit rien", () => {
    for (const c of ["Début", "Fin", "Page haut", "Page bas"]) expect(refusDe(c), c).toBeNull();
  });

  it("n'est reconnue qu'entière", () => {
    // Un chiffre est un code « Digit » et un seul chiffre, rien autour.
    for (const code of ["Digit12", "xDigit1"]) expect(combinaisons(t("a", { code })), code).toEqual(["A"]);
    for (const c of ["a?", "?a", "xSuppr", "Finale", "F1x", "Tabulation"]) expect(refusDe(c), c).toContain("seule sert à écrire");
  });
});

describe("les touches dans une autre langue", () => {
  afterEach(() => choisirLangue("fr", {}));

  it("se disent dans celle de l'interface", () => {
    expect(dite("Ctrl+Maj+Suppr")).toBe("Ctrl+Maj+Suppr");
    choisirLangue("en", { "Maj||touche": "Shift", "Suppr||touche": "Del", "« {touches} » sert déjà à circuler, à valider ou à copier.": "“{touches}” is taken." });
    expect(["Ctrl+Maj+Suppr", "Maj++", "F2"].map(dite)).toEqual(["Ctrl+Shift+Del", "Shift++", "F2"]);
    expect(refusDe("Maj+Entrée")).toBe("“Shift+Entrée” is taken.");
  });
});
