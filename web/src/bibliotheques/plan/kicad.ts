// Lit un schéma (.kicad_sch) ou un circuit imprimé (.kicad_pcb) de KiCad 6 et
// plus en une scène, avec ses composants et ses feuilles.

import { langue, traducteur } from "../../langues/petit";
import en from "./plan.en.json";
import { IDENTITE, type Matrice, type Scene, type Texte, type Trait, arc, composer, rotation, sceneVide, transformer } from "./scene";

const { texte: dire, accord } = traducteur({ en });

export interface Composant {
  ref: string;
  valeur: string;
  empreinte: string;
}
export interface Feuille {
  nom: string;
  /** Relatif au dossier du schéma qui la contient. */
  fichier: string;
  uuid: string;
  /** Le `ref` de son cadre dans la scène. */
  ref: string;
}
export interface Kicad {
  sorte: "schema" | "pcb";
  uuid: string;
  scene: Scene;
  composants: Composant[];
  feuilles: Feuille[];
}

// --- Les parenthèses de KiCad ----------------------------------------------------

/** `(nom valeur… (enfant …)…)` */
interface Noeud {
  nom: string;
  valeurs: string[];
  enfants: Noeud[];
}

const ECHAPPES: Record<string, string> = { n: "\n", t: "\t", r: "" };

function lireNoeuds(texte: string): Noeud {
  const pile: Noeud[] = [{ nom: "", valeurs: [], enfants: [] }];
  let neuf = false;
  for (const [mot, chaine] of texte.matchAll(/"((?:[^"\\]|\\[^])*)"|[()]|[^\s()"]+/g)) {
    const haut = pile[pile.length - 1];
    if (mot === "(") {
      const n = { nom: "", valeurs: [], enfants: [] };
      haut.enfants.push(n);
      pile.push(n);
      neuf = true;
      continue;
    }
    if (mot === ")") {
      if (pile.length === 1) throw new Error(dire("Ce fichier KiCad est abîmé : une parenthèse de trop."));
      pile.pop();
    } else if (neuf) haut.nom = mot;
    else haut.valeurs.push(chaine?.replace(/\\([^])/g, (_, c: string) => ECHAPPES[c] ?? c) ?? mot);
    neuf = false;
  }
  if (pile.length > 1) throw new Error(dire("Ce fichier KiCad est incomplet : il s'arrête au milieu."));
  return pile[0];
}

const enfant = (n: Noeud | undefined, nom: string) => n?.enfants.find((e) => e.nom === nom);
const tous = (n: Noeud, nom: string) => n.enfants.filter((e) => e.nom === nom);
const mot = (n: Noeud | undefined, nom: string) => enfant(n, nom)?.valeurs[0] ?? "";
const nombres = (n: Noeud | undefined, nom: string) => (enfant(n, nom)?.valeurs ?? []).map(Number);
/** Le point nommé `nom` ; l'origine s'il manque. */
const point = (n: Noeud, nom: string): [number, number] => {
  const [x = 0, y = 0] = nombres(n, nom);
  return [x, y];
};
const angleDe = (n: Noeud) => nombres(n, "at")[2] || 0;
/** `hide` seul (KiCad 6 et 7) ou `(hide yes)`. */
const cache = (n: Noeud | undefined): boolean => n !== undefined && (n.valeurs.includes("hide") || (enfant(n, "hide") !== undefined && mot(n, "hide") !== "no"));
const texteCache = (n: Noeud) => cache(n) || cache(enfant(n, "effects"));
const sommets = (n: Noeud) => (enfant(n, "pts")?.enfants ?? []).flatMap((p) => (p.nom === "arc" ? arc3(point(p, "start"), point(p, "mid"), point(p, "end")) : p.valeurs.map(Number)));
const propriete = (n: Noeud, nom: string) => tous(n, "property").find((p) => p.valeurs[0] === nom);

