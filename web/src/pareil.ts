// Ce qui se relit régulièrement revient en objets neufs, même quand rien n'a
// changé. `<For>` referait alors chaque ligne : un bouton enfoncé à cet instant
// perdrait son clic, et le clavier sa place. On garde donc l'ancien.

/** L'ancien s'il dit la même chose, sinon le neuf. */
export const pareil = <T>(avant: T | null | undefined, apres: T): T =>
  JSON.stringify(avant) === JSON.stringify(apres) ? (avant as T) : apres;

/** La nouvelle liste, où chaque élément inchangé est l'ancien. */
export const memes = <T extends { id: string }>(avant: T[], apres: T[]): T[] =>
  apres.map((e) => pareil(avant.find((a) => a.id === e.id), e));
