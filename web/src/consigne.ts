// La consigne des agents dans les réglages (docs/conversation.md) : gardée
// vide tant que c'est celle de Binome, pour qu'elle suive ses mises à jour.

/** Miroir de `binome_store::heritage::MAX_AGENT_GUIDANCE`. */
export const MAX_CONSIGNE = 20_000;

/** Le texte que les agents reçoivent. */
export const texteConsigne = (valeur: string, deBinome: string): string => (valeur.trim() ? valeur : deBinome).trim();

/** Ce qu'il faut garder de ce que l'humain a écrit. */
export const consigneAGarder = (texte: string, deBinome: string): string =>
  texte.trim() === deBinome.trim() ? "" : texte.trim();