/** L'arc qui part d'un point, passe par le deuxième et finit au troisième. */
export function arc3([ax, ay]: number[], [bx, by]: number[], [cx, cy]: number[]): number[] {
  const d = 2 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
  if (Math.abs(d) < 1e-9) return [ax, ay, cx, cy];
  const [a, b, c] = [ax * ax + ay * ay, bx * bx + by * by, cx * cx + cy * cy];
  const x = (a * (by - cy) + b * (cy - ay) + c * (ay - by)) / d;
  const y = (a * (cx - bx) + b * (ax - cx) + c * (bx - ax)) / d;
  const [a0, am, a1] = [[ax, ay], [bx, by], [cx, cy]].map(([px, py]) => (Math.atan2(py - y, px - x) * 180) / Math.PI);
  const tour = (v: number) => ((v % 360) + 360) % 360;
  const [milieu, fin] = [tour(am - a0), tour(a1 - a0)];
  const r = Math.hypot(ax - x, ay - y);
  return arc(x, y, r, r, a0, a0 + (milieu < fin ? fin : fin - 360));
}

/** La forme d'un nœud `rectangle`, `gr_line`, `fp_circle`… ; `null` : une autre. */
function forme(n: Noeud): { points: number[]; ferme: boolean } | null {
  const debut = point(n, "start");
  const fin = point(n, "end");
  switch (n.nom.replace(/^(gr|fp)_/, "")) {
    case "line":
      return { points: [...debut, ...fin], ferme: false };
    case "rect":
    case "rectangle":
      return { points: [...debut, fin[0], debut[1], ...fin, debut[0], fin[1]], ferme: true };
    case "circle": {
      const c = point(n, "center");
      const r = nombres(n, "radius")[0] ?? Math.hypot(fin[0] - c[0], fin[1] - c[1]);
      return { points: arc(...c, r, r, 0, 360), ferme: true };
    }
    case "arc":
      return { points: arc3(debut, point(n, "mid"), fin), ferme: false };
    case "poly":
    case "polyline":
      return { points: sommets(n), ferme: n.nom.endsWith("poly") };
    case "bezier":
    case "curve":
      return { points: bezier(sommets(n)), ferme: false };
    default:
      return null;
  }
}

const PAS_BEZIER = 24;
function bezier(p: number[]): number[] {
  if (p.length < 8) return p;
  return Array.from({ length: PAS_BEZIER + 1 }, (_, i) => {
    const t = i / PAS_BEZIER;
    const u = 1 - t;
    const poids = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t];
    return [0, 1].map((k) => poids.reduce((s, w, j) => s + w * p[2 * j + k], 0));
  }).flat();
}

const plein = (n: Noeud) => {
  const f = enfant(n, "fill");
  return ["solid", "outline", "background", "color", "yes"].includes(mot(f, "type") || (f?.valeurs[0] ?? ""));
};
const epaisseur = (n: Noeud, defaut: number) => nombres(enfant(n, "stroke"), "width")[0] || nombres(n, "width")[0] || defaut;

/** Ce qui suit le nom du cuivre dans celui de ses plans. */
const PLANS = ", plans";

// --- Les textes ---------------------------------------------------------------------

/** La taille d'un texte de KiCad est celle de ses capitales. */
const CAPITALE = 1.3;
const INTERLIGNE = 1.25;
const tailleDe = (n: Noeud) => (nombres(enfant(enfant(n, "effects"), "font"), "size")[0] || 1.27) * CAPITALE;
const cadrage = (n: Noeud): Pick<Texte, "ancre" | "ligne"> => {
  const j = enfant(enfant(n, "effects"), "justify")?.valeurs ?? [];
  return {
    ancre: j.includes("left") ? "start" : j.includes("right") ? "end" : "center",
    ligne: j.includes("top") ? "top" : j.includes("bottom") ? "alphabetic" : "middle",
  };
};
/** Les signes que KiCad écrit en toutes lettres dans un nom. */
const SIGNES: Record<string, string> = { slash: "/", backslash: "\\", colon: ":", lt: "<", gt: ">", dblquote: '"', space: " ", brace: "{" };
/** « ~{RESET} » : un trait au-dessus de chaque lettre. */
const lisible = (t: string) =>
  t.replace(/(?<!~)\{(\w+)\}/g, (tel, nom: string) => SIGNES[nom] ?? tel).replace(/~\{([^}]*)\}/g, (_, x: string) => [...x].map((c) => `${c}\u0305`).join(""));

/** Un texte se lit de gauche à droite ou de bas en haut. */
function redresser(t: Texte): Texte {
  const a = ((((t.angle ?? 0) % 360) + 540) % 360) - 180;
  if (a > -91 && a < 89) return { ...t, angle: a };
  const inverse = { start: "end", center: "center", end: "start" } as const;
  return { ...t, angle: a > 0 ? a - 180 : a + 180, ancre: inverse[t.ancre ?? "start"] };
}

