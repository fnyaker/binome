import { beforeEach, describe, expect, it } from "vitest";

import { LARGEUR_ETROITE, REQUETE_DOIGT, REQUETE_ETROITE, doigt, etroite, suivreEcran } from "./ecran";

/** Un faux `matchMedia` dont on change la réponse. */
function fauxEcran(reponses: Record<string, boolean>) {
  const suivis: Record<string, () => void> = {};
  return {
    matchMedia: (q: string) => ({
      get matches() {
        return reponses[q];
      },
      addEventListener: (nom: string, f: () => void) => nom === "change" && (suivis[q] = f),
    }),
    changer(q: string, v: boolean) {
      reponses[q] = v;
      suivis[q]();
    },
  };
}

beforeEach(() => delete document.documentElement.dataset.vue);

describe("la vue étroite", () => {
  it("est celle d'un PC tant que l'écran n'est pas suivi", () => {
    expect([etroite(), doigt()]).toEqual([false, false]);
  });

  it("se définit une seule fois : 760 px de large, ou un téléphone couché", () => {
    expect(LARGEUR_ETROITE).toBe(760);
    expect(REQUETE_ETROITE).toBe("(max-width: 760px), (max-height: 500px) and (pointer: coarse)");
    expect(REQUETE_DOIGT).toBe("(pointer: coarse)");
  });

  it("se pose sur la racine et suit les changements de taille", () => {
    const e = fauxEcran({ [REQUETE_ETROITE]: true, [REQUETE_DOIGT]: false });
    suivreEcran(e);
    expect([etroite(), doigt()]).toEqual([true, false]);
    expect(document.documentElement.dataset.vue).toBe("etroite");
    e.changer(REQUETE_ETROITE, false);
    expect(etroite()).toBe(false);
    expect(document.documentElement.hasAttribute("data-vue")).toBe(false);
    e.changer(REQUETE_DOIGT, true);
    expect([etroite(), doigt()]).toEqual([false, true]);
    expect(document.documentElement.hasAttribute("data-vue")).toBe(false);
  });
});
