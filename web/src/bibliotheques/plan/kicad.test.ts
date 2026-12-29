import { describe, expect, it } from "vitest";

import { arc3, lireKicad, nomenclature } from "./kicad";
import type { Kicad } from "./kicad";
import { boite } from "./scene";

const FONTE = (justify = "", taille = 1) => `(effects (font (size ${taille} ${taille}))${justify && ` (justify ${justify})`})`;
/** Une résistance de 4 sur 2, ses broches à gauche et à droite. */
const LIB = `(symbol "Device:R" (pin_numbers hide) (pin_names (offset 0) hide)
  (symbol "R_0_1" (rectangle (start -2 1) (end 2 -1) (stroke (width 0.2) (type default)) (fill (type none))))
  (symbol "R_1_1" (pin passive line (at -5 0 0) (length 3) (name "~" ${FONTE()}) (number "1" ${FONTE()}))
                  (pin passive line (at 5 0 180) (length 3) (name "~" ${FONTE()}) (number "2" ${FONTE()}))))`;
const R = (plus = "", at = "100 50 0", ref = "R1") =>
  `(symbol (lib_id "Device:R") (at ${at}) (unit 1) ${plus} (property "Reference" "${ref}" (at 100 47 0) ${FONTE()}) (property "Value" "10k" (at 100 53 0) ${FONTE()}) (property "Footprint" "R:0603" (at 0 0 0) (effects (font (size 1 1)) hide)))`;
/** Rien ne se dessine hors d'une couche. */
const sain = (k: Kicad) => {
  for (const o of [...k.scene.traits, ...k.scene.textes]) expect(k.scene.couches[o.couche], JSON.stringify(o)).toBeDefined();
  return k;
};
const sch = (corps: string, lib = LIB, chemin?: string, max?: number) => sain(lireKicad(`(kicad_sch (version 20250114) (uuid "racine") (paper "A4") (lib_symbols ${lib}) ${corps})`, chemin, max));
const LIBCOUCHES = `(layers (0 "F.Cu" signal) (4 "In1.Cu" signal) (6 "In2.Cu" signal) (2 "B.Cu" signal) (5 "F.SilkS" user "F.Silkscreen") (7 "B.SilkS" user) (25 "Edge.Cuts" user) (35 "F.Fab" user))`;
const pcb = (corps: string, max?: number) => sain(lireKicad(`(kicad_pcb (version 20241229) (uuid "carte") ${LIBCOUCHES} (net 1 "GND") ${corps})`, "", max));

const rond = (x: number) => Math.round(x * 1000) / 1000 + 0;
const nomDe = (k: Kicad, o: { couche: number }) => k.scene.couches[o.couche].nom;
const traits = (k: Kicad, couche: string) => k.scene.traits.filter((t) => nomDe(k, t) === couche).map((t) => t.points.map(rond));
const textes = (k: Kicad, couche?: string) =>
  k.scene.textes.filter((t) => !couche || nomDe(k, t) === couche).map((t) => [t.texte, rond(t.x), rond(t.y), rond(t.angle ?? 0), t.ancre, t.ligne]);
const bornes = (p: number[]) => [0, 1].flatMap((k) => { const v = p.filter((_, i) => i % 2 === k); return [Math.min(...v), Math.max(...v)].map((x) => Math.round(x * 100) / 100 + 0); });

describe("le fichier", () => {
  it("dit ce qui ne se lit pas", () => {
    expect(() => lireKicad("EESchema Schematic File Version 4\n")).toThrow("Ce schéma vient de KiCad 5 : ouvre-le et enregistre-le avec KiCad 6 ou plus.");
    for (const t of ["", "bonjour", "(kicad_symbol_lib (version 1))"]) expect(() => lireKicad(t)).toThrow("Ce fichier n'est ni un schéma ni un circuit de KiCad.");
    expect(() => lireKicad("(kicad_sch (wire")).toThrow("Ce fichier KiCad est incomplet : il s'arrête au milieu.");
    expect(() => lireKicad("(kicad_sch))")).toThrow("Ce fichier KiCad est abîmé : une parenthèse de trop.");
    // « EESchema » cité dans un schéma ne trompe pas.
    expect(sch(`(text "\nEESchema Schematic" (at 0 0 0) ${FONTE()})`).scene.textes).toHaveLength(1);
  });

  it("lit les textes échappés, les parenthèses et les lignes", () => {
    const k = sch(`(text "a \\"b\\" (c)\\nd\\\\e\\tf\\r" (at 10 20 0) ${FONTE("left")})`);
    expect(textes(k).map((t) => t[0])).toEqual(['a "b" (c)', "d\\e\tf"]);
  });

  it("coupe un dessin trop lourd et le dit", () => {
    const fil = "(wire (pts (xy 0 0) (xy 1 0)))";
    expect(sch(fil + fil, LIB, "", 2).scene.remarques).toEqual([]);
    const k = sch(fil + fil + fil, LIB, "", 2);
    expect(k.scene.traits).toHaveLength(2);
    expect(k.scene.remarques).toEqual(["Le dessin est coupé à 2 traits."]);
    expect(sch(fil + fil, LIB, "", 1).scene.remarques).toEqual(["Le dessin est coupé à 1 trait."]);
    expect(pcb("(segment (start 0 0) (end 1 1) (width 1) (layer \"F.Cu\"))", 0).scene.remarques).toHaveLength(1);
  });

  it("ne garde que les couches servies, dans leur ordre", () => {
    const k = sch(`(text "n" (at 0 0 0) ${FONTE()}) (wire (pts (xy 0 0) (xy 1 0)) (stroke (width 0) (type default)))`);
    expect(k.scene.couches).toEqual([{ nom: "Fils", couleur: "serie-6", visible: true }, { nom: "Notes", couleur: "text-dim", visible: true }]);
    expect([k.sorte, k.uuid, k.scene.unite, k.feuilles, k.composants]).toEqual(["schema", "racine", "mm", [], []]);
  });
});

describe("l'arc par trois points", () => {
  it("passe par le deuxième, dans un sens ou dans l'autre", () => {
    const haut = arc3([-1, 0], [0, 1], [1, 0]);
    expect(bornes(haut)).toEqual([-1, 1, 0, 1]);
    const bas = arc3([-1, 0], [0, -1], [1, 0]);
    expect(bornes(bas)).toEqual([-1, 1, -1, 0]);
    // Trois quarts de tour, loin de l'origine.
    const long = arc3([11, 5], [9, 5], [10, 4]);
    expect(bornes(long)).toEqual([9, 11, 4, 6]);
    expect([...long.slice(0, 2), ...long.slice(-2)].map(rond)).toEqual([11, 5, 10, 4]);
    const autre = arc3([11, 5], [10, 4], [9, 5]);
    expect(bornes(autre)).toEqual([9, 11, 4, 5]);
  });
  it("est un trait quand les points sont alignés", () => {
    expect(arc3([0, 0], [1, 1], [2, 2])).toEqual([0, 0, 2, 2]);
  });
});

