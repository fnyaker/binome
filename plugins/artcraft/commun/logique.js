// Ce que la carte décide sans toucher à la page : ce qu'elle montre au repos,
// et ce que devient un enregistrement. Essayé par tests/logique.test.mjs.
const Logique = (() => {
  /** Ce que Binome écrit d'un coup, au plus (docs/cartes.md § 14). */
  const MAX_ECRITURE = 64 * 1024 * 1024;

  const nomDe = (chemin) => chemin.slice(chemin.lastIndexOf("/") + 1);
  const extension = (nom) => {
    const point = nom.lastIndexOf(".");
    return point > 0 ? nom.slice(point + 1).toLowerCase() : "";
  };
  /** « 12 o », « 6,6 Kio », « 3,2 Mio ». */
  const taille = (octets) => {
    const [n, unite] = octets < 1024 ? [octets, "o"] : octets < 1024 ** 2 ? [octets / 1024, "Kio"] : [octets / 1024 ** 2, "Mio"];
    return `${String(Math.round(n * 10) / 10).replace(".", ",")} ${unite}`;
  };
  /** Un pourcentage entier, ou `null` quand le poids total n'est pas connu. */
  const pourcent = (lus, total) => (total > 0 ? Math.min(100, Math.floor((lus / total) * 100)) : null);
  const pareils = (a, b) => a.length === b.length && a.every((o, i) => o === b[i]);

  /** Ce que montre la carte avant d'ouvrir le logiciel. */
  function repos({ fichier, trouves, appli, rangee = false }) {
    const voulu = (fichier ?? "").trim();
    if (!voulu) return { sorte: "choisir", texte: `Choisis ${appli.exemple} du projet, et cette carte l'ouvrira avec ${appli.nom}.` };
    if (trouves.length === 0)
      return { sorte: "absent", texte: `« ${voulu} » n'est pas dans le projet. Il a peut-être été déplacé ou renommé.` };
    if (trouves.length > 1) return { sorte: "choisir", texte: `« ${voulu} » désigne plusieurs fichiers : choisis-en un seul.` };
    const [{ chemin, taille: poids }] = trouves;
    const ext = extension(chemin);
    let avis = "";
    if (!appli.formats.includes(ext))
      avis = `${appli.nom} pourra peut-être le montrer, mais pas l'enregistrer ${ext ? `en .${ext}` : "dans ce format"}.`;
    else if (poids > MAX_ECRITURE) avis = "Il fait plus de 64 Mio : tu pourras le lire, mais Binome ne pourra pas l'enregistrer.";
    if (rangee) avis = "Ses calques sont rangés à côté. Ouvrir l'image seule puis l'enregistrer les remplace.";
    return { sorte: "pret", chemin, nom: nomDe(chemin), taille: taille(poids), avis, rangee };
  }

  /**
   * Un fichier ouvert dans le logiciel, et ce qu'il devient. `lire()` et
   * `ecrire(octets)` vont au disque, `ranger(calques)` y met les calques d'une
   * image, à côté d'elle ; `changer(vue)` dit que la vue a changé.
   * Le logiciel se croit enregistré dès qu'il a donné ses octets : ici, un
   * fichier est enregistré quand il est écrit. Une écriture qui dure plus que
   * `patience` (ms) attend sans doute l'accord de l'humain.
   */
  function creerSession({ chemin, lire, ecrire, ranger, changer, patience = 1500 }) {
    const nom = nomDe(chemin);
    /** Les noms sous lesquels le logiciel enregistre ce fichier. */
    const noms = new Set([nom.trim()]);
    /** Les octets que le disque avait la dernière fois. */
    let connu = null;
    /** Le logiciel a des modifications qu'il n'a pas données. */
    let modifie = false;
    /** Ce qu'il a donné, ou que l'humain garde, n'est pas dans le fichier. */
    let retenu = false;
    let ecriture = false;
    let attend = false;
    let dejaEcrit = false;
    let echec = null;
    /** Un « enregistrer sous » ou une copie qu'on n'a pas écrit. */
    let refus = null;
    /** `null`, `"absent"`, ou les nouveaux octets du disque. */
    let ailleurs = null;
    let remplace = false;
    let depart = false;

    const compris = { id: "compris", texte: "Compris" };
    const horsDuDisque = () => modifie || retenu || ailleurs === "absent";
    const aPerdre = () => horsDuDisque() || ecriture;

    function avis() {
      if (depart)
        return {
          texte: "Fermer maintenant perd ce que tu n'as pas enregistré.",
          actions: [{ id: "quitter", texte: "Fermer quand même" }, { id: "rester", texte: "Rester" }],
        };
      if (echec) return { texte: `« ${nom} » n'est pas enregistré : ${echec.raison}`, actions: [{ id: echec.octets ? "reessayer" : "enregistrer", texte: "Réessayer" }] };
      if (ailleurs === "absent")
        return { texte: `« ${nom} » n'est plus sur le disque. Enregistre pour l'y remettre.`, actions: [{ id: "enregistrer", texte: "Enregistrer" }] };
      if (ailleurs)
        return {
          texte: `« ${nom} » a changé sur le disque.${modifie || retenu ? " Recharger perd ce que tu n'as pas enregistré." : ""}`,
          actions: [{ id: "recharger", texte: "Recharger" }, { id: "garder", texte: "Garder ma version" }],
        };
      if (refus?.copie) return { texte: `Exporter « ${refus.nom} » n'est pas encore possible dans Binome : rien n'a été écrit.`, actions: [compris] };
      if (refus)
        return {
          texte: `Enregistrer sous « ${refus.nom} » n'est pas encore possible dans Binome : rien n'a été écrit.`,
          actions: [...(refus.ici ? [{ id: "ici", texte: `Enregistrer dans « ${nom} »` }] : []), compris],
        };
      if (remplace) return { texte: `« ${nom} » avait changé sur le disque : ton enregistrement a remplacé cette version.`, actions: [compris] };
      return null;
    }

    function statut() {
      if (attend) return { texte: "Attend ton accord dans Binome", ton: "attention" };
      if (ecriture) return { texte: "Enregistrement…", ton: "calme" };
      if (echec) return { texte: "Pas enregistré", ton: "danger" };
      if (horsDuDisque()) return { texte: "Modifié, pas enregistré", ton: "attention" };
      return { texte: dejaEcrit ? "Enregistré" : "À jour", ton: "calme" };
    }

    const vue = () => ({ statut: statut(), avis: avis() });
    const dire = () => changer(vue());

    // Lire et écrire l'un après l'autre : un enregistrement ne se prend pas
    // pour un changement venu d'ailleurs.
    let file = Promise.resolve();
    const suite = (f) => (file = file.then(f));

    const ecrireTout = (octets, calques) =>
      suite(async () => {
        ecriture = true;
        retenu = true;
        // Stryker disable next-line ArrayDeclaration: équivalent, indéfini se lit comme faux.
        [echec, refus, remplace, depart] = [null, null, false, false];
        dire();
        const minuterie = setTimeout(() => {
          attend = true;
          dire();
        }, patience);
        try {
          if (octets.length > MAX_ECRITURE) throw new Error(`il fait ${taille(octets.length)}, et Binome écrit 64 Mio au plus.`);
          if (calques?.length > MAX_ECRITURE) throw new Error(`ses calques font ${taille(calques.length)}, et Binome écrit 64 Mio au plus.`);
          // D'abord eux : si la suite échoue, l'image d'avant est encore là.
          if (calques) await ranger(calques);
          const avant = await lire().catch(() => null);
          await ecrire(octets);
          remplace = avant !== null && !pareils(avant, connu);
          connu = octets;
          ailleurs = null;
          retenu = false;
          dejaEcrit = true;
        } catch (e) {
          echec = { raison: e.message, octets, calques };
        }
        clearTimeout(minuterie);
        [ecriture, attend] = [false, false];
        dire();
      });

    async function enregistrer(detail) {
      const octets = new Uint8Array(detail.bytes);
      const sien = noms.has(detail.name) && !detail.export;
      if (sien) return ecrireTout(octets, detail.calques);
      const memeFormat = extension(detail.name) === extension(nom);
      const copie = !!detail.export || (!detail.saveAs && !memeFormat);
      refus = { nom: detail.name, copie, ici: !copie && memeFormat, octets };
      if (!copie) retenu = true;
      dire();
    }

    const actions = {
      reessayer: () => ecrireTout(echec.octets, echec.calques),
      ici: () => {
        noms.add(refus.nom);
        return ecrireTout(refus.octets);
      },
      garder: () => {
        connu = ailleurs;
        ailleurs = null;
        retenu = true;
      },
      compris: () => {
        refus = null;
        remplace = false;
      },
      rester: () => (depart = false),
    };

    return {
      vue,
      aPerdre,
      enregistrer,
      ouvrir(octets) {
        connu = octets;
      },
      modifie(oui) {
        modifie = oui;
        dire();
      },
      /** Le logiciel n'a rien donné à enregistrer. */
      manque(raison) {
        echec = { raison };
        dire();
      },
      /** Le fichier a peut-être changé sur le disque. */
      disque: () =>
        suite(async () => {
          // Stryker disable next-line ArrowFunction: équivalent, seul « pas d'octets » compte.
          const lu = await lire().catch(() => null);
          ailleurs = !lu ? "absent" : pareils(lu, connu) ? null : lu;
          dire();
        }),
      /** Une réponse à l'avis montré, quand elle ne tient qu'à la session. */
      async agir(id) {
        await actions[id]();
        dire();
      },
      /** Peut-on fermer tout de suite ? Sinon, la carte le demande. */
      fermer() {
        depart = aPerdre();
        dire();
        return !depart;
      },
    };
  }

  return { MAX_ECRITURE, nomDe, extension, taille, pourcent, repos, creerSession };
})();
