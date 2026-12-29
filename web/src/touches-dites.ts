// Les combinaisons de touches telles qu'on les dit dans la langue de Binome, et
// celles qui ne peuvent pas servir. À part de touches.ts, que le pont des cartes
// copie sans les catalogues.

import { langue, tr } from "./langues/langue";

/** Le nom de chaque touche. « Ctrl+Maj+Z » s'enregistre en français. */
const DITES = (): Record<string, string> => ({
  Maj: tr("Maj||touche"),
  Espace: tr("Espace||touche"),
  Suppr: tr("Suppr||touche"),
  "Retour arrière": tr("Retour arrière||touche"),
  Entrée: tr("Entrée||touche"),
  Échap: tr("Échap||touche"),
  Inser: tr("Inser||touche"),
  Début: tr("Début||touche"),
  Fin: tr("Fin||touche"),
  "Page haut": tr("Page haut||touche"),
  "Page bas": tr("Page bas||touche"),
  "Flèche haut": tr("Flèche haut||touche"),
  "Flèche bas": tr("Flèche bas||touche"),
  "Flèche gauche": tr("Flèche gauche||touche"),
  "Flèche droite": tr("Flèche droite||touche"),
  Flèches: tr("Flèches||touche"),
  clic: tr("clic||geste"),
  glisser: tr("glisser||geste"),
  "Double-clic": tr("Double-clic||geste"),
  "Double-clic sur son en-tête": tr("Double-clic sur son en-tête||geste"),
  "champ vide": tr("champ vide||geste"),
});

/** Une combinaison (« Ctrl+Maj+Suppr »), ou plusieurs (« Entrée, Échap »), dans la langue de l'interface. */
export function dite(combinaison: string): string {
  if (langue() === "fr") return combinaison;
  const noms = DITES();
  // « Ctrl++ » : la touche est le signe lui-même.
  return combinaison
    .split(", ")
    .map((c) => c.replace(/[^+]+/g, (t) => noms[t] ?? t))
    .join(", ");
}

const NAVIGATEUR = ["Ctrl+T", "Ctrl+N", "Ctrl+W", "Ctrl+Maj+T", "Ctrl+Maj+N", "Ctrl+Maj+W"];
const COPIER = ["Ctrl+C", "Ctrl+X", "Ctrl+V"];
const CIRCULER = /(^|\+)(Entrée|Tab|Échap|Flèche .*)$/;
/** Seules, elles n'écrivent rien ; « ? » est là d'origine. */
const SEULES = /^(\?|Suppr|Retour arrière|Inser|Début|Fin|Page .*|F\d+)$/;

/** Pourquoi une combinaison ne peut pas être un raccourci ; `null` : elle peut. */
export function refusDe(c: string): string | null {
  if (COPIER.includes(c) || CIRCULER.test(c)) return tr("« {touches} » sert déjà à circuler, à valider ou à copier.", { touches: dite(c) });
  if (NAVIGATEUR.includes(c)) return tr("« {touches} » est gardé par le navigateur : Binome ne le verrait pas.", { touches: dite(c) });
  if (/^(Ctrl|Alt|Maj)\+/.test(c) || SEULES.test(c)) return null;
  return tr("« {touches} » seule sert à écrire et aux outils des cartes : ajoute Ctrl, Alt ou Maj.", { touches: dite(c) });
}