/** Le nom d'une couche tel qu'on le lit ; celles de KiCad gardent le leur. */
function nomDeCouche(nom: string): string {
  const cuivre = nom.endsWith(PLANS) ? nom.slice(0, -PLANS.length) : null;
  return cuivre === null ? dire(nom) : dire("{couche}, plans", { couche: cuivre });
}

/** Ce qui remplit une scène couche par couche, sans dépasser ce qui se dessine. */
class Dessin {
  scene = sceneVide();
  private rangs = new Map<string, number>();
  private coupe = false;
  constructor(
    couches: [nom: string, couleur: string, visible?: boolean, opacite?: number][],
    private max: number,
  ) {
    this.scene.unite = "mm";
    couches.forEach(([nom, couleur, visible = true, opacite], i) => {
      this.rangs.set(nom, i);
      this.scene.couches.push({ nom, couleur, visible, ...(opacite && { opacite }) });
    });
  }
  trait(couche: string, points: number[], plus: Partial<Trait> = {}) {
    if (this.scene.traits.length >= this.max) this.coupe = true;
    else this.scene.traits.push({ couche: this.rangs.get(couche)!, points, ...plus });
  }
  /** Un texte, une ligne sous l'autre. */
  texte(couche: string, texte: string, t: Omit<Texte, "couche" | "texte">) {
    const lignes = lisible(texte).split("\n");
    const droit = redresser({ ...t, couche: this.rangs.get(couche)!, texte: "" });
    const [, , c, d] = rotation(droit.angle!);
    const avant = droit.ligne === "top" ? 0 : droit.ligne === "middle" ? (lignes.length - 1) / 2 : lignes.length - 1;
    lignes.forEach((l, i) => {
      const saut = (i - avant) * t.taille * INTERLIGNE;
      if (l.trim()) this.scene.textes.push({ ...droit, texte: l, x: t.x + c * saut, y: t.y + d * saut });
    });
  }
  /** La scène, sans les couches où il n'y a rien. */
  finir(): Scene {
    const { scene } = this;
    if (this.coupe) scene.remarques.push(accord(this.max, "Le dessin est coupé à {n} trait.", "Le dessin est coupé à {n} traits."));
    const objets = [...scene.traits, ...scene.textes];
    const servies = new Set(objets.map((o) => o.couche));
    const rangs = scene.couches.map((_, i) => [...servies].filter((c) => c < i).length);
    for (const o of objets) o.couche = rangs[o.couche];
    scene.couches = scene.couches.filter((_, i) => servies.has(i)).map((c) => ({ ...c, nom: nomDeCouche(c.nom) }));
    return scene;
  }
}

// --- Le schéma -------------------------------------------------------------------------

/** Le trait par défaut d'un schéma : 6 millièmes de pouce. */
const TRAIT = 0.1524;
/** La largeur d'une lettre, à peu près, pour le cadre d'une étiquette. */
const LETTRE = 0.6;

