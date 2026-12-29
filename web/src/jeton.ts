// Le jeton de la page. Seul, sans autre module : la page le lit avant de choisir sa
// langue (entree.ts), et un texte chargé là resterait en français.

const TOKEN_KEY = "binome.token";

/** Le jeton arrive dans l'URL ouverte par le moteur (`#token=…`), puis reste
 * en mémoire de session pour ne pas traîner dans l'historique. Un autre
 * appareil (en HTTPS) a le sien, gardé d'une fois à l'autre. */
export function sessionToken(loc: Pick<Location, "protocol"> = location): string {
  if (loc.protocol === "https:") return localStorage.getItem(TOKEN_KEY) ?? "";
  const m = location.hash.match(/token=([A-Za-z0-9_-]+)/);
  if (m) {
    sessionStorage.setItem(TOKEN_KEY, m[1]);
    // Stryker disable next-line StringLiteral: le titre est ignoré par les navigateurs.
    history.replaceState(null, "", location.pathname + location.search);
  }
  return sessionStorage.getItem(TOKEN_KEY) ?? import.meta.env.VITE_BINOME_TOKEN ?? "";
}

export const garderJeton = (jeton: string) => localStorage.setItem(TOKEN_KEY, jeton);
