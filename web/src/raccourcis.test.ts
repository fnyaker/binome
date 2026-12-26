import { describe, expect, it } from "vitest";

import { raccourcis } from "./raccourcis";

const touches = (g: ReturnType<typeof raccourcis>, geste: string) => g.flatMap((x) => x.lignes).find((l) => l.geste === geste)?.touches;

describe("les raccourcis", () => {
  it("ceux que l'humain a réglés sont dits tels qu'il les a réglés", () => {
    const g = raccourcis({ emergencyShortcut: "Ctrl+Alt+K", voiceShortcut: "Alt+V", captureShortcut: "Ctrl+Alt+C" });
    expect(touches(g, "Arrêt d'urgence")).toBe("Ctrl+Alt+K");
    expect(touches(g, "Maintenir pour parler")).toBe("Alt+V");
    expect(touches(g, "Capturer l'écran partagé")).toBe("Ctrl+Alt+C");
  });

  it("sans les réglages, ceux qui en dépendent se taisent", () => {
    const g = raccourcis(null);
    expect(touches(g, "Arrêt d'urgence")).toBeUndefined();
    expect(touches(g, "Annuler")).toBe("Ctrl+Z");
    expect(touches(g, "Chercher et agir")).toBe("Ctrl+K");
    expect(g.map((x) => x.titre)).toEqual(["Partout", "Canevas", "Fil"]);
    expect(g.map((x) => x.lignes.length)).toEqual([4, 12, 5]);
  });

  it("un geste n'est dit qu'une fois", () => {
    const gestes = raccourcis(null).flatMap((g) => g.lignes.map((l) => `${g.titre} ${l.geste}`));
    expect(new Set(gestes).size).toBe(gestes.length);
  });
});