function schema(racine: Noeud, chemin: string, max: number): Kicad {
  const d = new Dessin(
    [
      ["Fonds", "surface-2"],
      ["Fils", "serie-6"],
      ["Bus", "serie-1"],
      ["Symboles", "text"],
      ["Broches", "text-dim"],
      ["Étiquettes", "serie-2"],
      ["Repères et valeurs", "text"],
      ["Feuilles", "serie-7"],
      ["Notes", "text-dim"],
    ],
    max,
  );
  const composants = new Map<string, Composant>();
  const feuilles: Feuille[] = [];
  const symboles = new Map((enfant(racine, "lib_symbols")?.enfants ?? []).map((s) => [s.valeurs[0], s]));

  const etiquette = (n: Noeud, cadre: boolean, a = -angleDe(n)) => {
    const [x, y] = point(n, "at");
    const taille = tailleDe(n);
    const texte = n.valeurs[0];
    const m = composer([1, 0, 0, 1, x, y], rotation(a));
    const [dx, dy] = transformer(m, cadre ? [taille * 0.6, 0] : [0, -taille * 0.25]);
    if (cadre) {
      const [l, h] = [(lisible(texte).replace(/\u0305/g, "").length * LETTRE + 1.2) * taille, taille * 0.75];
      d.trait("Étiquettes", transformer(m, [0, 0, h * 0.7, -h, l, -h, l, h, h * 0.7, h]), { ferme: true, largeur: TRAIT });
    }
    // Au-dessus du fil, que le texte aille vers la droite ou vers la gauche.
    const [px, py] = cadre || (a % 360) > -180 ? [dx, dy] : transformer(m, [0, taille * 0.25]);
    d.texte("Étiquettes", texte, { x: px, y: py, angle: a, taille, ancre: "start", ligne: cadre ? "middle" : "alphabetic" });
  };

  for (const n of racine.enfants) {
    switch (n.nom) {
      case "wire":
        d.trait("Fils", sommets(n), { largeur: epaisseur(n, TRAIT) });
        break;
      case "bus":
        d.trait("Bus", sommets(n), { largeur: epaisseur(n, TRAIT * 2) });
        break;
      case "bus_entry": {
        const [[x, y], [l, h]] = [point(n, "at"), point(n, "size")];
        d.trait("Fils", [x, y, x + l, y + h], { largeur: TRAIT });
        break;
      }
      case "junction": {
        const r = (nombres(n, "diameter")[0] || 0.9) / 2;
        d.trait("Fils", arc(...point(n, "at"), r, r, 0, 360), { plein: true });
        break;
      }
      case "no_connect": {
        const [x, y] = point(n, "at");
        for (const s of [1, -1]) d.trait("Broches", [x - 0.6, y - 0.6 * s, x + 0.6, y + 0.6 * s], { largeur: TRAIT });
        break;
      }
      case "label":
      case "global_label":
      case "hierarchical_label":
        etiquette(n, n.nom !== "label");
        break;
      case "text": {
        const [x, y] = point(n, "at");
        d.texte("Notes", n.valeurs[0], { x, y, angle: -angleDe(n), taille: tailleDe(n), ...cadrage(n) });
        break;
      }
      case "text_box": {
        const [[x, y], [l, h]] = [point(n, "at"), point(n, "size")];
        const taille = tailleDe(n);
        d.trait("Notes", [x, y, x + l, y, x + l, y + h, x, y + h], { ferme: true, largeur: TRAIT });
        d.texte("Notes", n.valeurs[0], { x: x + taille / 2, y: y + taille / 2, taille, ancre: "start", ligne: "top" });
        break;
      }
      case "sheet":
        feuilles.push(feuille(n, d, etiquette));
        break;
      case "symbol":
        symbole(n);
        break;
      case "image":
        if (!d.scene.remarques.length) d.scene.remarques.push(dire("Les images du schéma ne sont pas montrées."));
        break;
      default: {
        const f = forme(n);
        if (f) d.trait("Notes", f.points, { ferme: f.ferme, largeur: epaisseur(n, TRAIT) });
      }
    }
  }
  return { sorte: "schema", uuid: mot(racine, "uuid"), scene: d.finir(), composants: [...composants.values()], feuilles };

  function symbole(n: Noeud) {
    const lib = symboles.get(mot(n, "lib_name") || mot(n, "lib_id"));
    const ici = (enfant(n, "instances")?.enfants ?? []).flatMap((p) => p.enfants).find((p) => p.valeurs[0] === chemin);
    const repere = mot(ici, "reference") || (propriete(n, "Reference")?.valeurs[1] ?? "");
    // « #PWR01 » : une alimentation, pas un composant.
    const ref = repere.startsWith("#") || repere === "" ? undefined : repere;
    const valeur = propriete(n, "Value")?.valeurs[1] ?? "";
    if (ref && mot(n, "in_bom") !== "no" && !composants.has(ref)) composants.set(ref, { ref, valeur, empreinte: propriete(n, "Footprint")?.valeurs[1] ?? "" });

    const [x, y] = point(n, "at");
    const miroir: Matrice = { x: [1, 0, 0, -1, 0, 0] as Matrice, y: [-1, 0, 0, 1, 0, 0] as Matrice }[mot(n, "mirror")] ?? IDENTITE;
    const tourne = composer(miroir, rotation(-angleDe(n)));
    // L'axe y d'un symbole monte ; celui du schéma descend.
    const m = composer([1, 0, 0, 1, x, y], composer(tourne, [1, 0, 0, -1, 0, 0]));

    const unite = mot(n, "unit") || "1";
    const parties = (lib ? tous(lib, "symbol") : []).map((p) => {
      const [, u = "", s = ""] = /_(\d+)_(\d+)$/.exec(p.valeurs[0]) ?? [];
      return { u, s, enfants: p.enfants };
    });
    // « U2B » : la deuxième partie d'un composant qui en a plusieurs.
    const lettre = parties.some((p) => Number(p.u) > 1) ? String.fromCharCode(64 + Number(unite)) : "";

    for (const p of tous(n, "property")) {
      if (texteCache(p)) continue;
      const [px, py] = point(p, "at");
      const { ancre, ligne } = cadrage(p);
      // Le texte suit le sens du symbole, sans jamais être à l'envers.
      const [dx, dy] = transformer(tourne, angleDe(p) % 180 ? [0, -1] : [1, 0]);
      d.texte("Repères et valeurs", p.valeurs[0] === "Reference" ? repere + lettre : p.valeurs[1], { x: px, y: py, angle: (Math.atan2(dy, dx) * 180) / Math.PI, taille: tailleDe(p), ancre, ligne, ref });
    }
    if (!lib) {
      const cote = 2.54;
      d.trait("Symboles", [x - cote, y - cote, x + cote, y - cote, x + cote, y + cote, x - cote, y + cote], { ferme: true, largeur: TRAIT, ref });
      return;
    }
    const style = mot(n, "body_style") || mot(n, "convert") || "1";
    for (const { u, s, enfants } of parties) {
      if (![unite, "0"].includes(u) || ![style, "0"].includes(s)) continue;
      for (const e of enfants) {
        if (e.nom === "pin") broche(e, lib, m, ref);
        else if (e.nom === "text") {
          const [tx, ty] = transformer(m, point(e, "at"));
          const [ux, uy] = transformer(tourne, transformer(rotation(-angleDe(e) / 10), [1, 0]));
          d.texte("Symboles", e.valeurs[0], { x: tx, y: ty, angle: (Math.atan2(uy, ux) * 180) / Math.PI, taille: tailleDe(e), ...cadrage(e), ref });
        } else {
          const f = forme(e);
          if (!f) continue;
          const points = transformer(m, f.points);
          if (plein(e)) d.trait(mot(enfant(e, "fill"), "type") === "background" ? "Fonds" : "Symboles", points, { plein: true, ref });
          d.trait("Symboles", points, { ferme: f.ferme, largeur: epaisseur(e, TRAIT), ref });
        }
      }
    }
  }

  function broche(p: Noeud, lib: Noeud, m: Matrice, ref: string | undefined) {
    if (cache(p)) return;
    const [x, y] = point(p, "at");
    const longueur = nombres(p, "length")[0] ?? 0;
    const [ux, uy] = rotation(angleDe(p));
    const [ax, ay, bx, by] = transformer(m, [x, y, x + ux * longueur, y + uy * longueur]);
    d.trait("Broches", [ax, ay, bx, by], { largeur: TRAIT, ref });
    d.scene.accroches.push(ax, ay);
    // Vers le corps du symbole, dans le schéma.
    const [ox, oy] = transformer(m, [0, 0]);
    const [vx, vy] = transformer(m, [ux, uy]).map((v, i) => v - [ox, oy][i]);
    const angle = (Math.atan2(vy, vx) * 180) / Math.PI;
    // Au-dessus d'une broche couchée, à gauche d'une broche debout.
    const debout = Math.abs(vx) < 0.5;
    const cote = (n: number): [number, number] => (debout ? [-n, 0] : [0, -n]);
    const [nom, numero] = [enfant(p, "name"), enfant(p, "number")];
    const noms = enfant(lib, "pin_names");
    const retrait = nombres(noms, "offset")[0] ?? 0.508;
    if (nom && nom.valeurs[0] !== "~" && !cache(noms) && !texteCache(nom)) {
      const taille = tailleDe(nom);
      if (retrait > 0) d.texte("Broches", nom.valeurs[0], { x: bx + vx * retrait, y: by + vy * retrait, angle, taille, ancre: "start", ligne: "middle", ref });
      else {
        const [cx, cy] = cote(0.3);
        d.texte("Broches", nom.valeurs[0], { x: (ax + bx) / 2 + cx, y: (ay + by) / 2 + cy, angle, taille, ancre: "center", ligne: "alphabetic", ref });
      }
    }
    if (numero && longueur > 0 && !cache(enfant(lib, "pin_numbers")) && !texteCache(numero)) {
      const taille = tailleDe(numero) * 0.8;
      const [cx, cy] = cote(retrait > 0 ? 0.3 : -0.3 - taille * 0.75);
      d.texte("Broches", numero.valeurs[0], { x: (ax + bx) / 2 + cx, y: (ay + by) / 2 + cy, angle, taille, ancre: "center", ligne: "alphabetic", ref });
    }
  }
}

