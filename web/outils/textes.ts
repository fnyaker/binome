// Les textes en dur de l'interface (docs/langues.md) : les repérer, les mettre
// dans `tr`, et tenir les catalogues à jour. Lancé par Node, sans compilation :
//   node outils/textes.ts liste|remplacer|manquants|ajouter|verifier|reste …

import { existsSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

type Traduction = string | Record<string, string>;
type Catalogue = Record<string, Traduction>;

/** Un texte en dur ; `automatique` : `remplacer` sait le mettre dans `tr`. */
export interface Repere {
  texte: string;
  ligne: number;
  automatique: boolean;
}

interface Changement {
  debut: number;
  fin: number;
  neuf: string;
}

// ————— Ce qui est un texte, et où —————

/** Les attributs et propriétés montrés : leur texte compte toujours. */
const MONTRES = new Set(
  ("title aria-label aria-description aria-placeholder aria-roledescription aria-valuetext placeholder alt label nom aide titre " +
    "libelle mot confirme vide mots description ajouter valider envoyer annuler enCours invite exemple detail fallback").split(" "),
);
/** Ceux que seule la machine lit. */
const MACHINE = new Set(
  ("class className classList id style href src type role d viewBox for key method rel sandbox stroke fill transform icone width height " +
    "top left inset touche touches lang name autocomplete inputmode content-type accept target points tag slot xmlns cursor font fontFamily " +
    "ton classe couleur couche gridTemplateColumns gridTemplateRows background color border").split(" "),
);
/** Les fonctions dont aucun argument n'est montré. */
const MUETTES = new Set(
  ("querySelector querySelectorAll closest matches getElementById getElementsByClassName getElementsByTagName addEventListener " +
    "removeEventListener getItem setItem removeItem createElement createElementNS RegExp getAttribute hasAttribute removeAttribute " +
    "getPropertyValue setProperty matchMedia require URL Worker CustomEvent Event dispatchEvent getContext execCommand supports " +
    "refusDe canPlayType postMessage").split(" "),
);
/** Celles dont seul le premier argument est un nom pour la machine. */
const PREMIER_MUET = new Set(["setAttribute", "setAttributeNS", "toggleAttribute", "regler"]);
/** Celles qui comparent leur argument à un autre texte. */
const COMPARENT = new Set("startsWith endsWith includes indexOf lastIndexOf split replace replaceAll localeCompare has get delete".split(" "));
/** Celles de mots.ts, qui accordent ou élident en français (`compter`, `de`) :
 * la phrase se reprend à la main. Relevées dans chaque fichier. */
let accordent = new Set<string>();
const COMPARAISONS = new Set([
  ts.SyntaxKind.EqualsEqualsEqualsToken,
  ts.SyntaxKind.ExclamationEqualsEqualsToken,
  ts.SyntaxKind.EqualsEqualsToken,
  ts.SyntaxKind.ExclamationEqualsToken,
  ts.SyntaxKind.LessThanToken,
  ts.SyntaxKind.GreaterThanToken,
  ts.SyntaxKind.InKeyword,
]);
/** Les balises qui restent dans la phrase. */
const EN_LIGNE = new Set("a b strong em code kbd i span".split(" "));
/** Une touche du clavier, telle que `KeyboardEvent` la nomme. */
const TOUCHE =
  /^(Escape|Enter|Tab|Space|Backspace|Delete|Insert|Home|End|Page(Up|Down)|Arrow(Up|Down|Left|Right)|Control|Shift|Alt|AltGraph|Meta|CapsLock|ContextMenu|Dead|Unidentified|Process|Key[A-Z]|Digit\d|(Control|Shift|Alt|Meta|Mod|Ctrl)([+-]\S*)+)$/;
/** Des mots courts du français, qui font d'une suite de mots une phrase. */
const COURANTS = new Set(
  ("le la les l un une des du de d au aux et ou où en à a est sont dans sur sous par pour sans avec ne pas plus ce cet cette ces se sa son ses " +
    "ton ta tes toi tu il elle on que qui quoi si tout tous toute toutes rien aucun aucune non oui depuis chez entre vers " +
    "autre autres jamais nouveau nouvelle plus moins").split(" "),
);
/** Un nom qu'une valeur précise : « ligne {n} », « carte {titre} ». */
const PRECISE = /^(ligne|colonne|bloc|page|carte|fichier|flux|sous-agent|par|de|du|le|à)s? (.* )?\{\w+\}/;

const lettres = (t: string) => t.match(/\p{L}/gu)?.length ?? 0;
const sansValeurs = (t: string) => t.replace(/\{[^}]*\}/g, " ");

/** Deux lettres au moins, hors des valeurs. */
const aDesMots = (t: string) => lettres(sansValeurs(t)) >= 2;

