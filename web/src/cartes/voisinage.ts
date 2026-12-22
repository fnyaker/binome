// Les cartes partagent un processus du navigateur : une seule qui boucle les
// fige toutes (docs/cartes.md § 4). Au premier gel à plusieurs, chacune est
// rechargée sous un nom à elle, donc dans son processus ; celle qui se fige
// encore est la coupable. Un processus par carte dès le départ coûterait trop
// de mémoire à un grand canevas.

export interface Membre {
  id: string;
  recharger: () => void;
}

export function creerVoisinage() {
  /** Les cartes chargées sous le nom commun. */
  const ensemble = new Set<Membre>();
  const gels = new Map<string, number>();
  const nombre = (id: string) => gels.get(id) ?? 0;
  const compter = (id: string) => gels.set(id, nombre(id) + 1);
  return {
    /** Combien de fois la carte a dû changer de processus ; 0 : le commun. */
    gels: nombre,
    charger(m: Membre) {
      if (nombre(m.id) === 0) ensemble.add(m);
    },
    sortir(m: Membre) {
      ensemble.delete(m);
    },
    /** La carte ne répond plus. `true` : c'est bien elle ; `false` : elle et
     * ses voisines sont rechargées chacune de son côté. */
    geler(m: Membre): boolean {
      if (!ensemble.has(m) || ensemble.size === 1) {
        ensemble.delete(m);
        compter(m.id);
        return true;
      }
      const suspectes = [...ensemble];
      ensemble.clear();
      for (const s of suspectes) compter(s.id);
      for (const s of suspectes) s.recharger();
      return false;
    },
  };
}

/** Le voisinage des cartes de cette page. */
export const voisinage = creerVoisinage();

const essais = new Map<string, Promise<boolean>>();

/** Ce navigateur joint-il l'adresse propre d'une carte ? Certains ne
 * connaissent pas les noms `*.localhost`, et un autre appareil n'en a pas. */
export function joignable(adresse: string, aller: (u: string, o: RequestInit) => Promise<unknown> = fetch): Promise<boolean> {
  const u = new URL(adresse);
  if (!u.hostname.endsWith(".localhost")) return Promise.resolve(false);
  let essai = essais.get(u.port);
  if (!essai) {
    essai = aller(`${u.origin}/binome.css`, { mode: "no-cors" }).then(
      () => true,
      () => false,
    );
    essais.set(u.port, essai);
  }
  return essai;
}