function feuille(n: Noeud, d: Dessin, etiquette: (n: Noeud, cadre: boolean, a: number) => void): Feuille {
  const [[x, y], [l, h]] = [point(n, "at"), point(n, "size")];
  // « Sheet name » et « Sheet file » avant KiCad 7.
  const [nom, fichier] = ["name", "file"].map((q) => propriete(n, `Sheet${q}`) ?? propriete(n, `Sheet ${q}`));
  const uuid = mot(n, "uuid");
  const ref = `feuille:${uuid}`;
  d.trait("Fonds", [x, y, x + l, y, x + l, y + h, x, y + h], { plein: true, ref });
  d.trait("Feuilles", [x, y, x + l, y, x + l, y + h, x, y + h], { ferme: true, largeur: TRAIT * 1.5, ref });
  for (const p of [nom, fichier]) {
    if (!p || texteCache(p)) continue;
    const [px, py] = point(p, "at");
    d.texte("Feuilles", p.valeurs[1], { x: px, y: py, angle: -angleDe(p), taille: tailleDe(p), ...cadrage(p), ref });
  }
  // L'angle d'une entrée regarde dehors ; son nom s'écrit dedans.
  for (const p of tous(n, "pin")) etiquette(p, true, 180 - angleDe(p));
  return { nom: nom?.valeurs[1] ?? "", fichier: fichier?.valeurs[1] ?? "", uuid, ref };
}

