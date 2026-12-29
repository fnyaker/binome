// Les licences jointes : lesquelles passent, et ce qu'on écrit de chacune.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";

import { donneesDeLangue, origine, permise, rassembler } from "../licences.mjs";

const travail = mkdtempSync(join(tmpdir(), "licences-"));
after(() => rmSync(travail, { recursive: true }));
const poser = (chemin, texte) => {
  mkdirSync(dirname(join(travail, chemin)), { recursive: true });
  writeFileSync(join(travail, chemin), texte);
};

test("une licence passe si l'une des façons de la satisfaire est permise", () => {
  for (const bonne of ["MIT", "MIT/Apache-2.0", "Apache-2.0 OR GPL-2.0-only", "GPL-3.0-only OR MIT", "(MIT OR Apache-2.0) AND Unicode-3.0", "MIT AND (GPL-3.0-only OR ISC)", "Apache-2.0 WITH LLVM-exception OR GPL-2.0-only"])
    assert.equal(permise(bonne), true, bonne);
  for (const fausse of [null, undefined, "", "GPL-3.0-only", "MIT AND GPL-3.0-only", "GPL-3.0-only AND MIT OR AGPL-3.0-only", "MIT WITH Autre-exception", "MIT Apache-2.0", "(MIT", "MIT)", "MIT OR"])
    assert.equal(permise(fausse), false, String(fausse));
});

test("chaque bibliothèque est nommée, chaque texte est donné une fois", () => {
  poser("a/LICENSE-MIT", "Texte commun\r\n");
  poser("a/src.rs", "pas une licence");
  poser("a/license.rs", "du code");
  poser("b/LICENCE", "Texte commun\n");
  poser("b/licenses/police/OFL.txt", "Texte de la police");
  poser("depot/NOTICE", "Mention du dépôt");
  poser("depot/c/Cargo.toml", "");
  poser("d/Cargo.toml", "");
  const b = (nom, plus) => ({ nom, version: "1.0.0", licence: "MIT", dossier: join(travail, nom), ...plus });
  const texte = rassembler([b("d", { auteurs: ["Zoé"] }), b("depot/c", { racine: join(travail, "depot") }), b("b", { source: "https://b.fr" }), b("a")]);
  assert.deepEqual(texte.match(/^- .*$/gm), [
    "- a 1.0.0 : MIT",
    "- b 1.0.0 : MIT (https://b.fr)",
    "- d 1.0.0 : MIT ; pas de texte joint par ses auteurs : Zoé",
    "- depot/c 1.0.0 : MIT",
  ]);
  assert.equal(texte.split("Texte commun").length, 2);
  assert.match(texte, /=\na 1\.0\.0, b 1\.0\.0\n=+\n\nTexte commun\n/);
  assert.match(texte, /=\nb 1\.0\.0\n=+\n\nTexte de la police\n/);
  assert.match(texte, /=\ndepot\/c 1\.0\.0\n=+\n\nMention du dépôt\n/);
  assert.doesNotMatch(texte, /du code|pas une licence/);
  assert.doesNotMatch(texte, /Independent JPEG Group/);
  assert.match(rassembler([b("a", { licence: "MIT AND IJG" })]), /based in part on the work of the Independent JPEG Group\./);
  assert.throws(() => rassembler([b("a", { licence: "GPL-3.0-only" }), b("b", { licence: null })]), /a 1\.0\.0 : « GPL-3\.0-only »\nb 1\.0\.0 : « aucune »/);
});

test("on sait où prendre les sources de chaque bibliothèque", () => {
  assert.equal(origine({ name: "a", version: "1.2.3", source: "registry+https://github.com/rust-lang/crates.io-index" }), "https://crates.io/crates/a/1.2.3");
  assert.equal(origine({ name: "a", version: "1.2.3", source: "git+https://github.com/x/egui.git?rev=ab#abcdef" }), "https://github.com/x/egui/tree/abcdef");
  assert.equal(origine({ name: "a", version: "1.2.3", source: null }), null);
});

test("les données de langue gardent leurs mentions, et rien des autres", () => {
  poser("i18n/ATTRIBUTION.md", "Qui a traduit\n");
  assert.equal(donneesDeLangue(join(travail, "i18n")), "Qui a traduit\n");
  poser("i18n/language-data/de/hyphenation.pat", "% Copyright Zoé\n%\n\n\\patterns{\n% dedans\na1b}\n");
  poser("i18n/language-data/en/LICENCE-SCOWL.txt", "Texte SCOWL");
  poser("i18n/language-data/uk/LICENCE-SCOWL.txt", "Texte SCOWL");
  poser("i18n/language-data/en/mots.dic", "mot");
  poser("i18n/language-data/licences/GPL-3.0-only.txt", "GPL");
  const texte = donneesDeLangue(join(travail, "i18n"));
  assert.match(texte, /language-data\/de\/hyphenation\.pat\n=+\n\n% Copyright Zoé\n%\n\n/);
  assert.equal(texte.split("Texte SCOWL").length, 2);
  assert.doesNotMatch(texte, /patterns|dedans|GPL|\nmot/);
});
