// Les tunnels d'un back-end de carte (docs/back-end.md, § 4) : des octets vers
// la page de la carte, ou vers les cartes qui déclarent le même nom. Le même
// objet que `binome.tunnel(nom)` dans la page.
//
//   import binome from "binome";
//   const t = binome.tunnel("ecran");
//   t.surMessage = (octets) => t.envoyer(octets);
//
// Un tunnel coupé se rouvre tout seul ; rien n'est rejoué.

import { createConnection } from "node:net";
import { join } from "node:path";

// Où le moteur écoute ; `BINOME_CARTE` le change, pour essayer hors conteneur.
const DOSSIER = process.env.BINOME_CARTE ?? "/run/carte";
const LONGUEUR_MAX = 16 * 1024 * 1024;
const REPRISE_MS = [50, 2000];

/** `erreur` reçoit aussi les erreurs des fonctions ; `binome` y met la sienne,
 * qui les donne à l'agent qui a écrit la carte. */
export const suites = { erreur: undefined };

export function tunnel(nom) {
  const chemin = join(DOSSIER, `tunnel-${nom.replaceAll("/", "-")}.sock`);
  let prise = null;
  let ferme = false;
  let minuteur;
  let attente = REPRISE_MS[0];

  // Une erreur de la fonction se lit dans le journal et dans la carte, sans
  // couper le tunnel.
  const appeler = (f, ...args) => {
    try {
      f?.(...args);
    } catch (e) {
      console.error(e);
      suites.erreur?.(e);
    }
  };

  const relier = () => {
    const p = createConnection(chemin);
    const debut = Date.now();
    let morceaux = [];
    let recus = 0;
    /** Ce qu'il faut avoir reçu avant de regarder. */
    let voulus = 4;
    p.on("connect", () => {
      prise = p;
      appeler(t.surOuverture);
    });
    p.on("data", (morceau) => {
      morceaux.push(morceau);
      recus += morceau.length;
      if (recus < voulus) return;
      let tampon = Buffer.concat(morceaux);
      for (;;) {
        voulus = tampon.length < 4 ? 4 : 4 + tampon.readUInt32BE();
        if (tampon.length < voulus || ferme) break;
        // Une copie : le message ne tient pas tout le tampon en mémoire.
        const message = new Uint8Array(tampon.subarray(4, voulus));
        tampon = tampon.subarray(voulus);
        appeler(t.surMessage, message);
      }
      morceaux = [tampon];
      recus = tampon.length;
    });
    p.on("error", () => {});
    p.on("close", () => {
      const ouvert = prise === p;
      if (ouvert) prise = null;
      if (ferme) return;
      if (ouvert) appeler(t.surFermeture);
      // Une connexion refusée aussitôt ne se redemande pas en boucle.
      attente = Date.now() - debut > 1000 ? REPRISE_MS[0] : Math.min(attente * 2, REPRISE_MS[1]);
      minuteur = setTimeout(relier, attente);
    });
  };

  const partir = (octets) =>
    new Promise((ok, ko) => {
      const o = ArrayBuffer.isView(octets)
        ? Buffer.from(octets.buffer, octets.byteOffset, octets.byteLength)
        : Buffer.from(octets);
      if (o.length > LONGUEUR_MAX) return ko(new Error("Un message fait 16 Mio au plus."));
      if (!prise) return ko(new Error(`Le tunnel « ${nom} » n'est pas ouvert.`));
      const tete = Buffer.alloc(4);
      tete.writeUInt32BE(o.length);
      // La copie : l'appelant peut réutiliser son tableau aussitôt.
      prise.write(Buffer.concat([tete, o]), (e) => (e ? ko(e) : ok()));
    });

  const t = {
    nom,
    surMessage: null,
    surOuverture: null,
    surFermeture: null,
    /** Une promesse, tenue quand le message est parti : l'attendre suit le
     * rythme de l'autre bout. */
    envoyer(octets) {
      const p = partir(octets);
      p.catch(() => {});
      return p;
    },
    /** Ferme pour de bon ; `surFermeture` n'est pas appelée. */
    fermer() {
      ferme = true;
      clearTimeout(minuteur);
      prise?.end();
      prise = null;
    },
  };
  relier();
  return t;
}