// --- Le circuit imprimé -------------------------------------------------------------------

const EXTERNES: Record<string, string> = { "F.Cu": "serie-8", "B.Cu": "serie-1", "F.SilkS": "text-dim", "B.SilkS": "serie-7", "Edge.Cuts": "text" };
/** Les noms d'aujourd'hui dits comme hier. */
const NOMS: Record<string, string> = { "F.Silkscreen": "F.SilkS", "B.Silkscreen": "B.SilkS" };
/** La couche des plans de masse d'un cuivre. */
const plansDe = (couche: string) => couche + PLANS;

function pcb(racine: Noeud, max: number): Kicad {
  const declarees = (enfant(racine, "layers")?.enfants ?? []).map((c) => c.valeurs[0]);
  const cuivres = declarees.filter((c) => c.endsWith(".Cu"));
  const internes = cuivres.filter((c) => !(c in EXTERNES)).reverse();
  const cuivre = (c: string): [string, string, boolean?, number?][] => {
    const couleur = EXTERNES[c] ?? "serie-4";
    return [[plansDe(c), couleur, true, 0.3], [c, couleur]];
  };
  const d = new Dessin(
    [
      // Une couche nommée deux fois a la place et la couleur de la dernière.
      ...declarees.map((c): [string, string, boolean] => [c, "text-dim", false]),
      ["B.SilkS", "serie-7"],
      ...["B.Cu", ...internes, "F.Cu"].flatMap(cuivre),
      ["Traversants", "serie-3"],
      ["F.SilkS", "text-dim"],
      ["Perçages", "surface-1"],
      ["Numéros des pastilles", "surface-1"],
      ["Edge.Cuts", "text"],
    ],
    max,
  );
  const connues = new Set(d.scene.couches.map((c) => c.nom));
  const couche = (n: Noeud) => {
    const c = mot(n, "layer");
    return NOMS[c] ?? c;
  };
  const composants: Composant[] = [];

  const graphique = (n: Noeud, m: Matrice, ref?: string) => {
    const c = couche(n);
    const f = ancienArc(n) ?? forme(n);
    if (!f || !connues.has(c)) return;
    const points = transformer(m, f.points);
    if (plein(n)) d.trait(c, points, { plein: true, ref });
    d.trait(c, points, { ferme: f.ferme, largeur: epaisseur(n, 0), ref });
    if (c === "Edge.Cuts") d.scene.accroches.push(...(n.nom.endsWith("circle") ? transformer(m, point(n, "center")) : f.ferme ? points : [...points.slice(0, 2), ...points.slice(-2)]));
  };
  const texte = (n: Noeud, contenu: string, m: Matrice, ref?: string) => {
    if (texteCache(n) || !connues.has(couche(n))) return;
    const [x, y] = transformer(m, point(n, "at"));
    d.texte(couche(n), contenu, { x, y, angle: -angleDe(n), taille: tailleDe(n), ...cadrage(n), ref });
  };
  const percer = (n: Noeud, m: Matrice, ref?: string, nu = false) => {
    const p = enfant(n, "drill");
    const [a = 0, b = a] = (p?.valeurs ?? []).map(Number).filter((v) => !Number.isNaN(v));
    if (a <= 0) return;
    const trou = transformer(m, arrondi(a, b, Math.min(a, b) / 2));
    d.trait("Perçages", trou, { plein: true, ref });
    if (!nu) return;
    // Un trou sans cuivre est un bord de la carte.
    d.trait("Edge.Cuts", trou, { ferme: true, ref });
    d.scene.accroches.push(m[4], m[5]);
  };

  for (const n of racine.enfants) {
    switch (n.nom) {
      case "segment":
      case "arc": {
        const [a, b] = [point(n, "start"), point(n, "end")];
        if (connues.has(couche(n))) d.trait(couche(n), n.nom === "arc" ? arc3(a, point(n, "mid"), b) : [...a, ...b], { largeur: epaisseur(n, 0) });
        break;
      }
      case "via": {
        const [x, y] = point(n, "at");
        const r = nombres(n, "size")[0] / 2;
        d.trait("Traversants", arc(x, y, r, r, 0, 360), { plein: true });
        percer(n, [1, 0, 0, 1, x, y]);
        break;
      }
      case "zone":
        for (const p of tous(n, "filled_polygon")) {
          const c = mot(p, "layer") || mot(n, "layer");
          if (cuivres.includes(c)) d.trait(plansDe(c), sommets(p), { plein: true });
        }
        break;
      case "gr_text":
        texte(n, n.valeurs[0], IDENTITE);
        break;
      case "footprint":
      case "module":
        empreinte(n);
        break;
      default:
        graphique(n, IDENTITE);
    }
  }
  return { sorte: "pcb", uuid: mot(racine, "uuid"), scene: d.finir(), composants, feuilles: [] };

  function empreinte(n: Noeud) {
    // KiCad 7 et avant : fp_text reference ; depuis : property "Reference".
    const ecrits = [...tous(n, "property"), ...tous(n, "fp_text")];
    const champ = (nom: string) => ecrits.find((t) => t.valeurs[0].toLowerCase() === nom)?.valeurs[1] ?? "";
    const [ref, valeur] = [champ("reference"), champ("value")];
    const composant = ref !== "" && ref !== "REF**";
    if (composant && !enfant(n, "attr")?.valeurs.includes("exclude_from_bom")) composants.push({ ref, valeur, empreinte: n.valeurs[0] });
    const nomme = composant ? ref : undefined;
    const [x, y] = point(n, "at");
    const m = composer([1, 0, 0, 1, x, y], rotation(-angleDe(n)));
    for (const e of n.enfants) {
      if (e.nom === "pad") pastille(e, m, nomme);
      else if (e.nom === "fp_text" || e.nom === "property") {
        if (enfant(e, "at")) texte(e, e.valeurs[1].replace(/\$\{REFERENCE\}/g, ref).replace(/\$\{VALUE\}/g, valeur), m, nomme);
      } else graphique(e, m, nomme);
    }
  }

  function pastille(p: Noeud, m: Matrice, ref?: string) {
    const [x, y] = transformer(m, point(p, "at"));
    // L'angle d'une pastille est celui du circuit, pas de son empreinte.
    const ici = composer([1, 0, 0, 1, x, y], rotation(-angleDe(p)));
    const [l, h] = point(p, "size");
    const couches = enfant(p, "layers")?.valeurs ?? [];
    const faces = ["F.Cu", "B.Cu"].filter((c) => couches.some((v) => v === c || v === "*.Cu" || v === "F&B.Cu"));
    const [numero, sorte, silhouette] = p.valeurs;
    if (faces.length && sorte !== "np_thru_hole") {
      const c = faces.length === 2 ? "Traversants" : faces[0];
      const rayon = { circle: 0.5, oval: 0.5, roundrect: nombres(p, "roundrect_rratio")[0] ?? 0.25 }[silhouette] ?? 0;
      d.trait(c, transformer(ici, arrondi(l, silhouette === "circle" ? l : h, rayon * Math.min(l, h))), { plein: true, ref });
      for (const e of enfant(p, "primitives")?.enfants ?? []) {
        const f = forme(e);
        if (f) d.trait(c, transformer(ici, f.points), { plein: f.ferme, largeur: epaisseur(e, 0), ref });
      }
      d.scene.accroches.push(x, y);
      d.texte("Numéros des pastilles", numero, { x, y, angle: 0, taille: Math.min(l, h) * 0.5, ancre: "center", ligne: "middle", ref });
    }
    percer(p, ici, ref, sorte === "np_thru_hole");
  }
}

