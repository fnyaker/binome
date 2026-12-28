// Les documents d'une carte, vus de son back-end (docs/back-end.md § 5).
//
// Un gros contenu ne passe pas dans un message : on le dépose, et le message
// porte sa référence, { document, nom, type, taille }.
//
//   const reference = await deposer(octets, { nom: "mesures.csv", type: "text/csv" });
//   const octets = await lire(reference);
//
// `deposerFichier` et `lireDans` font de même sans charger le document en
// mémoire. Une promesse rejetée porte un message prêt à montrer.

import { createReadStream, createWriteStream } from "node:fs";
import { stat } from "node:fs/promises";
import { connect } from "node:net";
import { basename } from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";

let prise = "/run/carte/documents.sock";

/** Change l'adresse de la prise (les tests). */
export const surPrise = (chemin) => {
  prise = chemin;
};

/** Dépose un texte ou des octets ; rend la référence. */
export async function deposer(contenu, { nom = "document", type = "" } = {}) {
  const texte = typeof contenu === "string";
  const octets = texte
    ? Buffer.from(contenu)
    : ArrayBuffer.isView(contenu)
      ? Buffer.from(contenu.buffer, contenu.byteOffset, contenu.byteLength)
      : Buffer.from(contenu);
  // Un tableau : `Readable.from(octets)` ne dirait rien d'un contenu vide.
  return envoyer(Readable.from([octets]), octets.length, nom, type || (texte ? "text/plain" : ""));
}

/** Dépose un fichier du conteneur ; rend la référence. */
export async function deposerFichier(chemin, { nom = basename(chemin), type = "" } = {}) {
  const { size } = await stat(chemin);
  return envoyer(createReadStream(chemin), size, nom, type);
}

/** Les octets d'un document, dans un `Buffer`. */
export async function lire(reference) {
  const morceaux = [];
  for await (const m of recevoir(reference)) morceaux.push(m);
  return Buffer.concat(morceaux);
}

/** Écrit un document dans un fichier du conteneur. */
export async function lireDans(reference, chemin) {
  await pipeline(recevoir(reference), createWriteStream(chemin));
}

const ligneDe = (demande) => `${JSON.stringify(demande)}\n`;

/** Lit la ligne de réponse ; rend la réponse et les octets venus avec elle. */
async function repondre(lecture) {
  let vus = Buffer.alloc(0);
  for (;;) {
    const fin = vus.indexOf(10);
    if (fin >= 0) {
      const reponse = JSON.parse(vus.subarray(0, fin).toString());
      if (reponse.erreur !== undefined) throw new Error(reponse.erreur);
      return [reponse, vus.subarray(fin + 1)];
    }
    const { value, done } = await lecture.next();
    if (done) throw new Error("Binome a coupé la connexion.");
    vus = Buffer.concat([vus, value]);
  }
}

async function envoyer(source, taille, nom, type) {
  const s = connect({ path: prise, allowHalfOpen: true });
  try {
    s.write(ligneDe({ op: "deposer", nom, type, taille }));
    await pipeline(source, s, { end: false });
    s.end();
    return (await repondre(s[Symbol.asyncIterator]()))[0];
  } finally {
    s.destroy();
  }
}

async function* recevoir(reference) {
  const document = typeof reference === "string" ? reference : reference.document;
  const s = connect(prise);
  try {
    s.write(ligneDe({ op: "lire", document }));
    const lecture = s[Symbol.asyncIterator]();
    const [{ taille }, debut] = await repondre(lecture);
    let reste = taille - debut.length;
    if (debut.length) yield debut;
    while (reste > 0) {
      const { value, done } = await lecture.next();
      if (done) throw new Error("Lecture interrompue.");
      reste -= value.length;
      yield value;
    }
  } finally {
    s.destroy();
  }
}