describe("un symbole du schéma", () => {
  it("dessine son corps et ses broches à sa place, sans les noms cachés", () => {
    const k = sch(R());
    expect(traits(k, "Symboles")).toEqual([[98, 49, 102, 49, 102, 51, 98, 51]]);
    expect(traits(k, "Broches")).toEqual([[95, 50, 98, 50], [105, 50, 102, 50]]);
    expect(k.scene.accroches.map(rond)).toEqual([95, 50, 105, 50]);
    expect(textes(k)).toEqual([["R1", 100, 47, 0, "center", "middle"], ["10k", 100, 53, 0, "center", "middle"]]);
    expect(k.scene.textes[0].taille).toBeCloseTo(1.3);
    expect(k.composants).toEqual([{ ref: "R1", valeur: "10k", empreinte: "R:0603" }]);
    expect([...k.scene.traits, ...k.scene.textes].every((o) => o.ref === "R1")).toBe(true);
    const [corps] = k.scene.traits;
    expect([corps.ferme, corps.largeur, corps.plein]).toEqual([true, 0.2, undefined]);
  });

  it("tourne dans le sens inverse des aiguilles, puis se retourne", () => {
    // Un L : une broche à droite, une en haut (l'axe y du symbole monte).
    const L = `(symbol "Device:R" (symbol "R_1_1" (polyline (pts (xy 0 0) (xy 4 0) (xy 4 1)))))`;
    const forme = (at: string, plus = "") => traits(sch(R(plus, at), L), "Symboles")[0];
    expect(forme("10 10 0")).toEqual([10, 10, 14, 10, 14, 9]);
    expect(forme("10 10 90")).toEqual([10, 10, 10, 6, 9, 6]);
    expect(forme("10 10 180")).toEqual([10, 10, 6, 10, 6, 11]);
    expect(forme("10 10 0", "(mirror x)")).toEqual([10, 10, 14, 10, 14, 11]);
    expect(forme("10 10 0", "(mirror y)")).toEqual([10, 10, 6, 10, 6, 9]);
    expect(forme("10 10 90", "(mirror x)")).toEqual([10, 10, 10, 14, 9, 14]);
    expect(forme("10 10 90", "(mirror y)")).toEqual([10, 10, 10, 6, 11, 6]);
  });

  it("ses textes suivent son sens sans jamais être à l'envers", () => {
    const angles = (at: string, champ: number) =>
      textes(sch(`(symbol (lib_id "Device:R") (at ${at}) (property "Reference" "R1" (at 1 2 ${champ}) ${FONTE("left bottom")}))`))[0].slice(3);
    expect(angles("0 0 0", 0)).toEqual([0, "start", "alphabetic"]);
    expect(angles("0 0 0", 90)).toEqual([-90, "start", "alphabetic"]);
    expect(angles("0 0 90", 0)).toEqual([-90, "start", "alphabetic"]);
    expect(angles("0 0 90", 90)).toEqual([0, "end", "alphabetic"]);
    expect(angles("0 0 180", 0)).toEqual([0, "end", "alphabetic"]);
    expect(angles("0 0 270", 0)).toEqual([-90, "end", "alphabetic"]);
  });

  it("prend le repère de sa feuille, et sa partie", () => {
    const deux = `(symbol "Device:R" (symbol "R_0_0" (circle (center 0 0) (radius 1))) (symbol "R_1_1" (polyline (pts (xy 0 0) (xy 1 0)))) (symbol "R_2_1" (polyline (pts (xy 0 0) (xy 2 0)))) (symbol "R_2_2" (polyline (pts (xy 0 0) (xy 3 0)))))`;
    const instances = `(instances (project "p" (path "/racine" (reference "U7") (unit 2)) (path "/racine/f" (reference "U8") (unit 2))))`;
    const symbole = (plus: string) => `(symbol (lib_id "Device:R") (at 0 0 0) ${plus} (property "Reference" "U?" (at 0 0 0) ${FONTE()}) ${instances})`;
    const k = sch(symbole("(unit 2)"), deux);
    expect(textes(k)[0][0]).toBe("U7B");
    expect(k.composants).toEqual([{ ref: "U7", valeur: "", empreinte: "" }]);
    expect(traits(k, "Symboles").map((p) => Math.max(...p))).toEqual([1, 2]);
    expect(sch(symbole("(unit 2)"), deux, "/racine/f").composants[0].ref).toBe("U8");
    expect(sch(symbole("(unit 2)"), deux, "/ailleurs").composants[0].ref).toBe("U?");
    // L'autre dessin (« De Morgan »), et la première partie par défaut.
    for (const style of ["(convert 2)", "(body_style 2)"]) expect(traits(sch(symbole(`(unit 2) ${style}`), deux), "Symboles").map((p) => Math.max(...p))).toEqual([1, 3]);
    expect(textes(sch(symbole(""), deux))[0][0]).toBe("U7A");
  });

  it("un composant ne se compte qu'une fois ; une alimentation et un exclu, jamais", () => {
    const k = sch(R() + R("", "120 50 0") + R("(in_bom no)", "1 1 0", "J1") + R("(in_bom yes)", "1 1 0", "R2") + R("", "1 1 0", "#PWR01") + R("", "1 1 0", ""));
    expect(k.composants.map((c) => c.ref)).toEqual(["R1", "R2"]);
    expect(k.scene.traits.map((t) => t.ref).filter((r, i, l) => l.indexOf(r) === i)).toEqual(["R1", "J1", "R2", undefined]);
  });

  it("un symbole inconnu garde sa place ; lib_name passe avant lib_id", () => {
    const k = sch(`(symbol (lib_id "x:y") (at 10 10 0) (property "Reference" "U1" (at 0 0 0) ${FONTE()}))`);
    expect(traits(k, "Symboles")).toEqual([[7.46, 7.46, 12.54, 7.46, 12.54, 12.54, 7.46, 12.54]]);
    expect(k.scene.traits[0]).toMatchObject({ ferme: true, ref: "U1" });
    expect(traits(sch(`(symbol (lib_name "Device:R") (lib_id "x:y") (at 0 0 0))`), "Symboles")[0]).toHaveLength(8);
    expect(traits(sch(`(symbol (lib_id "x:y") (at 0 0 0))`, ""), "Symboles")).toHaveLength(1);
  });

  it("remplit ses formes et écrit ses textes", () => {
    const formes = (interieur: string) => sch(`(symbol (lib_id "Device:R") (at 10 10 0))`, `(symbol "Device:R" (symbol "R_1_1" ${interieur}))`);
    const fond = formes(`(circle (center 1 0) (radius 2) (fill (type background)))`);
    expect(fond.scene.couches.map((c) => c.nom)).toEqual(["Fonds", "Symboles"]);
    expect(bornes(traits(fond, "Fonds")[0])).toEqual([9, 13, 8, 12]);
    expect(fond.scene.traits.map((t) => t.plein)).toEqual([true, undefined]);
    const plein = formes(`(arc (start -1 0) (mid 0 1) (end 1 0) (fill (type outline)))`);
    expect(plein.scene.couches.map((c) => c.nom)).toEqual(["Symboles"]);
    expect(plein.scene.traits.map((t) => [t.plein, t.ferme])).toEqual([[true, undefined], [undefined, false]]);
    expect(bornes(traits(plein, "Symboles")[0])).toEqual([9, 11, 9, 10]);
    expect(formes(`(rectangle (start 0 0) (end 1 1) (fill (type color) (color 1 2 3 1)))`).scene.traits).toHaveLength(2);
    const b = traits(formes(`(bezier (pts (xy 0 0) (xy 0 4) (xy 4 4) (xy 4 0)))`), "Symboles")[0];
    expect([b.length, ...b.slice(0, 2), ...b.slice(24, 26), ...b.slice(-2)]).toEqual([50, 10, 10, 12, 7, 14, 10]);
    expect(traits(formes(`(bezier (pts (xy 0 0) (xy 4 4)))`), "Symboles")[0]).toEqual([10, 10, 14, 6]);
    // Les textes d'un symbole ont leur angle en dixièmes de degré.
    expect(textes(formes(`(text "+" (at 1 2 900) ${FONTE()})`))).toEqual([["+", 11, 8, -90, "center", "middle"]]);
    expect(formes(`(inconnu 1)`).scene.traits).toEqual([]);
  });
});