/** L'arc de KiCad 5 : son centre, son départ et son angle. */
function ancienArc(n: Noeud): { points: number[]; ferme: boolean } | null {
  const [angle] = nombres(n, "angle");
  if (!n.nom.endsWith("_arc") || angle === undefined) return null;
  const [[cx, cy], [x, y]] = [point(n, "start"), point(n, "end")];
  const r = Math.hypot(x - cx, y - cy);
  const a0 = (Math.atan2(y - cy, x - cx) * 180) / Math.PI;
  return { points: arc(cx, cy, r, r, a0, a0 + angle), ferme: false };
}

/** Un rectangle centré sur l'origine, aux coins arrondis de `r`. */
function arrondi(l: number, h: number, r: number): number[] {
  const [x, y] = [l / 2 - r, h / 2 - r];
  if (r === 0) return [-x, -y, x, -y, x, y, -x, y];
  return [[x, y, 0], [-x, y, 90], [-x, -y, 180], [x, -y, 270]].flatMap(([cx, cy, a]) => arc(cx, cy, r, r, a, a + 90));
}

// --- Le fichier -----------------------------------------------------------------------------

const MAX_TRAITS = 400_000;

/** Lit un fichier de KiCad ; lève une erreur en français. `chemin` est celui de
 * la feuille dans le projet (« /uuid/uuid ») : il dit ses repères. */
