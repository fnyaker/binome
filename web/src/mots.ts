/** Un compte accordé, « 2 éléments » : en français, 0 et 1 sont au singulier. */
export const compter = (n: number, mot: string) => `${n} ${mot}${n > 1 ? "s" : ""}`;
