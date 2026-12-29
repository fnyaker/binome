// Les documents d'essai : des paquets complets, dont chaque lien mène à une pièce.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, posix } from "node:path";
import { after, test } from "node:test";

import { exemple } from "./exemple.mjs";

const travail = mkdtempSync(join(tmpdir(), "exemples-"));
after(() => rmSync(travail, { recursive: true }));

test("l'image d'essai de photocraft", () => {
  const f = join(travail, "photocraft");
  exemple("photocraft", f);
  const b = readFileSync(f);
  assert.equal(b.toString("latin1", 1, 4), "PNG");
  assert.deepEqual([b.readUInt32BE(16), b.readUInt32BE(20)], [800, 600]);
});

for (const appli of ["wordcraft", "gridcraft", "deckcraft"])
  test(`le document d'essai de ${appli}`, () => {
    const f = join(travail, appli);
    exemple(appli, f);
    const dire = (...a) => execFileSync("unzip", [...a], { encoding: "utf8" });
    const noms = dire("-Z1", f).trim().split("\n");
    assert.equal(noms[0], "[Content_Types].xml");
    for (const nom of noms.filter((n) => n.endsWith(".rels"))) {
      const ici = posix.dirname(posix.dirname(nom));
      const cibles = [...dire("-p", f, nom).matchAll(/Target="([^"]+)"/g)].map((m) => posix.join(ici, m[1]));
      assert.ok(cibles.length > 0);
      for (const cible of cibles) assert.ok(noms.includes(cible), `${nom} : ${cible}`);
    }
  });