export function lireKicad(texte: string, chemin = "", maxTraits = MAX_TRAITS): Kicad {
  if (/^EESchema Schematic/.test(texte)) throw new Error(dire("Ce schéma vient de KiCad 5 : ouvre-le et enregistre-le avec KiCad 6 ou plus."));
  const [racine] = lireNoeuds(texte).enfants;
  if (racine?.nom === "kicad_sch") return schema(racine, chemin || `/${mot(racine, "uuid")}`, maxTraits);
  if (racine?.nom === "kicad_pcb") return pcb(racine, maxTraits);
  throw new Error(dire("Ce fichier n'est ni un schéma ni un circuit de KiCad."));
}

/** « R2 » avant « R10 ». */
const parRepere = (a: string, b: string) => a.localeCompare(b, langue(), { numeric: true });

/** La nomenclature : une ligne par valeur et empreinte. */
export function nomenclature(composants: Composant[]) {
  const groupes = new Map<string, { composant: Composant; refs: string[] }>();
  for (const c of [...composants].sort((a, b) => parRepere(a.ref, b.ref))) {
    const cle = JSON.stringify([c.valeur, c.empreinte]);
    const g = groupes.get(cle);
    if (g) g.refs.push(c.ref);
    else groupes.set(cle, { composant: c, refs: [c.ref] });
  }
  const colonnes = [dire("Repères"), dire("Quantité"), dire("Valeur"), dire("Empreinte")];
  const [reperes, quantite, valeur, empreinte] = colonnes;
  return {
    colonnes,
    lignes: [...groupes.values()].map(({ composant: c, refs }) => ({
      [reperes]: refs.join(", "),
      [quantite]: refs.length,
      [valeur]: c.valeur,
      [empreinte]: c.empreinte,
    })),
  };
}