/** Vrai si une chaîne est écrite pour la machine, où qu'elle soit. */
function estMachine(brut: string): boolean {
  const t = sansValeurs(brut).trim();
  if (TOUCHE.test(t) || /^[A-Z]\w*Error$/.test(t)) return true;
  // Une adresse, un type MIME, un chemin, une langue, une clé composée.
  if (/^(https?|wss?|data|blob|file|mailto):\S*$/.test(t) || /^[\w.+-]+\/[\w.+*-]+(;.*)?$/.test(t) || /^[a-z]{2}-[A-Z]{2}$/.test(t)) return true;
  if (/^[a-z][\w-]*([.:/_-]\{\w+\})+$/.test(brut)) return true;
  // Du CSS, du balisage, un tracé SVG.
  return /\bvar\(--|^[a-z-]+\s*:\s*[^ ].*;$|^<[\w!/?]|^\d+(px|r?em)\b/.test(t) || /^[Mm][MmLlHhVvCcSsQqTtAaZz0-9\s.,-]*$/.test(t) && /[\d{]/.test(brut);
}

/** Vrai si une chaîne quelconque du code a l'air écrite pour être lue. */
function estTexte(brut: string): boolean {
  const t = sansValeurs(brut).trim();
  if (lettres(t) < 2 || estMachine(brut)) return false;
  if (/[à-öø-ÿœæÀ-ÖØ-ßŒÆ«»’]/.test(t)) return true;
  if (/(^|[\s("'])\p{Lu}\p{Ll}/u.test(t)) return !/^[A-Z]?[a-z]+[A-Z]\w*$/.test(t) || /\s/.test(t);
  // « titre : … », « {n} lignes », « ligne {n} », « l'instant ».
  if (/\p{L} : ?|(^|\s)\p{L}{1,2}'\p{L}{2}|\p{L}'(y|en)\b/u.test(t) || /^\{\w+\} \p{Ll}{4,}([\s,.]|$)/u.test(brut) || PRECISE.test(brut)) return true;
  const mots = t.split(/[\s'’]+/).filter((m) => /^[(]?\p{L}+[).,;:!?…]*$/u.test(m));
  return mots.length >= 2 && mots.some((m) => COURANTS.has(m.replace(/[^\p{L}]/gu, "").toLowerCase()));
}

type Place = "montre" | "jamais" | "compare" | "neutre";

const nomAppele = (n: ts.CallExpression | ts.NewExpression): string => {
  const f = n.expression;
  return ts.isIdentifier(f) ? f.text : ts.isPropertyAccessExpression(f) ? f.name.text : "";
};
const nomDe = (n: ts.PropertyName | ts.JsxAttributeName): string =>
  ts.isIdentifier(n) || ts.isStringLiteral(n) || ts.isPrivateIdentifier(n) ? n.text : ts.isJsxNamespacedName(n) ? `${n.namespace.text}:${n.name.text}` : "";

function placeDuNom(nom: string, valeur: ts.Expression, jsx: boolean): Place {
  if (MACHINE.has(nom) || nom.startsWith("data-") || /^(on|use|class|style|attr|prop):/.test(nom)) return "jamais";
  if (!MONTRES.has(nom)) return "neutre";
  // `<Icone nom="dossier">` : le nom d'une icône, pas un mot à lire.
  if (jsx && nom === "nom" && ts.isStringLiteralLike(valeur) && /^[a-z]\w*$/.test(valeur.text)) return "jamais";
  return "montre";
}

/** Ce que devient une chaîne, d'après ce qui l'entoure. */
function place(noeud: ts.Expression): Place {
  let n: ts.Node = noeud;
  for (;;) {
    const p = n.parent;
    if (
      ts.isParenthesizedExpression(p) || ts.isAsExpression(p) || ts.isSatisfiesExpression(p) || ts.isNonNullExpression(p) ||
      ts.isArrayLiteralExpression(p) || ts.isSpreadElement(p) || ts.isJsxExpression(p)
    ) {
      // `{prêt ? "oui" : "non"}` entre deux balises.
      if (ts.isJsxExpression(p) && !ts.isJsxAttribute(p.parent)) return "montre";
      n = p;
    } else if (ts.isConditionalExpression(p)) {
      if (p.condition === n) return "neutre";
      n = p;
    } else if (ts.isBinaryExpression(p)) {
      const op = p.operatorToken.kind;
      if (COMPARAISONS.has(op)) return "compare";
      if (op === ts.SyntaxKind.EqualsToken && p.right === n) {
        const g = p.left;
        return ts.isPropertyAccessExpression(g) ? placeDuNom(g.name.text, noeud, false) : "neutre";
      }
      n = p;
    } else if (ts.isPropertyAssignment(p)) {
      return p.name === n ? "jamais" : placeDuNom(nomDe(p.name), noeud, false);
    } else if (ts.isJsxAttribute(p)) {
      return placeDuNom(nomDe(p.name), noeud, true);
    } else if (ts.isCallExpression(p) || ts.isNewExpression(p)) {
      const nom = nomAppele(p);
      const cible = ts.isPropertyAccessExpression(p.expression) ? p.expression.expression.getText() : "";
      const args = p.arguments ?? [];
      if (p.expression === n) return "neutre";
      if (MUETTES.has(nom) || cible === "console" || cible.endsWith("classList")) return "jamais";
      if (PREMIER_MUET.has(nom)) {
        if (args[0] === n) return "jamais";
        return ts.isStringLiteralLike(args[0]) ? placeDuNom(args[0].text, noeud, false) : "neutre";
      }
      // `sync.edit(…, "carte posée")` : le geste, relu dans l'historique.
      if (nom === "edit" && args[0] !== n) return args[1] === n ? "montre" : "jamais";
      if (COMPARENT.has(nom) && cible !== "" && (args[0] === n || nom === "localeCompare")) return "compare";
      // `["Clé", …].includes(x)` passe par le tableau ; `new Set(["…"])` sert à comparer.
      if (nom === "Set") return "compare";
      return "neutre";
    } else if (ts.isPropertyAccessExpression(p)) {
      return n !== noeud && ts.isCallExpression(p.parent) && COMPARENT.has(p.name.text) ? "compare" : "neutre";
    } else if (
      ts.isImportDeclaration(p) || ts.isExportDeclaration(p) || ts.isExternalModuleReference(p) || ts.isLiteralTypeNode(p) || ts.isCaseClause(p) ||
      ts.isElementAccessExpression(p) || ts.isTaggedTemplateExpression(p) || ts.isEnumMember(p) || ts.isExpressionStatement(p) ||
      ts.isBindingElement(p) && p.initializer !== n || ts.isPropertyDeclaration(p) && p.name === n || ts.isMethodDeclaration(p)
    ) {
      return "jamais";
    } else {
      return "neutre";
    }
  }
}

/** Les chaînes que le code range au même endroit : l'autre branche d'un choix,
 * les cases d'une table de mots, les autres réponses d'une fonction. */
function voisines(e: ts.Expression): ts.Expression[] {
  let n: ts.Node = e;
  while (ts.isParenthesizedExpression(n.parent)) n = n.parent;
  const p = n.parent;
  if (ts.isConditionalExpression(p) && p.condition !== n) return choix(p.whenTrue === n ? p.whenFalse : p.whenTrue);
  // Une paire est souvent une clé et son mot : il faut au moins trois cases.
  if (ts.isArrayLiteralExpression(p)) return p.elements.length > 2 && p.elements.every((x) => estChaine(nu(x))) ? p.elements.filter((x) => x !== n) : [];
  if (ts.isPropertyAssignment(p) && ts.isObjectLiteralExpression(p.parent)) {
    const valeurs = p.parent.properties.map((x) => (ts.isPropertyAssignment(x) && !MONTRES.has(nomDe(x.name)) && !MACHINE.has(nomDe(x.name)) ? nu(x.initializer) : undefined));
    return valeurs.length > 2 && valeurs.every((v) => v && estChaine(v)) ? (valeurs as ts.Expression[]).filter((v) => v !== nu(e)) : [];
  }
  if (ts.isReturnStatement(p)) {
    const f = ts.findAncestor(p, ts.isFunctionLike)!;
    const rendues: ts.Expression[] = [];
    const chercher = (x: ts.Node): void => {
      if (x !== f && ts.isFunctionLike(x)) return;
      if (ts.isReturnStatement(x) && x !== p && x.expression) rendues.push(...choix(x.expression));
      ts.forEachChild(x, chercher);
    };
    chercher(f);
    return rendues;
  }
  return [];
}
const choix = (e: ts.Expression): ts.Expression[] => {
  const x = nu(e);
  return ts.isConditionalExpression(x) ? [...choix(x.whenTrue), ...choix(x.whenFalse)] : [x];
};

/** « ouvert » est un texte si ses voisines en sont, pour plus de la moitié. */
function entoureDeTextes(e: ts.Expression): boolean {
  const l = voisines(e);
  return l.filter((x) => (estChaine(x) || estAddition(x)) && estTexte(texteDe(x))).length > l.length / 2;
}

// ————— Assembler une phrase —————

/** Un morceau de phrase : du texte, ou une valeur. */
type Morceau = string | ts.Expression;

const nu = (e: ts.Expression): ts.Expression =>
  ts.isParenthesizedExpression(e) || ts.isNonNullExpression(e) || ts.isAsExpression(e) || ts.isSatisfiesExpression(e) ? nu(e.expression) : e;

/** Méthodes qui mettent en forme : la valeur garde le nom de l'objet. */
const FORMES = new Set("toString toLocaleString toFixed trim toLowerCase toUpperCase slice join at replace".split(" "));

function nomValeur(e: ts.Expression): string {
  const x = nu(e);
  let nom = "";
  if (ts.isIdentifier(x)) nom = x.text;
  else if (ts.isPropertyAccessExpression(x)) nom = x.name.text;
  else if (ts.isCallExpression(x)) {
    if (ts.isPropertyAccessExpression(x.expression) && FORMES.has(x.expression.name.text)) return nomValeur(x.expression.expression);
    if (ts.isIdentifier(x.expression) && x.expression.text === "String" && x.arguments.length === 1) return nomValeur(x.arguments[0]);
    nom = nomAppele(x);
  }
  return /^\w+$/.test(nom) ? nom : "valeur";
}

const contient = (n: ts.Node, test: (n: ts.Node) => boolean): boolean => test(n) || (ts.forEachChild(n, (e) => contient(e, test)) ?? false);
const estJsx = (n: ts.Node) => ts.isJsxElement(n) || ts.isJsxSelfClosingElement(n) || ts.isJsxFragment(n);
const estChaine = (n: ts.Node): n is ts.StringLiteralLike | ts.TemplateExpression =>
  ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n) || ts.isTemplateExpression(n);
/** Ce qui se construit à part de l'interface a son petit dictionnaire
 * (docs/langues.md § 5) et y lit ses textes avec ces fonctions. */
const LOCALES: Record<string, "tr" | "trn"> = { texte: "tr", dire: "tr", accord: "trn" };
const DICTIONNAIRE = /^import .* from "([^"]*(?:\.en\.json|\/textes-pont))";$/m;
const aPart = (source: string) => DICTIONNAIRE.test(source);

/** La fonction de traduction appelée, si c'en est une. */
function genreTr(n: ts.CallExpression): "tr" | "trn" | null {
  if (!ts.isIdentifier(n.expression)) return null;
  const nom = n.expression.text;
  if (nom === "tr" || nom === "trn") return nom;
  return Object.hasOwn(LOCALES, nom) && aPart(n.getSourceFile().text) ? LOCALES[nom] : null;
}
const estTr = (n: ts.Node): n is ts.CallExpression => ts.isCallExpression(n) && genreTr(n) !== null;

/** Une valeur qu'on peut poser telle quelle dans une phrase. */
function valeurSure(e: ts.Expression): boolean {
  return !contient(e, (n) => {
    if (estJsx(n) || ts.isFunctionLike(n)) return true;
    // Un accord ou un bout de phrase au choix.
    if (ts.isConditionalExpression(n)) return [n.whenTrue, n.whenFalse].some((b) => estChaine(nu(b)));
    if (ts.isBinaryExpression(n) && n.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) return true;
    if (ts.isCallExpression(n) && ts.isIdentifier(n.expression) && accordent.has(n.expression.text)) return true;
    return estChaine(n) && place(n) !== "jamais" && estTexte(texteDe(n));
  });
}

/** Les morceaux d'une chaîne, d'un modèle ou d'une addition de chaînes. */
function morceauxDe(e: ts.Expression): Morceau[] {
  const x = nu(e);
  if (ts.isStringLiteralLike(x)) return [x.text];
  if (ts.isTemplateExpression(x)) return [x.head.text, ...x.templateSpans.flatMap((s) => [...morceauxDe(s.expression), s.literal.text])];
  if (estAddition(x)) return [...morceauxDe(x.left), ...morceauxDe(x.right)];
  return [e];
}
const estPlus = (n: ts.Node): n is ts.BinaryExpression => ts.isBinaryExpression(n) && n.operatorToken.kind === ts.SyntaxKind.PlusToken;
/** Une addition qui assemble du texte : `a + b + "x"` commence par une somme. */
function estAddition(n: ts.Node): n is ts.BinaryExpression {
  if (!estPlus(n)) return false;
  const g = nu(n.left);
  return estChaine(g) || estAddition(g) || estChaine(nu(n.right));
}

/** `n === 1 ? "1 point" : `${n} points`` : un accord, à écrire avec `trn`. */
function estAccordParChoix(e: ts.Expression): boolean {
  let n: ts.Node = e;
  while (ts.isParenthesizedExpression(n.parent)) n = n.parent;
  const p = n.parent;
  if (!ts.isConditionalExpression(p) || p.condition === n) return false;
  return /(?:[=!]==?|>|<=)\s*1$|(?:<|>=)\s*2$/.test(nu(p.condition).getText()) && [p.whenTrue, p.whenFalse].every((b) => estChaine(nu(b)));
}

/** Un bout de phrase, à coller à un autre : «  , créé », « au moins  ». */
const estBout = (t: string) => /^\s|\s$|^[,;.)]/.test(t);

interface Phrase {
  texte: string;
  noms: [nom: string, valeur: string][];
  sure: boolean;
}

/** La phrase et ses valeurs nommées ; `sure` : on peut la mettre dans `tr`. */
function phrase(morceaux: Morceau[]): Phrase {
  let texte = "";
  let sure = true;
  const noms = new Map<string, string>(); // l'expression → son nom
  for (const m of morceaux) {
    if (typeof m === "string") {
      // Une accolade ou `||` voudrait dire autre chose dans une clé.
      if (/[{}]|\|\|/.test(m)) sure = false;
      texte += m;
      continue;
    }
    // « fichier{s} » : une marque d'accord collée au mot.
    if (!valeurSure(m) || /\p{L}{2}$/u.test(texte)) sure = false;
    const source = m.getText();
    let nom = noms.get(source);
    if (nom === undefined) {
      const base = nomValeur(m);
      const pris = new Set(noms.values());
      nom = base;
      for (let i = 2; pris.has(nom); i++) nom = `${base}${i}`;
      noms.set(source, nom);
    }
    texte += `{${nom}}`;
  }
  return { texte, noms: [...noms].map(([valeur, nom]) => [nom, valeur]), sure };
}

/** Le texte d'une chaîne, ses valeurs entre accolades. */
const texteDe = (e: ts.Expression) => phrase(morceauxDe(e)).texte;

/** L'écriture d'un texte dans le code ; les espaces insécables restent visibles. */
const ecrire = (t: string) => JSON.stringify(t).replace(/[\u00a0\u202f\u200b-\u200d\ufeff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);

function appelTr(p: Phrase): string {
  if (p.noms.length === 0) return `tr(${ecrire(p.texte)})`;
  return `tr(${ecrire(p.texte)}, { ${p.noms.map(([nom, v]) => (nom === v ? nom : `${nom}: ${v}`)).join(", ")} })`;
}

// ————— Le texte entre deux balises —————

const ENTITES: Record<string, string> = { nbsp: "\u00a0", amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", hellip: "…", laquo: "«", raquo: "»", rsquo: "’" };
const decoder = (t: string) =>
  t.replace(/&(?:#x([0-9a-f]+)|#(\d+)|(\w+));/gi, (tout, hexa, dec, nom) =>
    hexa ? String.fromCodePoint(parseInt(hexa, 16)) : dec ? String.fromCodePoint(Number(dec)) : ENTITES[nom] ?? tout);

/** L'espace d'un texte JSX, comme Solid le lit : les lignes pleines se joignent
 * par une espace, les lignes vides disparaissent. */
function normaliser(brut: string): string {
  const lignes = brut.split(/\r?\n/);
  if (lignes.length === 1) return decoder(brut.replace(/\s+/g, " "));
  const pleines = lignes.map((l, i) => (i > 0 ? l.trimStart() : l)).filter((l) => l.trim() !== "");
  return decoder(pleines.join(" ").replace(/\s+/g, " "));
}

type Suite = { genre: "phrase"; noeuds: (ts.JsxText | ts.JsxExpression)[] } | { genre: "ligne" | "composant" | "bloc" | "vide"; noeud: ts.JsxChild };

function genreDe(n: ts.JsxChild): Suite["genre"] {
  if (ts.isJsxText(n)) return "phrase";
  if (ts.isJsxExpression(n)) {
    if (!n.expression) return "vide";
    if (contient(n.expression, estJsx) || /\.children$/.test(n.expression.getText())) return "composant";
    return "phrase";
  }
  if (ts.isJsxFragment(n)) return "composant";
  const nom = (ts.isJsxElement(n) ? n.openingElement : n).tagName.getText();
  if (!/^[a-z]/.test(nom)) return "composant";
  return EN_LIGNE.has(nom) ? "ligne" : "bloc";
}

// ————— Le parcours —————

interface Trouve extends Repere {
  changement?: Changement;
}

const lire = (source: string, fichier: string) =>
  ts.createSourceFile(fichier, source, ts.ScriptTarget.Latest, true, fichier.endsWith("x") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);

/** Les lignes qu'un marqueur `pas-un-texte : raison` exclut. */
function lignesExclues(source: string): Set<number> {
  const lignes = source.split("\n");
  const exclues = new Set<number>();
  lignes.forEach((l, i) => {
    if (!/^\s*(\/\/|\{?\/\*)\s*pas-un-texte\s*:\s*\S/.test(l)) return;
    let j = i + 1;
    // La raison peut tenir sur plusieurs lignes.
    if (/^\s*\/\//.test(l)) while (/^\s*\/\//.test(lignes[j] ?? "")) j++;
    else if (!l.includes("*/")) while (j < lignes.length && !lignes[j++].includes("*/"));
    exclues.add(j + 1);
  });
  return exclues;
}

function trouver(source: string, fichier: string): Trouve[] {
  const sf = lire(source, fichier);
  const exclues = lignesExclues(source);
  const trouves: Trouve[] = [];
  accordent = new Set(["accorde"]);
  for (const i of sf.statements) {
    const noms = ts.isImportDeclaration(i) && /(^|\/)mots$/.test((i.moduleSpecifier as ts.StringLiteral).text) ? i.importClause?.namedBindings : undefined;
    if (noms && ts.isNamedImports(noms)) for (const n of noms.elements) accordent.add(n.name.text);
  }
  const ligneDe = (pos: number) => sf.getLineAndCharacterOfPosition(pos).line + 1;
  // Un autre `tr` dans le fichier : rien ne peut se remplacer sans risque.
  const trPris = contient(sf, (n) => (ts.isVariableDeclaration(n) || ts.isParameter(n) || ts.isFunctionDeclaration(n) || ts.isBindingElement(n)) && !!n.name && n.name.getText() === "tr");

  // Un texte qui est aussi un type (`type Groupe = "Créer" | …`) sert de clé.
  const types = new Set<string>();
  const relever = (n: ts.Node): void => {
    if (ts.isLiteralTypeNode(n) && ts.isStringLiteral(n.literal)) types.add(n.literal.text);
    ts.forEachChild(n, relever);
  };
  relever(sf);

  const noter = (texte: string, pos: number, changement?: Changement) => {
    const ligne = ligneDe(pos);
    if (exclues.has(ligne)) return;
    const automatique = changement !== undefined && !trPris;
    trouves.push({ texte, ligne, automatique, changement: automatique ? changement : undefined });
  };

  /** Une chaîne, un modèle ou une addition de chaînes. */
  const chaine = (e: ts.Expression, main: boolean) => {
    main ||= estAccordParChoix(e);
    const attribut = ts.isJsxAttribute(e.parent);
    const p = phrase(attribut ? [decoder((e as ts.StringLiteral).text)] : morceauxDe(e));
    const ou = place(e);
    const accorde = ts.isCallExpression(e.parent) && accordent.has(nomAppele(e.parent)) && ts.isIdentifier(e.parent.expression) && aDesMots(p.texte);
    const vu = ou !== "jamais" && (accorde || (ou === "montre" ? aDesMots(p.texte) && !estMachine(p.texte) : estTexte(p.texte) || (ou === "neutre" && aDesMots(p.texte) && !estMachine(p.texte) && entoureDeTextes(e))));
    if (vu) {
      const fige = ts.isAsExpression(e.parent) && e.parent.type.getText() === "const";
      const sure = p.sure && !main && !accorde && ou !== "compare" && !fige && !types.has(p.texte) && !estBout(p.texte);
      const neuf = attribut ? `{${appelTr(p)}}` : appelTr(p);
      noter(p.texte, e.getStart(sf), sure ? { debut: e.getStart(sf), fin: e.getEnd(), neuf } : undefined);
      if (sure) return;
    }
    // Rien à dire de l'ensemble, ou à la main : ce que ses valeurs contiennent.
    for (const m of morceauxDe(e)) if (typeof m !== "string") visiter(m, main || vu);
  };

  /** Les enfants d'une balise, découpés en phrases. */
  const enfants = (liste: readonly ts.JsxChild[], main: boolean) => {
    const suites: Suite[] = [];
    for (const n of liste) {
      const genre = genreDe(n);
      const derniere = suites.at(-1);
      if (genre !== "phrase") suites.push({ genre, noeud: n });
      else if (derniere?.genre === "phrase") derniere.noeuds.push(n as ts.JsxText);
      else suites.push({ genre, noeuds: [n as ts.JsxText] });
    }
    const morceaux = suites.map((s): Morceau[] =>
      s.genre === "phrase" ? s.noeuds.flatMap((n) => (ts.isJsxText(n) ? [normaliser(n.text)] : morceauxDe(n.expression!))) : []);
    const mots = morceaux.map((m) => m.filter((x) => typeof x === "string").join(""));
    const parle = (i: number) => lettres(mots[i] ?? "") > 0;

    // Une phrase se poursuit au-delà d'une balise en ligne, ou d'un composant
    // placé au milieu : on note alors le tout, une fois, à la main.
    const lies = new Set<number>(); // i : la suite i tient à la précédente
    suites.forEach((s, i) => {
      if (s.genre !== "ligne" && s.genre !== "composant") return;
      const avant = suites[i - 1]?.genre === "phrase" ? mots[i - 1] : "";
      const apres = suites[i + 1]?.genre === "phrase" ? mots[i + 1] : "";
      const suit = parle(i + 1) && apres !== "" && !(/[.!?…]\s*$/.test(avant) && /^\s*\p{Lu}/u.test(apres));
      const ponctue = /^\s*[.,;:!?)»…]/.test(apres);
      const plein = s.genre === "ligne" && ts.isJsxElement(s.noeud) && s.noeud.children.some((c) => (ts.isJsxText(c) ? c.text.trim() !== "" : !(ts.isJsxExpression(c) && !c.expression)));
      const debut = lettres(avant) > 0;
      if (s.genre === "ligne" && plein) {
        // Une étiquette collée sans espace (`<b>Nom</b>` à la ligne) reste à part.
        if (debut && !/[.!?…]\s*$/.test(avant)) lies.add(i);
        if (suit || (ponctue && debut)) lies.add(i + 1);
      } else if (debut && (suit || ponctue)) {
        lies.add(i).add(i + 1);
      }
    });

    suites.forEach((s, i) => {
      const groupe = lies.has(i) || lies.has(i + 1);
      if (groupe && !lies.has(i)) {
        let fin = i;
        while (lies.has(fin + 1)) fin++;
        const texte = suites.slice(i, fin + 1).map((x, k) => {
          if (x.genre === "phrase") return phrase(morceaux[i + k]).texte;
          const nom = ts.isJsxElement(x.noeud) ? x.noeud.openingElement.tagName.getText() : ts.isJsxSelfClosingElement(x.noeud) ? x.noeud.tagName.getText() : "…";
          const dedans = ts.isJsxElement(x.noeud) ? x.noeud.children.map((c) => (ts.isJsxText(c) ? normaliser(c.text) : "…")).join("") : "";
          return dedans ? `<${nom}>${dedans}</${nom}>` : `<${nom}/>`;
        }).join("").trim();
        const premier = s.genre === "phrase" ? s.noeuds.find((n) => ts.isJsxExpression(n) || n.text.trim() !== "") ?? s.noeuds[0] : s.noeud;
        noter(texte, debutDe(premier));
      }
      if (s.genre !== "phrase") {
        // Le texte d'une balise en ligne fait partie de la phrase déjà notée.
        if (groupe && s.genre === "ligne" && ts.isJsxElement(s.noeud)) {
          visiter(s.noeud.openingElement, false);
          for (const c of s.noeud.children) if (!ts.isJsxText(c)) visiter(c, true);
        } else visiter(s.noeud, main || groupe);
        return;
      }
      const valeurs = (force: boolean) => {
        for (const n of s.noeuds) if (ts.isJsxExpression(n)) visiter(n.expression!, force);
      };
      if (groupe) return valeurs(true);
      // Des valeurs seules : chaque expression se lit à part.
      if (!s.noeuds.some((n) => ts.isJsxText(n) && lettres(normaliser(n.text)) > 0)) return valeurs(main);
      const p = phrase(morceaux[i]);
      // Le blanc du bord qui tient à la mise en page reste où il est.
      const texte = p.texte.trim();
      const bord = (n: ts.JsxText | ts.JsxExpression, motif: RegExp) => (ts.isJsxText(n) ? motif.exec(n.text)![0] : "");
      const tete = bord(s.noeuds[0], /^[ \t\r\n]*/);
      const queue = bord(s.noeuds.at(-1)!, /[ \t\r\n]*$/);
      const premier = s.noeuds[0];
      const debut = premier.getFullStart();
      const fin = s.noeuds.at(-1)!.getEnd();
      const seul = suites.length === 1;
      const vide = (b: string) => (b.includes("\n") ? (seul ? "" : b) : b === "" ? "" : '{" "}');
      const net = { ...p, texte };
      const appel = `{${appelTr(net)}}`;
      noter(texte, debut + tete.length, p.sure && !main ? { debut, fin, neuf: `${vide(tete)}${appel}${vide(queue)}` } : undefined);
      if (!p.sure || main) valeurs(true);
    });
  };
  const debutDe = (n: ts.JsxChild) => n.getFullStart() + (ts.isJsxText(n) ? /^[ \t\r\n]*/.exec(n.text)![0].length : 0);

  const visiter = (n: ts.Node, main: boolean): void => {
    if (ts.isTypeNode(n) || ts.isImportDeclaration(n) || ts.isInterfaceDeclaration(n) || ts.isTypeAliasDeclaration(n)) return;
    if (estTr(n)) {
      // Déjà traduit : seules les valeurs peuvent encore porter un texte.
      const textes = genreTr(n) === "tr" ? 1 : 3;
      n.arguments.forEach((a, i) => (i >= textes ? visiter(a, false) : estLitteral(a) ? undefined : visiter(a, false)));
      return;
    }
    if (ts.isTaggedTemplateExpression(n)) return;
    if (ts.isJsxElement(n) || ts.isJsxFragment(n)) {
      if (ts.isJsxElement(n)) {
        visiter(n.openingElement, false);
        if (/^(style|script)$/.test(n.openingElement.tagName.getText())) return;
      }
      return enfants(n.children, main);
    }
    if (ts.isJsxAttribute(n)) main = false;
    if (estChaine(n) || estAddition(n)) return chaine(n, main);
    ts.forEachChild(n, (e) => visiter(e, main));
  };
  visiter(sf, false);
  return trouves;
}

/** Le texte de `tr`, écrit d'un bloc ou au choix entre deux. */
function estLitteral(e: ts.Expression): boolean {
  const x = nu(e);
  return ts.isStringLiteralLike(x) || (ts.isConditionalExpression(x) && estLitteral(x.whenTrue) && estLitteral(x.whenFalse)) || (estPlus(x) && estLitteral(x.left) && estLitteral(x.right));
}
function litteraux(e: ts.Expression): string[] {
  const x = nu(e);
  if (ts.isConditionalExpression(x)) return [...litteraux(x.whenTrue), ...litteraux(x.whenFalse)];
  return [morceauxDe(x).join("")];
}

/** Les textes en dur d'un fichier, dans l'ordre. */
export const reperer = (source: string, fichier: string): Repere[] =>
  trouver(source, fichier).map(({ texte, ligne, automatique }) => ({ texte, ligne, automatique }));

/** Le fichier, ses cas sûrs mis dans `tr` ; `chemin` : d'où importer `tr`. */
export function remplacer(source: string, fichier: string, chemin: string): string {
  const changements = trouver(source, fichier).flatMap((t) => t.changement ?? []);
  if (changements.length === 0) return source;
  let neuf = source;
  for (const c of changements.sort((a, b) => b.debut - a.debut)) neuf = neuf.slice(0, c.debut) + c.neuf + neuf.slice(c.fin);
  return importer(neuf, fichier, chemin);
}

/** Ajoute `import { tr }` après les imports, ou `tr` à celui qui existe. */
function importer(source: string, fichier: string, chemin: string): string {
  const sf = lire(source, fichier);
  const imports = sf.statements.filter(ts.isImportDeclaration);
  const ligne = `import { tr } from "${chemin}";\n`;
  for (const i of imports) {
    const noms = i.importClause?.namedBindings;
    if (!ts.isStringLiteral(i.moduleSpecifier) || i.moduleSpecifier.text !== chemin || i.importClause?.isTypeOnly || !noms || !ts.isNamedImports(noms)) continue;
    if (noms.elements.some((e) => e.name.text === "tr")) return source;
    const dernier = noms.elements.at(-1);
    const ou = dernier ? dernier.getEnd() : noms.getStart(sf) + 1;
    return `${source.slice(0, ou)}${dernier ? ", " : " "}tr${dernier ? "" : " "}${source.slice(ou)}`;
  }
  if (imports.length > 0) {
    const fin = source.indexOf("\n", imports.at(-1)!.getEnd());
    return fin < 0 ? `${source}\n${ligne}` : source.slice(0, fin + 1) + ligne + source.slice(fin + 1);
  }
  // Sans import : sous le commentaire de tête, s'il est suivi d'une ligne vide.
  const tete = /^(?:(?:\/\/.*|\/\*[\s\S]*?\*\/)\n)+\n/.exec(source)?.[0] ?? "";
  return `${tete}${ligne}${tete ? "\n" : ""}${source.slice(tete.length)}`;
}

/** Les clés que le code demande ; `variables` : les appels au texte inconnu. */
export function cles(source: string, fichier: string): { simples: string[]; accordes: [string, string][]; variables: number } {
  const simples = new Set<string>();
  const accordes = new Map<string, [string, string]>();
  let variables = 0;
  const visiter = (n: ts.Node): void => {
    if (estTr(n)) {
      const [un, deux, trois] = n.arguments;
      if (genreTr(n) === "tr") {
        if (un && estLitteral(un)) for (const t of litteraux(un)) simples.add(t);
        else variables++;
      } else if (deux && trois && estLitteral(deux) && estLitteral(trois)) {
        const paire: [string, string] = [litteraux(deux)[0], litteraux(trois)[0]];
        accordes.set(JSON.stringify(paire), paire);
      } else variables++;
    }
    ts.forEachChild(n, visiter);
  };
  visiter(lire(source, fichier));
  return { simples: [...simples], accordes: [...accordes.values()], variables };
}

// ————— Les fichiers et les catalogues —————

const RACINE = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const LANGUES = join(RACINE, "src", "langues");
const RESTE = join(LANGUES, "reste.json");
const enBarres = (f: string) => relative(RACINE, f).replaceAll("\\", "/");

/** Les fichiers de l'interface, sans les tests, les déclarations ni langues/. */
const fichiersDe = (dossier: string): string[] =>
  readdirSync(dossier, { withFileTypes: true })
    .flatMap((e) => {
      const f = join(dossier, e.name);
      if (e.isDirectory()) return f === LANGUES ? [] : fichiersDe(f);
      return /\.tsx?$/.test(e.name) && !/\.(test|d)\.tsx?$/.test(e.name) ? [f] : [];
    })
    .sort();
const fichiers = () => fichiersDe(join(RACINE, "src"));
const lireJson = <T>(f: string, sinon: T): T => (existsSync(f) ? (JSON.parse(readFileSync(f, "utf8")) as T) : sinon);
const ecrireJson = (f: string, o: Record<string, unknown>) =>
  writeFileSync(f, `${JSON.stringify(Object.fromEntries(Object.entries(o).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))), null, 2)}\n`);

/** Toutes les clés de l'interface, avec le pluriel de celles qui s'accordent.
 * Le texte partagé par `tr` et `trn` prend les formes de `trn`. */
function clesUtilisees(): Map<string, { pluriel?: string }> {
  const r = new Map<string, { pluriel?: string }>();
  for (const f of fichiers()) {
    const source = readFileSync(f, "utf8");
    if (aPart(source)) continue;
    const c = cles(source, f);
    for (const t of c.simples) if (!r.has(t)) r.set(t, {});
    for (const [un, plusieurs] of c.accordes) r.set(un, { pluriel: plusieurs });
  }
  return r;
}

/** Les noms entre accolades et les balises d'un texte, triés. */
const reperes = (t: string) => [...new Set(t.match(/\{\w+\}/g) ?? [])].sort().join(" ");
const balises = (t: string) => (t.match(/<\/?\w+>/g) ?? []).sort().join(" ");

/** Ce qui ne va pas dans une traduction, ou `null`. */
export function defaut(cle: string, traduit: unknown): string | null {
  const formes = typeof traduit === "string" ? [traduit] : traduit && typeof traduit === "object" ? Object.values(traduit) : [];
  if (formes.length === 0 || formes.some((f) => typeof f !== "string" || f.trim() === "")) return "traduction vide";
  if (typeof traduit === "object" && !("other" in traduit!)) return "forme « other » absente";
  for (const f of formes as string[]) {
    // Une forme accordée peut taire son nombre : « One file ».
    const sansN = (t: string) => (typeof traduit === "object" ? reperes(t).replace(/\{n\} ?/, "").trim() : reperes(t));
    if (sansN(f) !== sansN(cle)) return `noms différents : ${reperes(cle) || "aucun"} dans la clé, ${reperes(f) || "aucun"} dans « ${f} »`;
    if (balises(f) !== balises(cle)) return `balises différentes : ${balises(cle) || "aucune"} dans la clé, ${balises(f) || "aucune"} dans « ${f} »`;
  }
  return null;
}

const cheminCatalogue = (langue: string) => {
  if (!/^[a-z]{2,3}(-[A-Za-z]+)?$/.test(langue)) throw new Error(`Langue inconnue : « ${langue} ».`);
  return join(LANGUES, `${langue}.json`);
};

/** Les clés à traduire dans une langue, prêtes à remplir. */
function manquants(langue: string): Catalogue {
  const catalogue = lireJson<Catalogue>(cheminCatalogue(langue), {});
  const r: Catalogue = {};
  for (const [cle, { pluriel }] of clesUtilisees()) {
    const deja = Object.hasOwn(catalogue, cle) ? catalogue[cle] : undefined;
    // Devenue accordée depuis : ses formes manquent.
    if (deja === undefined || (pluriel !== undefined && typeof deja === "string")) r[cle] = pluriel === undefined ? "" : { one: "", other: "" };
  }
  return r;
}

/** Le nombre de textes en dur par fichier qui en a. */
function compter(): Record<string, number> {
  const r: Record<string, number> = {};
  for (const f of fichiers()) {
    const n = reperer(readFileSync(f, "utf8"), f).length;
    if (n > 0) r[enBarres(f)] = n;
  }
  return r;
}

/** Ce qui ne va pas entre un petit dictionnaire et les fichiers qui s'en
 * servent. Une clé peut y passer par une constante : il suffit qu'elle y soit. */
export function fautesAPart(nom: string, textes: Catalogue, sources: { fichier: string; source: string }[]): string[] {
  const fautes: string[] = [];
  for (const { fichier, source } of sources) {
    const { simples, accordes } = cles(source, fichier);
    for (const t of simples) if (typeof textes[t] !== "string") fautes.push(`${nom} : ajoute la traduction de « ${t} » (${fichier}).`);
    for (const [un] of accordes) if (typeof textes[un] !== "object") fautes.push(`${nom} : ajoute { one, other } pour « ${un} » (${fichier}).`);
  }
  for (const [cle, traduit] of Object.entries(textes)) {
    if (!sources.some((s) => s.source.includes(JSON.stringify(cle)))) fautes.push(`${nom} : « ${cle} » n'est plus dans le code, retire-le.`);
    const d = defaut(cle, traduit);
    if (d) fautes.push(`${nom} : « ${cle} » : ${d}.`);
  }
  return fautes;
}

/** Les fichiers construits à part, par dictionnaire. */
function dictionnaires(): Map<string, { fichier: string; source: string }[]> {
  const r = new Map<string, { fichier: string; source: string }[]>();
  for (const f of fichiers()) {
    const source = readFileSync(f, "utf8");
    const lien = DICTIONNAIRE.exec(source)?.[1];
    if (!lien) continue;
    const d = join(dirname(f), lien.replace("textes-pont", "pont.en.json"));
    r.set(d, [...(r.get(d) ?? []), { fichier: enBarres(f), source }]);
  }
  return r;
}

/** Tout ce qui ne va pas, une phrase par faute, avec quoi faire. */
export function verifier(): string[] {
  const fautes: string[] = [];
  const reste = lireJson<Record<string, number>>(RESTE, {});
  for (const [f, n] of Object.entries(compter())) {
    const permis = reste[f] ?? 0;
    if (n > permis) fautes.push(`${f} : ${n} textes en dur, ${permis} permis. Écris-les avec tr("…") ou trn(…) ; « node outils/textes.ts liste ${f} » les montre. Un mot que personne ne lit : « // pas-un-texte : raison » sur la ligne d'avant.`);
  }
  for (const [d, sources] of dictionnaires()) fautes.push(...fautesAPart(enBarres(d), lireJson<Catalogue>(d, {}), sources));
  const utilisees = clesUtilisees();
  for (const nom of readdirSync(LANGUES).filter((n) => /^[a-z]{2,3}(-[A-Za-z]+)?\.json$/.test(n))) {
    const langue = nom.slice(0, -5);
    const sans = Object.keys(manquants(langue));
    if (sans.length > 0) fautes.push(`${langue} : ${sans.length} textes sans traduction (« ${sans.slice(0, 5).join(" », « ")} »${sans.length > 5 ? "…" : ""}). « node outils/textes.ts manquants ${langue} > a-traduire.json », remplis-le, puis « node outils/textes.ts ajouter ${langue} a-traduire.json ».`);
    for (const [cle, traduit] of Object.entries(lireJson<Catalogue>(join(LANGUES, nom), {}))) {
      if (!utilisees.has(cle)) fautes.push(`${langue} : « ${cle} » n'est plus dans le code, retire-le de src/langues/${nom}.`);
      const d = defaut(cle, traduit);
      if (d) fautes.push(`${langue} : « ${cle} » : ${d}. Corrige src/langues/${nom}.`);
    }
  }
  return fautes;
}

// ————— La ligne de commande —————

const USAGE = `node outils/textes.ts liste [fichiers…]
node outils/textes.ts remplacer <fichiers…>
node outils/textes.ts manquants <langue>
node outils/textes.ts ajouter <langue> <fichier.json>
node outils/textes.ts verifier
node outils/textes.ts reste`;

function commande([quoi, ...args]: string[]): number {
  const dire = (t: string) => process.stdout.write(`${t}\n`);
  if (quoi === "liste") {
    const comptes: string[] = [];
    let auto = 0;
    let main = 0;
    for (const f of args.length > 0 ? args.map((a) => resolve(a)) : fichiers()) {
      const l = reperer(readFileSync(f, "utf8"), f);
      for (const r of l) dire(`${enBarres(f)}:${r.ligne}  ${r.automatique ? "auto" : "main"}  ${r.texte.replaceAll("\n", "⏎")}`);
      const a = l.filter((r) => r.automatique).length;
      auto += a;
      main += l.length - a;
      if (l.length > 0) comptes.push(`${String(l.length).padStart(5)}  ${enBarres(f)} (${a} auto, ${l.length - a} main)`);
    }
    dire(`\n${comptes.join("\n")}\n${String(auto + main).padStart(5)}  en tout (${auto} auto, ${main} main)`);
    return 0;
  }
  if (quoi === "remplacer" && args.length > 0) {
    for (const a of args) {
      const f = resolve(a);
      const source = readFileSync(f, "utf8");
      const chemin = relative(dirname(f), join(LANGUES, "langue")).replaceAll("\\", "/");
      const neuf = remplacer(source, f, chemin.startsWith(".") ? chemin : `./${chemin}`);
      if (neuf !== source) writeFileSync(f, neuf);
    }
    return 0;
  }
  if (quoi === "manquants" && args.length === 1) {
    dire(JSON.stringify(manquants(args[0]), null, 2));
    return 0;
  }
  if (quoi === "ajouter" && args.length === 2) {
    const f = cheminCatalogue(args[0]);
    const neuves = JSON.parse(readFileSync(resolve(args[1]), "utf8")) as Catalogue;
    const utilisees = clesUtilisees();
    const refus = Object.entries(neuves).flatMap(([cle, t]) => {
      const u = utilisees.get(cle);
      const d = !u ? "clé absente du code" : u.pluriel !== undefined && typeof t === "string" ? "il faut une forme par nombre ({ one, other })" : defaut(cle, t);
      return d ? [`« ${cle} » : ${d}`] : [];
    });
    if (refus.length > 0) {
      process.stderr.write(`Rien n'est ajouté, ${refus.length} à corriger :\n${refus.join("\n")}\n`);
      return 1;
    }
    ecrireJson(f, { ...lireJson<Catalogue>(f, {}), ...neuves });
    dire(`${Object.keys(neuves).length} traductions ajoutées à ${enBarres(f)}.`);
    return 0;
  }
  if (quoi === "verifier") {
    const fautes = verifier();
    for (const f of fautes) process.stderr.write(`${f}\n`);
    return fautes.length > 0 ? 1 : 0;
  }
  if (quoi === "reste") {
    ecrireJson(RESTE, compter());
    return 0;
  }
  process.stderr.write(`${USAGE}\n`);
  return 2;
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = commande(process.argv.slice(2));
