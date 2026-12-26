// Les blocs que l'humain a gardés ou rejetés dans une différence
// (docs/code.md § 3), retenus par ce navigateur.

import { createSignal } from "solid-js";

export type Avis = "garde" | "rejete";

/** Une revue ne porte pas sur plus de blocs que cela. */
const GARDES = 1000;

export function creerRevus(projet: string) {
  const cle = `binome.revus.${projet}`;
  const lus = (): [string, Avis][] => {
    try {
      const l = JSON.parse(localStorage.getItem(cle)!);
      return Array.isArray(l) ? l : [];
    } catch {
      return [];
    }
  };
  const [tous, setTous] = createSignal<ReadonlyMap<string, Avis>>(new Map(lus()));
  return {
    lire: (empreinte: string): Avis | undefined => tous().get(empreinte),
    noter(empreinte: string, avis: Avis | null) {
      const l = [...tous()].filter(([e]) => e !== empreinte);
      if (avis) l.push([empreinte, avis]);
      setTous(new Map(l.slice(-GARDES)));
      try {
        localStorage.setItem(cle, JSON.stringify([...tous()]));
      } catch {
        // Stockage plein : la décision vaut tant que la page est ouverte.
      }
    },
  };
}

const parProjet = new Map<string, ReturnType<typeof creerRevus>>();

export function revusDe(projet: string) {
  let r = parProjet.get(projet);
  if (!r) parProjet.set(projet, (r = creerRevus(projet)));
  return r;
}
