import { describe, expect, it } from "vitest";

import type { ChatMessage } from "./chat";
import { type Page, ajouterApres, ajouterAvant, montres, plusAnciens, segmentDe, trou } from "./remonter";

const m = (id: string, channel = "fil") => ({ id, channel, text: id }) as ChatMessage;
const page = (ids: string, plus: Partial<Page> = {}): Page => ({ canal: "fil", messages: ids.split(" ").filter(Boolean).map((i) => m(i)), avant: true, apres: null, ...plus });
const ids = (l: ChatMessage[]) => l.map((x) => x.id).join(" ");
const vifs = ["m7", "m8", "m9"].map((i) => m(i));

describe("remonter le fil", () => {
  it("rien de chargé : les derniers messages seuls", () => {
    expect(montres(undefined, vifs)).toEqual({ avant: [], apres: vifs });
    expect(trou(undefined, vifs)).toBe(false);
  });

  it("une page ancienne se range avant, avec un trou tant que les deux ne se touchent pas", () => {
    const s = segmentDe(page("m2 m3", { apres: "m4" }));
    expect(ids(montres(s, vifs).avant)).toBe("m2 m3");
    expect(trou(s, vifs)).toBe(true);
    const plus = ajouterApres(s, page("m4 m5", { apres: "m6" }));
    expect(ids(plus.messages)).toBe("m2 m3 m4 m5");
    expect(trou(plus, vifs)).toBe(true);
    // La page suivante mord sur les derniers : rien en double, plus de trou.
    const tout = ajouterApres(plus, page("m6 m7 m8", { apres: "m9" }));
    expect(ids(montres(tout, vifs).avant)).toBe("m2 m3 m4 m5 m6");
    expect(ids(montres(tout, vifs).apres)).toBe("m7 m8 m9");
    expect(trou(tout, vifs)).toBe(false);
  });

  it("le message d'après est le premier des derniers : tout se suit", () => {
    expect(trou(segmentDe(page("m5 m6", { apres: "m7" })), vifs)).toBe(false);
  });

  it("un seul message en commun suffit, même si le suivant a disparu", () => {
    expect(trou(segmentDe(page("m6 m7", { apres: null })), vifs)).toBe(false);
  });

  it("une page vide ne fait pas de trou", () => {
    expect(trou(segmentDe(page("", { avant: false })), vifs)).toBe(false);
    expect(trou(segmentDe(page("m1")), [])).toBe(false);
  });

  it("après une longue absence, les derniers messages ne touchent plus la page : le trou se dit", () => {
    const s = segmentDe(page("m5 m6", { apres: "m7" }));
    expect(trou(s, [m("m300")])).toBe(true);
    expect(trou(segmentDe(page("m8 m9")), [m("m300")])).toBe(true);
  });

  it("ce qui vient d'avant se range en tête et dit s'il en reste", () => {
    const s = segmentDe(page("m2 m3", { apres: "m4" }));
    const plus = ajouterAvant(s, page("m0 m1", { avant: false, apres: "m2" }));
    expect(ids(plus.messages)).toBe("m0 m1 m2 m3");
    expect([plus.avant, plus.apres]).toEqual([false, "m4"]);
    expect(ajouterApres(plus, page("m4", { apres: null }))).toMatchObject({ avant: false, apres: null });
    // Demandé deux fois, un message ne se montre qu'une.
    expect(ids(ajouterAvant(s, page("m1 m2")).messages)).toBe("m1 m2 m3");
    expect(ids(ajouterApres(s, page("m3 m4")).messages)).toBe("m2 m3 m4");
  });

  it("propose les plus anciens s'il peut y en avoir", () => {
    expect(plusAnciens(undefined, 199)).toBe(false);
    expect(plusAnciens(undefined, 200)).toBe(true);
    expect(plusAnciens(segmentDe(page("m2")), 3)).toBe(true);
    expect(plusAnciens(segmentDe(page("m0", { avant: false })), 200)).toBe(false);
  });
});
