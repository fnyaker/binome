// @vitest-environment node
import { expect, it } from "vitest";

import { verifier } from "../../outils/textes";

// Les catalogues suivent le code (docs/langues.md) : même contrôle que
// `node outils/textes.ts verifier`. Stryker réécrit src/ avec ses propres
// chaînes : rien à compter dans sa copie.
it.skipIf(process.cwd().includes(".stryker-tmp"))("chaque texte est traduit, et aucun nouveau n'est en dur", { timeout: 30_000 }, () => {
  const fautes = verifier();
  expect(fautes, fautes.join("\n")).toEqual([]);
});
