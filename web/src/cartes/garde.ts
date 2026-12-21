// Le chien de garde d'une carte (docs/cartes.md § 4) : sans battement depuis
// 5 secondes (10 au premier chargement) alors que la page est visible, la
// carte est figée.

export const DELAI_MS = 5000;
export const PREMIER_DELAI_MS = 10_000;

export function creerGarde(o: { maintenant: () => number; visible: () => boolean; figer: () => void }) {
  let actif = false;
  let fige = false;
  let dernier = 0;
  let delai = DELAI_MS;
  return {
    /** La carte (re)commence à charger. */
    charger(premier: boolean) {
      actif = true;
      fige = false;
      dernier = o.maintenant();
      delai = premier ? PREMIER_DELAI_MS : DELAI_MS;
    },
    battement() {
      dernier = o.maintenant();
      delai = DELAI_MS;
    },
    /** À appeler régulièrement : fige la carte si elle ne bat plus. */
    verifier() {
      if (!actif || fige) return;
      const t = o.maintenant();
      // Cachée, la page ralentit ses minuteries : on ne compte pas.
      if (!o.visible()) dernier = t;
      else if (t - dernier >= delai) {
        fige = true;
        o.figer();
      }
    },
    fige: () => fige,
    arreter() {
      actif = false;
    },
  };
}
