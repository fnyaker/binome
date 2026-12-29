// Les textes du pont lui-même (docs/langues.md § 5), à part de ceux des cartes.

import { traducteur } from "../langues/petit";
import en from "./pont.en.json";

export const { texte } = traducteur({ en });