describe("les broches", () => {
  const broche = (at: string, plus = "", tete = "", longueur = 3, orientation = "0") =>
    sch(`(symbol (lib_id "Device:R") (at 0 0 ${orientation}))`, `(symbol "Device:R" ${tete} (symbol "R_1_1" (pin input line (at ${at}) (length ${longueur}) ${plus} (name "~{RST}" ${FONTE()}) (number "4" ${FONTE()}))))`);
  const RST = "R\u0305S\u0305T\u0305";

  it("écrivent leur nom dedans et leur numéro dessus", () => {
    expect(textes(broche("-5 0 0"))).toEqual([[RST, -1.492, 0, 0, "start", "middle"], ["4", -3.5, -0.3, 0, "center", "alphabetic"]]);
    expect(textes(broche("5 0 180"))).toEqual([[RST, 1.492, 0, 0, "end", "middle"], ["4", 3.5, -0.3, 0, "center", "alphabetic"]]);
    // En bas du symbole, vers le haut ; puis en haut, vers le bas.
    expect(textes(broche("0 -5 90"))).toEqual([[RST, 0, 1.492, -90, "start", "middle"], ["4", -0.3, 3.5, -90, "center", "alphabetic"]]);
    expect(textes(broche("0 5 270"))).toEqual([[RST, 0, -1.492, -90, "end", "middle"], ["4", -0.3, -3.5, -90, "center", "alphabetic"]]);
    // Un symbole tourné emporte ses broches.
    expect(textes(broche("-5 0 0", "", "", 3, "90"))).toEqual(textes(broche("0 -5 90")));
  });

  it("sans retrait, le nom passe dessus et le numéro dessous", () => {
    const k = broche("-5 0 0", "", "(pin_names (offset 0))");
    expect(textes(k)).toEqual([[RST, -3.5, -0.3, 0, "center", "alphabetic"], ["4", -3.5, 1.08, 0, "center", "alphabetic"]]);
    expect(k.scene.textes[1].taille).toBeCloseTo(1.04);
    expect(textes(broche("-5 0 0", "", "(pin_names (offset 1))"))[0][1]).toBe(-1);
  });

  it("cachent ce qui est à cacher", () => {
    expect(broche("-5 0 0", "hide").scene.traits).toEqual([]);
    expect(broche("-5 0 0", "(hide yes)").scene.traits).toEqual([]);
    expect(broche("-5 0 0", "(hide no)").scene.traits).toHaveLength(1);
    const dits = (tete: string) => textes(broche("-5 0 0", "", tete)).map((t) => t[0]);
    expect(dits("(pin_names (hide yes))")).toEqual(["4"]);
    expect(dits("(pin_names hide)")).toEqual(["4"]);
    expect(dits("(pin_numbers (hide yes))")).toEqual([RST]);
    expect(dits("(pin_numbers (hide no))")).toEqual([RST, "4"]);
    // Une broche sans longueur n'a pas la place de son numéro.
    expect(textes(broche("0 0 0", "", "", 0)).map((t) => t[0])).toEqual([RST]);
    const sans = (nom: string, numero: string) => textes(sch(`(symbol (lib_id "Device:R") (at 0 0 0))`, `(symbol "Device:R" (symbol "R_1_1" (pin input line (at 0 0 0) (length 1) ${nom} ${numero})))`)).map((t) => t[0]);
    const caches = '(effects (font (size 1 1)) (hide yes))';
    expect(sans(`(name "A" ${caches})`, `(number "1" ${caches})`)).toEqual([]);
    expect(sans('(name "")', "")).toEqual([]);
    expect(sans('(name "~")', "")).toEqual([]);
    expect(sans("", '(number "1")')).toEqual(["1"]);
  });
});

