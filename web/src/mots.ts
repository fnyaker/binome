import { tr } from "./langues/langue";
/** Un compte accordé, « 2 éléments » : en français, 0 et 1 sont au singulier. */
export const compter = (n: number, mot: string) => `${n} ${mot}${n > 1 ? "s" : ""}`;

/** « d'Ada », « de Bob » : devant un nom. */
export const de = (nom: string) => (/^[aeiouyàâäéèêëîïôöùûü]/i.test(nom) ? tr("d'{nom}", { nom }) : tr("de {nom}", { nom }));
