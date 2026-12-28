// Un faux build, comme en rend compiler.sh : le strict nécessaire pour emballer.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const section = (id, ...octets) => [id, octets.length, ...octets];
const nommee = (nom, ...suite) => section(0, nom.length, ...Buffer.from(nom), ...suite);
const ENTETE = [0, 0x61, 0x73, 0x6d, 1, 0, 0, 0];
const TYPES = section(1, 0);
const OUTILS = nommee("target_features", 7);
/** Le module attendu dans le paquet : sans ses sections de débogage. */
export const ALLEGE = [...ENTETE, ...TYPES, ...OUTILS];
export const LICENCES = ["LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md", "BIBLIOTHEQUES-RUST.txt"];

/** Le programme de PhotoCraft pour les agents ; le faux dit ses arguments. */
export const OUTIL = "photocraft-cli-x86_64";

export function faireBuild(appli, d) {
  mkdirSync(join(d, "snippets/a"), { recursive: true });
  mkdirSync(join(d, "licences"), { recursive: true });
  writeFileSync(join(d, `${appli}-web.js`), "export default 1;");
  writeFileSync(join(d, `${appli}-web_bg.wasm`), Buffer.from([...ENTETE, ...TYPES, ...nommee("name", 1, 2, 3), ...nommee(".debug_info", 1), ...OUTILS]));
  writeFileSync(join(d, "snippets/a/inline0.js"), "export {};");
  for (const f of LICENCES) writeFileSync(join(d, "licences", f), `texte de ${f}`);
  if (appli === "photocraft") writeFileSync(join(d, OUTIL), "#!/bin/sh\nprintf '%s\\n' \"$@\"\n");
  return d;
}
