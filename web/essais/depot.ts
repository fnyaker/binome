// Les fichiers du dépôt hors de web/, lus par les tests. Stryker les lance dans
// une copie de web/ (`.stryker-tmp`), d'où `..` n'est plus la racine : on remonte.

import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

function racine(): string {
  let ici = process.cwd();
  while (!existsSync(join(ici, "Cargo.lock"))) {
    if (dirname(ici) === ici) throw new Error(`Pas de dépôt au-dessus de ${process.cwd()}`);
    ici = dirname(ici);
  }
  return ici;
}

/** Un fichier du dépôt, son chemin pris de la racine. */
export const lireDuDepot = (chemin: string) => readFileSync(join(racine(), chemin));

/** Le module compilé d'un modèle livré. */
export const moduleLivre = (nom: string) => lireDuDepot(`crates/binome-core/livres/${nom}/carte.wasm`);
