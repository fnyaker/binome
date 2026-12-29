// Ce que les cartes demandent au pont `binome` pour leurs textes : le français,
// ou le catalogue donné.
export const fauxBinome = (catalogue = {}, region = "fr-FR") => ({
  region,
  texte: (cle, valeurs = {}) => (catalogue[cle] ?? cle).replace(/\{(\w+)\}/g, (_, nom) => valeurs[nom]),
});