describe("le reste du schéma", () => {
  it("fils, bus, jonctions et broches en l'air", () => {
    const k = sch(`(wire (pts (xy 0 0) (xy 5 0)) (stroke (width 0) (type default)))
      (bus (pts (xy 0 1) (xy 5 1)) (stroke (width 0.5))) (bus (pts (xy 0 2) (xy 5 2)))
      (bus_entry (at 1 1) (size 2.54 -2.54)) (junction (at 5 0) (diameter 0)) (junction (at 9 0) (diameter 2)) (no_connect (at 7 7))`);
    expect(k.scene.couches.map((c) => c.nom)).toEqual(["Fils", "Bus", "Broches"]);
    const fils = traits(k, "Fils");
    expect(fils.slice(0, 2)).toEqual([[0, 0, 5, 0], [1, 1, 3.54, -1.54]]);
    expect(fils.slice(2).map(bornes)).toEqual([[4.55, 5.45, -0.45, 0.45], [8, 10, -1, 1]]);
    expect(k.scene.traits.map((t) => t.plein ?? false)).toEqual([false, false, false, false, true, true, false, false]);
    expect(k.scene.traits.map((t) => t.largeur)).toEqual([0.1524, 0.5, 0.3048, 0.1524, undefined, undefined, 0.1524, 0.1524]);
    expect(traits(k, "Broches")).toEqual([[6.4, 6.4, 7.6, 7.6], [6.4, 7.6, 7.6, 6.4]]);
  });

  it("les étiquettes se posent sur le fil, à l'endroit", () => {
    const label = (a: number) => textes(sch(`(label "CS" (at 10 10 ${a}) ${FONTE("left bottom")})`))[0].slice(1);
    const h = 0.325;
    expect(label(0)).toEqual([10, 10 - h, 0, "start", "alphabetic"]);
    expect(label(90)).toEqual([10 - h, 10, -90, "start", "alphabetic"]);
    expect(label(180)).toEqual([10, 10 - h, 0, "end", "alphabetic"]);
    expect(label(270)).toEqual([10 - h, 10, -90, "end", "alphabetic"]);
  });

  it("une étiquette globale a son cadre, à la taille de son nom", () => {
    for (const sorte of ["global_label", "hierarchical_label"]) {
      const k = sch(`(${sorte} "A{slash}B" (shape input) (at 10 10 180) ${FONTE("right")})`);
      expect(textes(k)).toEqual([["A/B", 9.22, 10, 0, "end", "middle"]]);
      expect(bornes(traits(k, "Étiquettes")[0])).toEqual([6.1, 10, 9.03, 10.98]);
      expect(k.scene.traits[0].ferme).toBe(true);
    }
    const barre = sch(`(global_label "~{AB}" (at 0 0 0) ${FONTE()})`);
    expect(bornes(traits(barre, "Étiquettes")[0])[1]).toBe(3.12);
    expect(traits(barre, "Étiquettes")[0].slice(0, 4)).toEqual([0, 0, 0.683, -0.975]);
  });

  it("les signes écrits en lettres redeviennent des signes", () => {
    const dit = (t: string) => textes(sch(`(label "${t}" (at 0 0 0))`))[0][0];
    expect(dit("a{slash}b{backslash}c{colon}{lt}{gt}{dblquote}{space}{brace}")).toBe('a/b\\c:<>" {');
    expect(dit("{autre}")).toBe("{autre}");
    expect(dit("~{slash}x")).toBe("s\u0305l\u0305a\u0305s\u0305h\u0305x");
  });

  it("textes, cadres et dessins libres", () => {
    const k = sch(`(text "haut\nbas" (at 10 10 0) ${FONTE("left top", 2)}) (text "a\n\nb" (at 0 0 0) ${FONTE("right bottom", 2)}) (text "m\nn" (at 0 0 90) (effects (justify mirror)))
      (text_box "boîte" (at 20 20 0) (size 10 5) ${FONTE()}) (rectangle (start 0 0) (end 4 2) (stroke (width 0.3))) (arc (start 1 0) (mid 0 1) (end -1 0)) (title_block (title "x")) (sheet_instances (path "/" (page "1")))`);
    expect(textes(k).map((t) => [t[0], t[1], t[2], t[4], t[5]])).toEqual([
      ["haut", 10, 10, "start", "top"],
      ["bas", 10, 13.25, "start", "top"],
      ["a", 0, -6.5, "end", "alphabetic"],
      ["b", 0, 0, "end", "alphabetic"],
      ["m", rond(-1.27 * 1.3 * 1.25 / 2), 0, "center", "middle"],
      ["n", rond(1.27 * 1.3 * 1.25 / 2), 0, "center", "middle"],
      ["boîte", 20.65, 20.65, "start", "top"],
    ]);
    expect(traits(k, "Notes").slice(0, 2)).toEqual([[20, 20, 30, 20, 30, 25, 20, 25], [0, 0, 4, 0, 4, 2, 0, 2]]);
    expect(k.scene.traits.map((t) => [t.ferme, t.largeur])).toEqual([[true, 0.1524], [true, 0.3], [false, 0.1524]]);
  });

  it("dit une seule fois que les images manquent", () => {
    expect(sch(`(image (at 0 0) (data "x")) (image (at 1 1) (data "x"))`).scene.remarques).toEqual(["Les images du schéma ne sont pas montrées."]);
  });

  it("une feuille : son cadre, son fichier, ses entrées écrites dedans", () => {
    const feuille = (nom: string, fichier: string) => `(sheet (at 10 10) (size 20 8) (uuid "f1") (property "${nom}" "Alim" (at 10 9 0) ${FONTE("left bottom")}) (property "${fichier}" "sous/alim.kicad_sch" (at 10 19 0) ${FONTE("left top")}) (pin "VIN" input (at 10 12 180) ${FONTE("left")}) (pin "VOUT" output (at 30 12 0) ${FONTE("right")}))`;
    const k = sch(feuille("Sheetname", "Sheetfile"));
    expect(k.feuilles).toEqual([{ nom: "Alim", fichier: "sous/alim.kicad_sch", uuid: "f1", ref: "feuille:f1" }]);
    expect(sch(feuille("Sheet name", "Sheet file")).feuilles).toEqual(k.feuilles);
    const cadre = [10, 10, 30, 10, 30, 18, 10, 18];
    expect([traits(k, "Fonds"), traits(k, "Feuilles")]).toEqual([[cadre], [cadre]]);
    expect(k.scene.traits.filter((t) => t.ref === "feuille:f1").map((t) => [t.plein, t.ferme])).toEqual([[true, undefined], [undefined, true]]);
    expect(textes(k, "Feuilles")).toEqual([["Alim", 10, 9, 0, "start", "alphabetic"], ["sous/alim.kicad_sch", 10, 19, 0, "start", "top"]]);
    expect(textes(k, "Étiquettes")).toEqual([["VIN", 10.78, 12, 0, "start", "middle"], ["VOUT", 29.22, 12, 0, "end", "middle"]]);
    expect(sch(`(sheet (at 0 0) (size 1 1))`).feuilles).toEqual([{ nom: "", fichier: "", uuid: "", ref: "feuille:" }]);
    expect(textes(sch(`(sheet (at 0 0) (size 1 1) (property "Sheetname" "A" (at 0 0 0) hide))`))).toEqual([]);
  });
});

