// PhotoCraft n'offre rien, contrairement aux trois autres, à la page qui le porte.
// La carte passe par ce qu'il attend d'un navigateur : un fichier déposé l'ouvre,
// ses téléchargements sont ses enregistrements, ses préférences sont les nôtres.
//
// « Enregistrer » y rend un .psd, grâce à `nomDepose`. La carte lui demande alors aussi
// l'image à plat : elle garde l'image à sa place, et ses calques à côté.
const Pont = (() => {
  const PREFERENCES = {
    general: { autoShowHomeScreen: false },
    interface: { language: "fr" },
    // L'image à plat n'a pas de raccourci au départ : un que personne ne tape.
    shortcuts: { "file.export.quickExportAsPng": "Cmd+Alt+Shift+F12" },
  };
  const ENREGISTRER = { key: "s", code: "KeyS", ctrlKey: true };
  const A_PLAT = { key: "F12", code: "F12", ctrlKey: true, altKey: true, shiftKey: true };
  /** Ce qu'il met à rendre une image, au plus ; au-delà, on le dit. */
  const PATIENCE = 30_000;
  const TYPES = { jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp" };

  const sansExtension = (nom) => nom.replace(/\.[^.]*$/, "");
  /**
   * Le nom sous lequel il reçoit l'image `nom`, ou ses `calques`. Depuis la 0.25,
   * il enregistre une image sans calque dans son propre format s'il connaît son
   * extension, après une fenêtre de réglages pour un .jpg. L'espace la lui cache ;
   * il reconnaît l'image à son contenu, et propose alors un .psd.
   */
  const nomDepose = (nom, calques) => (calques ? `${sansExtension(nom)}.psd` : /\.psd$/i.test(nom) ? nom : `${nom} `);
  /** Ce que l'image à plat ne garderait pas : un texte, un objet, un style, un masque. */
  const REGLAGES = ["TySh", "SoLd", "SoLE", "PlLd", "vmsk", "vsms", "lfx2", "adjL"];

  /** Un .psd a-t-il plus que des pixels sur un seul calque ? */
  function aDesCalques(psd) {
    const vue = new DataView(psd.buffer, psd.byteOffset, psd.byteLength);
    // En-tête, puis trois sections précédées de leur longueur ; la troisième
    // commence par les calques et leur nombre (négatif : avec transparence).
    let p = 26;
    for (let i = 0; i < 2; i++) p += 4 + vue.getUint32(p);
    const fin = p + 4 + vue.getUint32(p);
    if (fin < p + 10) return false;
    if (Math.abs(vue.getInt16(p + 8)) > 1) return true;
    const lettres = [..."8BIM"].map((c) => c.charCodeAt(0));
    for (let i = p + 10; i < fin - 8; i++)
      if (lettres.every((c, j) => psd[i + j] === c) && REGLAGES.includes(String.fromCharCode(...psd.subarray(i + 4, i + 8)))) return true;
    return false;
  }

  /**
   * Ce que deviennent les fichiers que le logiciel donne, pour l'image `nom`.
   * `aPlat()` lui demande l'image à plat, `convertir(png, type)` la met au format
   * de `nom`, `rendre(detail)` et `rate(raison)` vont à la carte. `rangee` : des
   * calques sont déjà à côté ; ils suivent l'image, même s'il n'en reste qu'un.
   */
  function creerReception({ nom, rangee, aPlat, convertir, rendre, rate, patience = PATIENCE }) {
    const tige = sansExtension(nom);
    const ext = nom.slice(tige.length + 1).toLowerCase();
    let calques = null;
    let minuterie = 0;
    const attendre = () => {
      clearTimeout(minuterie);
      minuterie = setTimeout(() => {
        calques = null;
        rate(binome.texte("PhotoCraft n'a pas rendu l'image. Une de ses fenêtres attend peut-être une réponse : ferme-la, puis réessaie."));
      }, patience);
    };
    return {
      attendre,
      async recevoir(donne, octets) {
        if (donne === `${tige}.psd`) {
          if (ext === "psd") {
            clearTimeout(minuterie);
            return rendre({ name: nom, bytes: octets });
          }
          calques = octets;
          attendre();
          return aPlat();
        }
        if (donne !== `${tige}.png` || !calques) return rendre({ name: donne, bytes: octets, export: true });
        clearTimeout(minuterie);
        rangee ||= aDesCalques(calques);
        const garder = rangee ? calques : null;
        calques = null;
        try {
          rendre({ name: nom, bytes: TYPES[ext] ? await convertir(octets, TYPES[ext]) : octets, calques: garder });
        } catch (e) {
          rate(binome.texte("l'image n'a pas pu être mise en .{ext} ({raison}).", { ext, raison: e.message }));
        }
      },
    };
  }

  // ---- Avec la page ----

  let scene = null;
  let reception = null;
  let brancher = null;
  /** Le logiciel ne sait pas qu'un téléchargement a abouti : il se croit toujours
   * modifié. On compte donc les gestes faits depuis le dernier enregistrement. */
  let touche = false;

  function taper(touches) {
    scene.focus();
    // Le logiciel écoute l'élément qui a le clavier : la scène, ou son champ caché.
    for (const type of ["keydown", "keyup"])
      document.activeElement.dispatchEvent(new KeyboardEvent(type, { bubbles: true, cancelable: true, ...touches }));
  }

  /** Une carte n'a pas de stockage ; celui-ci dure le temps de la page. */
  function poserPreferences() {
    const valeurs = new Map([["photocraft.preferences", JSON.stringify(PREFERENCES)]]);
    const value = { getItem: (c) => valeurs.get(c) ?? null, setItem: (c, v) => valeurs.set(c, v), removeItem: (c) => valeurs.delete(c) };
    Object.defineProperty(window, "localStorage", { configurable: true, value });
  }

  function prendreLesTelechargements() {
    const blobs = new Map();
    const creer = URL.createObjectURL;
    URL.createObjectURL = (objet) => {
      const adresse = creer.call(URL, objet);
      blobs.set(adresse, objet);
      return adresse;
    };
    HTMLAnchorElement.prototype.click = function () {
      const blob = blobs.get(this.href);
      // Un lien vers un site : une carte n'en ouvre pas ainsi.
      if (!blob) return;
      blobs.delete(this.href);
      touche = false;
      void blob.arrayBuffer().then((b) => reception.recevoir(this.download, new Uint8Array(b)));
    };
  }

  async function convertir(png, type) {
    const image = await createImageBitmap(new Blob([png]));
    const toile = new OffscreenCanvas(image.width, image.height);
    const dessin = toile.getContext("2d");
    // Le JPEG n'a pas de transparence : du blanc dessous, plutôt que du noir.
    if (type === "image/jpeg") {
      const { width, height } = toile;
      dessin.putImageData(new ImageData(new Uint8ClampedArray(width * height * 4).fill(255), width, height), 0, 0);
    }
    dessin.drawImage(image, 0, 0);
    const fait = await toile.convertToBlob({ type, quality: 0.92 });
    if (fait.type !== type) throw new Error(binome.texte("ce navigateur ne sait pas l'écrire"));
    return new Uint8Array(await fait.arrayBuffer());
  }

  return {
    aDesCalques,
    nomDepose,
    creerReception,
    preparer() {
      poserPreferences();
      prendreLesTelechargements();
    },
    brancher(canvas, suites) {
      scene = canvas;
      brancher = suites;
      const attente = document.getElementById("photocraft_loading");
      // Il l'enlève une fois prêt ; sinon il y écrit pourquoi.
      new MutationObserver((_, veille) => {
        if (attente.isConnected && !attente.textContent) return;
        veille.disconnect();
        if (attente.isConnected) suites.rate(attente.textContent);
        else suites.pret();
      }).observe(attente.parentElement, { childList: true, subtree: true, characterData: true });
      for (const geste of ["pointerdown", "keydown"]) canvas.parentElement.addEventListener(geste, (e) => (touche ||= e.isTrusted), true);
      setInterval(() => {
        // Il refuse de quitter la page tant qu'il a quelque chose à enregistrer.
        const garde = !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
        suites.modifie(touche && garde);
      }, 500);
    },
    /** `calques` : c'est le .psd rangé à côté de l'image qu'on ouvre ; `rangee` : il
     * y en a un. */
    ouvrir(canvas, nom, octets, { calques, rangee }) {
      reception = creerReception({ nom, rangee, aPlat: () => taper(A_PLAT), convertir, rendre: brancher.enregistrer, rate: brancher.manque });
      // Il lit deux fois un fichier déposé, et l'ouvrirait deux fois : la seconde
      // lecture n'aboutit pas.
      const fichier = new File([octets], nomDepose(nom, calques));
      let lu = false;
      fichier.arrayBuffer = () => (lu ? new Promise(() => {}) : ((lu = true), Promise.resolve(octets.buffer)));
      const depot = new DragEvent("drop", { bubbles: true, cancelable: true });
      Object.defineProperty(depot, "dataTransfer", { value: { files: [fichier], items: [], types: ["Files"] } });
      canvas.dispatchEvent(depot);
    },
    enregistrer() {
      reception.attendre();
      taper(ENREGISTRER);
    },
  };
})();
