import { tr } from "./langues/langue";
/** « d'Ada », « de Bob » : devant un nom. */
export const de = (nom: string) => (/^[aeiouyàâäéèêëîïôöùûü]/i.test(nom) ? tr("d'{nom}", { nom }) : tr("de {nom}", { nom }));