describe("le circuit imprimé", () => {
  const pad = (p: string) => `(footprint "R:0603" (layer "F.Cu") (at 100 50 90) (property "Reference" "R1" (at 0 -2 90) (layer "F.SilkS") ${FONTE()}) (property "Value" "10k" (at 0 2 90) (layer "F.Fab") ${FONTE()}) (property "Datasheet" "") ${p})`;
  const smd = (forme: string, plus = "") => `(pad "1" smd ${forme} (at 3 0 90) (size 2 1) (layers "F.Cu" "F.Mask") ${plus})`;

  it("couches de cuivre de dos en face, le contour par-dessus, les autres éteintes", () => {
    const seg = (c: string) => `(segment (start 0 0) (end 1 0) (width 0.25) (layer "${c}") (net 1)) `;
    const trait = (c: string) => `(gr_line (start 0 0) (end 9 0) (stroke (width 0.1) (type default)) (layer "${c}")) `;
    const zone = (c: string) => `(zone (net 1) (layer "${c}") (polygon (pts (xy 0 0) (xy 9 9))) (filled_polygon (layer "${c}") (pts (xy 0 0) (xy 4 0) (xy 4 4)))) `;
    const k = pcb(["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"].map(seg).join("") + ["Edge.Cuts", "F.SilkS", "B.SilkS", "F.Fab"].map(trait).join("") + zone("B.Cu") + zone("F.Cu") + '(via (at 5 5) (size 0.8) (drill 0.4) (layers "F.Cu" "B.Cu"))');
    expect(k.scene.couches.map((c) => [c.nom, c.couleur, c.visible, c.opacite])).toEqual([
      ["F.Fab", "text-dim", false, undefined],
      ["B.SilkS", "serie-7", true, undefined],
      ["B.Cu, plans", "serie-1", true, 0.3],
      ["B.Cu", "serie-1", true, undefined],
      ["In2.Cu", "serie-4", true, undefined],
      ["In1.Cu", "serie-4", true, undefined],
      ["F.Cu, plans", "serie-8", true, 0.3],
      ["F.Cu", "serie-8", true, undefined],
      ["Traversants", "serie-3", true, undefined],
      ["F.SilkS", "text-dim", true, undefined],
      ["Perçages", "surface-1", true, undefined],
      ["Edge.Cuts", "text", true, undefined],
    ]);
    expect([k.sorte, k.feuilles]).toEqual(["pcb", []]);
    expect(k.scene.traits[0].largeur).toBe(0.25);
    expect(traits(k, "F.Cu, plans")).toEqual([[0, 0, 4, 0, 4, 4]]);
    expect(k.scene.traits.find((t) => nomDe(k, t) === "F.Cu, plans")?.plein).toBe(true);
    expect(bornes(traits(k, "Traversants")[0])).toEqual([4.6, 5.4, 4.6, 5.4]);
    expect(bornes(traits(k, "Perçages")[0])).toEqual([4.8, 5.2, 4.8, 5.2]);
    expect(k.scene.traits.filter((t) => ["Traversants", "Perçages"].includes(nomDe(k, t))).map((t) => t.plein)).toEqual([true, true]);
  });

  it("une zone dit sa couche, ou chaque morceau la sienne ; pas hors du cuivre", () => {
    const morceau = (c: string) => `(filled_polygon ${c} (pts (xy 0 0) (arc (start 1 0) (mid 2 1) (end 1 2)) (xy 0 2)))`;
    const k = pcb(`(zone (layers "F.Cu" "B.Cu") ${morceau('(layer "B.Cu")')}) (zone (layer "F.Cu") ${morceau("")}) (zone (layer "F.Mask") ${morceau('(layer "F.Mask")')})`);
    expect(k.scene.couches.map((c) => c.nom)).toEqual(["B.Cu, plans", "F.Cu, plans"]);
    expect(bornes(traits(k, "B.Cu, plans")[0])).toEqual([0, 2, 0, 2]);
  });

  it("pistes et arcs ; une couche inconnue se passe", () => {
    const k = pcb(`(arc (start 0 0) (mid 1 1) (end 2 0) (width 0.3) (layer "B.Cu")) (segment (start 0 0) (end 1 0) (width 0.25) (layer "X.Cu")) (gr_line (start 0 0) (end 9 0) (layer "Rien")) (gr_text "x" (at 0 0) (layer "Rien"))`);
    expect(k.scene.traits).toHaveLength(1);
    expect(k.scene.traits[0].largeur).toBe(0.3);
    expect(bornes(traits(k, "B.Cu")[0])).toEqual([0, 2, 0, 1]);
  });

  it("le contour accroche les mesures à ses coins et à ses centres", () => {
    const acc = (g: string) => pcb(g).scene.accroches.map(rond);
    expect(acc('(gr_line (start 0 0) (end 9 0) (width 0.1) (layer "Edge.Cuts"))')).toEqual([0, 0, 9, 0]);
    expect(acc('(gr_rect (start 0 0) (end 9 5) (layer "Edge.Cuts"))')).toEqual([0, 0, 9, 0, 9, 5, 0, 5]);
    expect(acc('(gr_circle (center 5 5) (end 5 8) (layer "Edge.Cuts"))')).toEqual([5, 5]);
    expect(acc('(gr_arc (start 1 0) (mid 0 1) (end -1 0) (layer "Edge.Cuts"))')).toEqual([1, 0, -1, 0]);
    expect(acc('(gr_line (start 0 0) (end 9 0) (layer "F.SilkS"))')).toEqual([]);
    const cercle = pcb('(gr_circle (center 5 5) (end 5 8) (fill solid) (layer "Edge.Cuts"))');
    expect(cercle.scene.traits.map((t) => [t.plein ?? false, bornes(t.points)])).toEqual([[true, [2, 8, 2, 8]], [false, [2, 8, 2, 8]]]);
    expect(pcb('(gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 1)) (fill yes) (layer "F.SilkS"))').scene.traits.map((t) => [t.plein, t.ferme])).toEqual([[true, undefined], [undefined, true]]);
    expect(pcb('(gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 1)) (fill none) (layer "F.SilkS"))').scene.traits).toHaveLength(1);
    expect(traits(pcb('(gr_curve (pts (xy 0 0) (xy 0 4) (xy 4 4) (xy 4 0)) (layer "F.SilkS"))'), "F.SilkS")[0]).toHaveLength(50);
  });

  it("une empreinte tourne, ses pastilles gardent l'angle du circuit", () => {
    const k = pcb(pad(`${smd("rect")} (fp_line (start 0 0) (end 2 0) (stroke (width 0.12)) (layer "F.SilkS"))`));
    expect(k.composants).toEqual([{ ref: "R1", valeur: "10k", empreinte: "R:0603" }]);
    // (3, 0) tourné d'un quart de tour à gauche : trois au-dessus.
    expect(bornes(traits(k, "F.Cu")[0])).toEqual([99.5, 100.5, 46, 48]);
    expect(k.scene.accroches.map(rond)).toEqual([100, 47]);
    expect(traits(k, "F.SilkS")).toEqual([[100, 50, 100, 48]]);
    expect(textes(k, "F.SilkS")).toEqual([["R1", 98, 50, -90, "center", "middle"]]);
    expect(textes(k, "Numéros des pastilles")).toEqual([["1", 100, 47, 0, "center", "middle"]]);
    expect(k.scene.textes.find((t) => t.texte === "1")?.taille).toBe(0.5);
    expect([...k.scene.traits, ...k.scene.textes].every((o) => o.ref === "R1")).toBe(true);
  });

  it("les formes des pastilles", () => {
    const de = (forme: string, plus?: string) => traits(pcb(pad(smd(forme, plus))), "F.Cu");
    expect(de("rect")[0]).toHaveLength(8);
    expect(bornes(de("circle")[0])).toEqual([99, 101, 46, 48]);
    // La pointe d'une oblongue est étroite, le coin d'un arrondi est rogné.
    const coin = (p: number[]) => Math.max(...p.map((x, i) => (i % 2 ? 0 : x - 100 + (47 - p[i + 1]))));
    expect(bornes(de("oval")[0])).toEqual([99.5, 100.5, 46, 48]);
    expect(coin(de("oval")[0])).toBeCloseTo(0.5 + Math.SQRT1_2, 2);
    expect(coin(de("rect")[0])).toBeCloseTo(1.5);
    expect(coin(de("roundrect", "(roundrect_rratio 0.5)")[0])).toBeCloseTo(0.5 + Math.SQRT1_2, 2);
    expect(coin(de("roundrect")[0])).toBeCloseTo(1.5 - 0.25 * (2 - Math.SQRT2), 2);
    const libre = de("custom", "(primitives (gr_poly (pts (xy 0 0) (xy 5 0) (xy 5 1)) (width 0) (fill yes)) (gr_line (start 0 0) (end 1 0) (width 0.2)) (inconnu))");
    expect(libre).toHaveLength(3);
    expect(libre[1]).toEqual([100, 47, 100, 42, 101, 42]);
    const primitives = pcb(pad(smd("custom", "(primitives (gr_poly (pts (xy 0 0) (xy 5 0) (xy 5 1))) (gr_line (start 0 0) (end 1 0) (width 0.2)))"))).scene.traits;
    expect(primitives.map((t) => [t.plein, t.largeur])).toEqual([[true, undefined], [true, 0], [false, 0.2]]);
  });

  it("les pastilles vont sur leurs faces, percées ou non", () => {
    const noms = (p: string) => pcb(pad(p)).scene.traits.length && pcb(pad(p)).scene.couches.filter((c) => !["F.SilkS", "F.Fab"].includes(c.nom)).map((c) => c.nom);
    const p = (sorte: string, couches: string, plus = "", numero = "") => `(pad "${numero}" ${sorte} circle (at 0 0) (size 2 2) ${plus} (layers ${couches}))`;
    expect(noms(p("thru_hole", '"*.Cu" "*.Mask"', "(drill 1)", "1"))).toEqual(["Traversants", "Perçages", "Numéros des pastilles"]);
    expect(noms(p("thru_hole", '"F&B.Cu"', "(drill 1)"))).toEqual(["Traversants", "Perçages"]);
    expect(noms(p("smd", '"B.Cu"'))).toEqual(["B.Cu"]);
    expect(noms(p("np_thru_hole", '"*.Cu" "*.Mask"', "(drill 1)", "1"))).toEqual(["Perçages", "Edge.Cuts"]);
    const nu = pcb(pad(p("np_thru_hole", '"*.Cu"', "(drill 1)"))).scene;
    expect([nu.accroches, nu.traits.map((t) => [t.plein ?? false, t.ferme ?? false])]).toEqual([[100, 50], [[true, false], [false, true]]]);
    expect(pcb(pad(p("np_thru_hole", '"*.Cu"'))).scene.accroches).toEqual([]);
    expect(pcb(pad(p("thru_hole", '"*.Cu"', "(drill 1)"))).scene.accroches).toEqual([100, 50]);
    expect(noms(p("smd", '"F.Paste"', "", "1"))).toBe(0);
    const trou = traits(pcb(pad(p("thru_hole", '"*.Cu"', "(drill oval 1 2 (offset 1 0))"))), "Perçages")[0];
    expect(bornes(trou)).toEqual([99.5, 100.5, 49, 51]);
  });

  it("lit les empreintes d'avant KiCad 8, et l'arc de KiCad 5", () => {
    const k = pcb(`(module "C" (layer "F.Cu") (at 0 0) (fp_text reference "C3" (at 0 0) (layer "F.SilkS") ${FONTE()}) (fp_text value "1u" (at 0 0) (layer "F.Fab") hide) (fp_text user "\${REFERENCE} \${VALUE}" (at 5 5 180) (layer "F.Fab") ${FONTE("left")}) (fp_arc (start 0 0) (end 2 0) (angle 90) (layer "F.SilkS") (width 0.15)))`);
    expect(k.composants).toEqual([{ ref: "C3", valeur: "1u", empreinte: "C" }]);
    expect(textes(k)).toEqual([["C3", 0, 0, 0, "center", "middle"], ["C3 1u", 5, 5, 0, "end", "middle"]]);
    const [arc] = traits(k, "F.SilkS");
    expect(bornes(arc)).toEqual([0, 2, 0, 2]);
    expect([k.scene.traits[0].ferme, k.scene.traits[0].largeur]).toEqual([false, 0.15]);
  });

  it("ne compte ni les empreintes sans repère, ni celles hors nomenclature", () => {
    const e = (ref: string, attr = "") => `(footprint "X" (layer "F.Cu") (at 0 0) ${attr} (property "Reference" "${ref}" (at 0 0) (layer "F.SilkS")))`;
    const k = pcb(e("REF**") + e("") + e("H1", "(attr exclude_from_pos_files exclude_from_bom)") + e("R2", "(attr smd)"));
    expect(k.composants.map((c) => c.ref)).toEqual(["R2"]);
    expect(k.scene.textes.map((t) => t.ref)).toEqual([undefined, "H1", "R2"]);
  });

  it("les textes du circuit, et les noms neufs des couches", () => {
    const k = pcb(`(gr_text "REV A" (at 5 5 90) (layer "F.Silkscreen") ${FONTE("right top")}) (gr_text "verso" (at 5 5) (layer "B.Silkscreen")) (gr_text "muet" (at 1 1) (layer "F.SilkS") (hide yes))`);
    expect(textes(k, "F.SilkS")).toEqual([["REV A", 5, 5, -90, "end", "top"]]);
    expect(textes(k, "B.SilkS")).toHaveLength(1);
    expect(boite(k.scene)).not.toBeNull();
  });
});

