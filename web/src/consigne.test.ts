import { describe, expect, it } from "vitest";

import { MAX_CONSIGNE, consigneAGarder, texteConsigne } from "./consigne";

describe("la consigne des agents", () => {
  it("montre celle de Binome tant qu'il n'y en a pas d'autre", () => {
    expect(texteConsigne("", "Celle de Binome.\n")).toBe("Celle de Binome.");
    expect(texteConsigne(" \n", "Celle de Binome.\n")).toBe("Celle de Binome.");
    expect(texteConsigne("La mienne.\n", "Celle de Binome.")).toBe("La mienne.");
  });

  it("ne garde rien quand le texte est celui de Binome, ou vidé", () => {
    expect(consigneAGarder(" Celle de Binome.", "Celle de Binome.\n")).toBe("");
    expect(consigneAGarder("  ", "Celle de Binome.")).toBe("");
    expect(consigneAGarder(" La mienne. ", "Celle de Binome.")).toBe("La mienne.");
    expect(MAX_CONSIGNE).toBe(20_000);
  });
});
