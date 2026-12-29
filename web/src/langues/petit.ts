// Les textes de ce qui se construit à part de l'interface (docs/langues.md § 5) :
// le pont et les bibliothèques des cartes, la page de l'écran. Chacun a son
// petit dictionnaire ; la langue est celle que le moteur écrit dans <html lang>.

import type { Catalogue } from "./langue";

type Valeur = string | number | null | undefined;
type Valeurs = Record<string, Valeur>;

export interface Traducteur {
  /** Le texte dans la langue de la page ; `{nom}` y prend une valeur. */
  texte(francais: string, valeurs?: Valeurs): string;
  /** Un texte accordé avec `n`, que `{n}` écrit à la façon de la région. */
  accord(n: number, un: string, plusieurs: string, valeurs?: Valeurs): string;
}

export const langue = (): string => document.documentElement.lang || "fr";

/** La région pour les nombres et les dates : celle du navigateur s'il parle la
 * langue (`en-GB`), sinon la plus courante (`en-US`, `fr-FR`). */
export function region(code = langue(), voulues: readonly string[] = navigator.languages): string {
  return voulues.find((v) => v.startsWith(`${code}-`)) ?? `${code}-${new Intl.Locale(code).maximize().region}`;
}

const poser = (texte: string, valeurs: Valeurs = {}) =>
  texte.replace(/\{(\w+)\}/g, (tel, nom: string) => (Object.hasOwn(valeurs, nom) ? String(valeurs[nom] ?? "") : tel));

/** Lit dans `dictionnaires[langue]`, à chaque appel : sans traduction, le texte
 * français. */
export function traducteur(dictionnaires: Record<string, Catalogue | undefined>): Traducteur {
  const chercher = (cle: string) => {
    const d = dictionnaires[langue()];
    return d && Object.hasOwn(d, cle) ? d[cle] : undefined;
  };
  return {
    texte: (francais, valeurs) => {
      const t = chercher(francais);
      return poser(typeof t === "string" ? t : francais, valeurs);
    },
    accord: (n, un, plusieurs, valeurs) => {
      const t = chercher(un);
      const forme = typeof t === "object" ? t[new Intl.PluralRules(langue()).select(n)] ?? t.other : t;
      return poser(forme ?? (n < 2 ? un : plusieurs), { ...valeurs, n: n.toLocaleString(region()) });
    },
  };
}