describe("la nomenclature", () => {
  it("réunit les mêmes composants, dans l'ordre des repères", () => {
    const c = (ref: string, valeur: string, empreinte = "0603") => ({ ref, valeur, empreinte });
    const liste = [c("R10", "10k"), c("C1", "100n"), c("R2", "10k"), c("R3", "10k", "0805")];
    expect(nomenclature(liste)).toEqual({
      colonnes: ["Repères", "Quantité", "Valeur", "Empreinte"],
      lignes: [
        { Repères: "C1", Quantité: 1, Valeur: "100n", Empreinte: "0603" },
        { Repères: "R2, R10", Quantité: 2, Valeur: "10k", Empreinte: "0603" },
        { Repères: "R3", Quantité: 1, Valeur: "10k", Empreinte: "0805" },
      ],
    });
    expect(liste[0].ref).toBe("R10");
  });
});

describe("le détail du schéma", () => {
  const fil = "(wire (pts (xy 0 0) (xy 1 0)))";
  const symbole = (lib: string, plus: string, at = "100 50 0") => `(symbol (lib_id "${lib}") (at ${at}) ${plus})`;

  it("a une couleur par couche", () => {
    const lib = `(symbol "X" (symbol "X_1_1" (rectangle (start -1 -1) (end 1 1) (fill (type background))) (pin passive line (at 5 0 180) (length 3))))`;
    const k = sch(
      `(sheet (at 0 0) (size 9 9) (uuid "f")) ${fil} (bus (pts (xy 0 0) (xy 1 0))) (label "A" (at 0 0 0) ${FONTE()}) (text "n" (at 0 0 0) ${FONTE()})
       ${symbole("X", `(property "Reference" "U1" (at 0 0 0) ${FONTE()})`)}`,
      lib,
    );
    expect(k.scene.couches.map((c) => [c.nom, c.couleur])).toEqual([
      ["Fonds", "surface-2"], ["Fils", "serie-6"], ["Bus", "serie-1"], ["Symboles", "text"], ["Broches", "text-dim"],
      ["Étiquettes", "serie-2"], ["Repères et valeurs", "text"], ["Feuilles", "serie-7"], ["Notes", "text-dim"],
    ]);
  });

  it("se passe de ce qui manque", () => {
    const k = lireKicad(`(kicad_sch (uuid "u") (wire) ${symbole("X", "")})`);
    expect(traits(k, "Fils")).toEqual([[]]);
    expect(traits(k, "Symboles")).toEqual([[97.46, 47.46, 102.54, 47.46, 102.54, 52.54, 97.46, 52.54]]);
    expect(k.composants).toEqual([]);
  });

  it("encadre une étiquette globale, pas une étiquette simple", () => {
    const k = sch(`(global_label "AB" (at 10 20 0) ${FONTE()}) (label "CD" (at 0 0 0) ${FONTE()})`);
    expect(traits(k, "Étiquettes")).toEqual([[10, 20, 10.683, 19.025, 13.12, 19.025, 13.12, 20.975, 10.683, 20.975]]);
  });

  it("écrit l'entrée d'une feuille vers l'intérieur, et entoure la feuille", () => {
    const k = sch(`(sheet (at 10 20) (size 30 40) (uuid "f") (property "Sheetname" "alim" (at 10 19 90) ${FONTE("left")}) (pin "AB" input (at 25 20 90) ${FONTE()}))`);
    expect(bornes(traits(k, "Étiquettes")[0])).toEqual([24.03, 25.98, 20, 23.12]);
    expect(textes(k, "Feuilles")).toEqual([["alim", 10, 19, -90, "start", "middle"]]);
    expect(k.scene.traits.find((t) => nomDe(k, t) === "Feuilles")?.largeur).toBeCloseTo(0.2286);
  });

  it("croise les deux traits d'une broche non reliée", () => {
    expect(traits(sch("(no_connect (at 5 7))"), "Broches")).toEqual([[4.4, 6.4, 5.6, 7.6], [4.4, 7.6, 5.6, 6.4]]);
  });

  it("tourne un texte, et le remet à l'endroit au-delà de la verticale", () => {
    const angles = (a: number) => textes(sch(`(text "n" (at 0 0 ${a}) ${FONTE("left")})`)).map((t) => t.slice(3, 5));
    expect(angles(90)).toEqual([[-90, "start"]]);
    expect(angles(91)).toEqual([[89, "end"]]);
    expect(angles(-88)).toEqual([[88, "start"]]);
    expect(angles(-89)).toEqual([[-91, "end"]]);
    expect(angles(180)).toEqual([[0, "end"]]);
  });

  it("saute une ligne vide sans l'écrire", () => {
    expect(textes(sch(`(text "a\n  \nb" (at 0 0 0) ${FONTE("left top")})`)).map((t) => [t[0], t[2]])).toEqual([["a", 0], ["b", 3.25]]);
  });

  it("ferme les formes fermées, laisse ouvertes les autres", () => {
    const pts = "(pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 0 1))";
    const k = sch(`(circle (center 0 0) (radius 1)) (polyline ${pts}) (bezier ${pts}) (rectangle (start 0 0) (end 1 1)) (arc (start 0 0) (mid 1 1) (end 2 0))`);
    expect(k.scene.traits.map((t) => t.ferme)).toEqual([true, false, false, true, false]);
  });

  it("prend le dessin propre au schéma, sa partie et sa variante", () => {
    const trait = (x: number) => `(polyline (pts (xy 0 0) (xy ${x} 0)))`;
    const lib = `(symbol "Device:R" (symbol "R_1_1" ${trait(1)})) (symbol "R_3_4" (symbol "R_3_4_12_10" ${trait(2)}) (symbol "R_3_4_3_4" ${trait(3)}) (symbol "bizarre" ${trait(4)}))`;
    const k = sch(symbole("Device:R", `(lib_name "R_3_4") (unit 12) (convert 10) (property "Reference" "U1" (at 0 0 180) ${FONTE()})`), lib);
    expect(traits(k, "Symboles")).toEqual([[100, 50, 102, 50]]);
    expect(textes(k)).toEqual([["U1L", 0, 0, 0, "center", "middle"]]);
  });

  it("tourne le texte d'un symbole en dixièmes de degré", () => {
    const k = sch(symbole("X", ""), `(symbol "X" (symbol "X_1_1" (text "T" (at 1 2 900) ${FONTE("left")})))`);
    expect(textes(k, "Symboles")).toEqual([["T", 101, 48, -90, "start", "middle"]]);
  });

  it("écrit le nom et le numéro à côté de leur broche", () => {
    const broches = `(pin passive line (at -5 0 0) (length 3) (name "A" ${FONTE()}) (number "1" ${FONTE()}))
      (pin passive line (at 0 5 270) (length 3) (name "B" ${FONTE()}) (number "2" ${FONTE()})) (pin passive line (at 0 -5 90) (length 3) (name "" ${FONTE()}))`;
    const dehors = sch(symbole("X", ""), `(symbol "X" (pin_names (offset 0)) (symbol "X_1_1" ${broches}))`);
    expect(textes(dehors, "Broches").map((t) => t.slice(0, 5))).toEqual([
      ["A", 96.5, 49.7, 0, "center"], ["1", 96.5, 51.08, 0, "center"], ["B", 99.7, 46.5, -90, "center"], ["2", 101.08, 46.5, -90, "center"],
    ]);
    const dedans = sch(symbole("X", ""), `(symbol "X" (pin_names (offset 1)) (symbol "X_1_1" ${broches}))`);
    expect(textes(dedans, "Broches").map((t) => t.slice(0, 5))).toEqual([
      ["A", 99, 50, 0, "start"], ["1", 96.5, 49.7, 0, "center"], ["B", 100, 49, -90, "end"], ["2", 99.7, 46.5, -90, "center"],
    ]);
  });
});

