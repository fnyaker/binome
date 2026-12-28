// La langue de l'interface (docs/langues.md). Le texte français est écrit dans
// le code et sert de clé ; une autre langue est un catalogue, `<code>.json`.
//
// La langue est choisie avant de charger le reste (entree.ts) et ne change pas
// ensuite : en choisir une autre recharge la page. `tr` peut donc servir partout,
// même dans une constante de module.

/** Un texte, ou ses formes selon le nombre (`Intl.PluralRules`). */
export type Traduction = string | Partial<Record<Intl.LDMLPluralRule, string>>;
export type Catalogue = Record<string, Traduction>;

/** Les langues proposées : leur nom dans leur langue, leur région par défaut et
 * leur catalogue (aucun pour le français, écrit dans le code). */
export const LANGUES: Record<string, { nom: string; region: string; catalogue: () => Promise<Catalogue> }> = {
  en: { nom: "English", region: "en-US", catalogue: async () => (await import("./en.json")).default as Catalogue },
  fr: { nom: "Français", region: "fr-FR", catalogue: async () => ({}) },
};

/** Le nom du réglage, écrit aussi en anglais : il se retrouve quand on ne lit
 * pas la langue affichée. */
export const LANGUE_DE_BINOME = "Langue de Binome (language)";

let active = "fr";
let regionActive = "fr-FR";
let textes = new Map<string, Traduction>();
let accords = new Intl.PluralRules("fr");

/** Le code de la langue affichée. */
export const langue = () => active;

/** La région pour écrire les dates et les nombres : `fr-CA`, `en-GB`… */
export const region = () => regionActive;

/** Pose une langue ; `voulues` : celles du navigateur, pour la région. */
export function choisirLangue(code: string, catalogue: Catalogue, voulues: readonly string[] = []) {
  active = code;
  textes = new Map(Object.entries(catalogue));
  accords = new Intl.PluralRules(code);
  regionActive = voulues.find((v) => v.startsWith(`${code}-`)) ?? LANGUES[code].region;
}

/** Charge et pose la langue de la page ; l'anglais si elle est inconnue. */
export async function ouvrirLangue(voulue: string) {
  const code = Object.hasOwn(LANGUES, voulue) ? voulue : "en";
  choisirLangue(code, await LANGUES[code].catalogue(), navigator.languages);
}

/** Les valeurs qu'un texte attend : une par nom entre accolades. */
type Noms<T extends string> = string extends T ? string : T extends `${string}{${infer N}}${infer R}` ? N | Noms<R> : never;
/** Une valeur absente ne montre rien, comme dans une balise. */
type Valeur = string | number | null | undefined;
type Valeurs<N extends string> = Record<N, Valeur>;

const poser = (texte: string, valeurs: Record<string, Valeur>) =>
  texte.replace(/\{(\w+)\}/g, (tout, nom: string) => (Object.hasOwn(valeurs, nom) ? String(valeurs[nom] ?? "") : tout));

/** Le texte sans ce qui précise son sens : « Passé||verbe » se lit « Passé ». */
const lisible = (texte: string) => texte.split("||")[0];

/** Un texte dans la langue affichée. `{nom}` y prend une valeur ; après `||`,
 * une précision pour le traducteur, jamais montrée. */
export function tr<T extends string>(texte: T, ...[valeurs]: [Noms<T>] extends [never] ? [] : string extends T ? [Valeurs<string>?] : [Valeurs<Noms<T>>]): string {
  const traduit = textes.get(texte);
  return poser(typeof traduit === "string" ? traduit : lisible(texte), valeurs ?? {});
}

/** Un texte accordé avec `n`, que `{n}` écrit à la façon de la région. La clé
 * du catalogue est la forme au singulier. */
export function trn<U extends string, P extends string>(
  n: number,
  un: U,
  plusieurs: P,
  ...[valeurs]: [Exclude<Noms<U> | Noms<P>, "n">] extends [never] ? [] : [Valeurs<Exclude<Noms<U> | Noms<P>, "n">>]
): string {
  const forme = accords.select(n);
  const traduit = textes.get(un);
  const texte = typeof traduit === "object" ? traduit[forme] ?? traduit.other : traduit;
  return poser(texte ?? lisible(n < 2 ? un : plusieurs), { ...(valeurs as object), n: n.toLocaleString(regionActive) });
}

/** Un texte découpé autour de ses balises, pour y mettre un lien ou du gras :
 * « Voir <a>le guide</a>. » */
export function fragments(texte: string): { balise?: string; texte: string }[] {
  return texte.split(/(<(\w+)>.*?<\/\2>)/).flatMap((morceau, i) => {
    // Un découpage sur trois : le texte autour, la balise entière, puis son nom.
    if (i % 3 === 2 || morceau === "") return [];
    const balise = /^<(\w+)>(.*)<\/\1>$/.exec(morceau);
    return [balise ? { balise: balise[1], texte: balise[2] } : { texte: morceau }];
  });
}