describe("le détail du circuit", () => {
  const pastille = (suite: string) => `(footprint "E" (at 0 0) (layer "F.Cu") (property "Reference" "J1") (pad ${suite}))`;

  it("empile les couches dans l'ordre, chacune sa couleur", () => {
    const sur = ["F.Fab", "Edge.Cuts", "F.SilkS", "F.Cu", "In1.Cu", "In2.Cu", "B.Cu", "B.SilkS"].map((c) => `(segment (start 1 2) (end 3 4) (width 1) (layer "${c}"))`);
    const k = pcb(sur.join("") + pastille(`"1" thru_hole circle (at 0 0) (size 2 2) (drill 1) (layers "*.Cu")`));
    expect(k.scene.couches.map((c) => [c.nom, c.couleur, c.visible])).toEqual([
      ["F.Fab", "text-dim", false], ["B.SilkS", "serie-7", true], ["B.Cu", "serie-1", true], ["In2.Cu", "serie-4", true], ["In1.Cu", "serie-4", true],
      ["F.Cu", "serie-8", true], ["Traversants", "serie-3", true], ["F.SilkS", "text-dim", true], ["Perçages", "surface-1", true],
      ["Numéros des pastilles", "surface-1", true], ["Edge.Cuts", "text", true],
    ]);
    expect(traits(k, "F.Cu")).toEqual([[1, 2, 3, 4]]);
    expect(k.uuid).toBe("carte");
  });

  it("se passe de ce qui manque", () => {
    expect(lireKicad(`(kicad_pcb (footprint "E" (property "Reference" "J1")))`).composants).toEqual([{ ref: "J1", valeur: "", empreinte: "E" }]);
    expect(pcb(pastille(`"1" smd rect (at 0 0) (size 1 1)`)).scene.traits).toEqual([]);
    // Une propriété sans place ne s'écrit pas.
    expect(pcb(`(footprint "E" (at 0 0) (property "Notice" "x" (layer "F.Fab")))`).scene.textes).toEqual([]);
  });

  it("arrondit les coins d'une pastille et d'un trou", () => {
    const coins = (suite: string, couche: string) => {
      const [p] = traits(pcb(pastille(suite)), couche);
      const n = p.length / 4;
      return n === 2 ? p : [0, 1, 2, 3].map((i) => [...p.slice(i * n, i * n + 2), ...p.slice((i + 1) * n - 2, (i + 1) * n)]);
    };
    expect(coins(`"1" smd rect (at 5 5) (size 2 1) (layers "F.Cu")`, "F.Cu")).toEqual([4, 4.5, 6, 4.5, 6, 5.5, 4, 5.5]);
    expect(coins(`"1" smd roundrect (at 0 0) (size 4 2) (layers "F.Cu") (roundrect_rratio 0.25)`, "F.Cu")).toEqual([
      [2, 0.5, 1.5, 1], [-1.5, 1, -2, 0.5], [-2, -0.5, -1.5, -1], [1.5, -1, 2, -0.5],
    ]);
    expect(coins(`"1" thru_hole oval (at 0 0) (size 4 2) (drill oval 2 1) (layers "*.Cu")`, "Perçages")).toEqual([
      [1, 0, 0.5, 0.5], [-0.5, 0.5, -1, 0], [-1, 0, -0.5, -0.5], [0.5, -0.5, 1, 0],
    ]);
  });

  it("lit l'arc et le trait de KiCad 5, qui ont tous deux un angle", () => {
    const k = pcb(`(gr_arc (start 10 20) (end 10 23) (angle 90) (layer "Edge.Cuts") (width 0.1)) (gr_line (start 1 2) (end 3 4) (angle 90) (layer "Edge.Cuts") (width 0.1))`);
    const [arc, trait] = traits(k, "Edge.Cuts");
    expect([...arc.slice(0, 2), ...arc.slice(-2)]).toEqual([10, 23, 7, 20]);
    expect(bornes(arc)).toEqual([7, 10, 20, 23]);
    expect(trait).toEqual([1, 2, 3, 4]);
  });
});

describe("l'arc par trois points, partout", () => {
  it("part, passe et finit où il faut", () => {
    for (const [cx, cy] of [[0, 0], [7, -3], [-20, 45]])
      for (const depart of [-170, -30, 20, 100])
        for (const tour of [-300, -100, 60, 250]) {
          const sur = (a: number) => [cx + 5 * Math.cos((a * Math.PI) / 180), cy + 5 * Math.sin((a * Math.PI) / 180)];
          const p = arc3(sur(depart), sur(depart + tour / 3), sur(depart + tour));
          const paires = Array.from({ length: p.length / 2 }, (_, i) => p.slice(2 * i, 2 * i + 2));
          for (const [x, y] of paires) expect(Math.hypot(x - cx, y - cy)).toBeCloseTo(5);
          const longueur = paires.slice(1).reduce((s, [x, y], i) => s + Math.hypot(x - paires[i][0], y - paires[i][1]), 0);
          expect(Math.abs(longueur - (5 * Math.abs(tour) * Math.PI) / 180)).toBeLessThan(0.1);
          expect([...paires[0], ...paires[paires.length - 1]].map(rond)).toEqual([...sur(depart), ...sur(depart + tour)].map(rond));
        }
  });
});
