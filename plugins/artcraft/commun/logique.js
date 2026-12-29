// Ce que la carte décide sans toucher à la page : ce qu'elle montre au repos,
// et ce que devient un enregistrement. Ses textes sont dans en.json. Essayé par tests/logique.test.mjs.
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
    const ecrit = (n) => ({ n: n.toLocaleString(binome.region, { maximumFractionDigits: 1, useGrouping: false }) });
    if (octets < 1024) return binome.texte("{n} o", ecrit(octets));
    return octets < 1024 ** 2 ? binome.texte("{n} Kio", ecrit(octets / 1024)) : binome.texte("{n} Mio", ecrit(octets / 1024 ** 2));
  };
  /** Un pourcentage entier, ou `null` quand le poids total n'est pas connu. */
  const pourcent = (lus, total) => (total > 0 ? Math.min(100, Math.floor((lus / total) * 100)) : null);
  const pareils = (a, b) => a.length === b.length && a.every((o, i) => o === b[i]);

  /** Ce que montre la carte avant d'ouvrir le logiciel. */
  function repos({ fichier, trouves, appli, rangee = false }) {
    const voulu = (fichier ?? "").trim();
    if (!voulu) return { sorte: "choisir", texte: binome.texte("Choisis {exemple} du projet, et cette carte l'ouvrira avec {appli}.", { exemple: binome.texte(appli.exemple), appli: appli.nom }) };
    if (trouves.length === 0)
      return { sorte: "absent", texte: binome.texte("« {voulu} » n'est pas dans le projet. Il a peut-être été déplacé ou renommé.", { voulu }) };
    if (trouves.length > 1) return { sorte: "choisir", texte: binome.texte("« {voulu} » désigne plusieurs fichiers : choisis-en un seul.", { voulu }) };
    const [{ chemin, taille: poids }] = trouves;
    const ext = extension(chemin);
    let avis = "";
    if (!appli.formats.includes(ext))
      avis = ext
        ? binome.texte("{appli} pourra peut-être le montrer, mais pas l'enregistrer en .{ext}.", { appli: appli.nom, ext })
        : binome.texte("{appli} pourra peut-être le montrer, mais pas l'enregistrer dans ce format.", { appli: appli.nom });
    else if (poids > MAX_ECRITURE) avis = binome.texte("Il fait plus de 64 Mio : tu pourras le lire, mais Binome ne pourra pas l'enregistrer.");
    if (rangee) avis = binome.texte("Ses calques sont rangés à côté. Ouvrir l'image seule puis l'enregistrer les remplace.");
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

    const compris = { id: "compris", texte: binome.texte("Compris") };
    const horsDuDisque = () => modifie || retenu || ailleurs === "absent";
    const aPerdre = () => horsDuDisque() || ecriture;

    function avis() {
      if (depart)
        return {
          texte: binome.texte("Fermer maintenant perd ce que tu n'as pas enregistré."),
          actions: [{ id: "quitter", texte: binome.texte("Fermer quand même") }, { id: "rester", texte: binome.texte("Rester") }],
        };
      if (echec) return { texte: binome.texte("« {nom} » n'est pas enregistré : {raison}", { nom, raison: echec.raison }), actions: [{ id: echec.octets ? "reessayer" : "enregistrer", texte: binome.texte("Réessayer") }] };
      if (ailleurs === "absent")
        return { texte: binome.texte("« {nom} » n'est plus sur le disque. Enregistre pour l'y remettre.", { nom }), actions: [{ id: "enregistrer", texte: binome.texte("Enregistrer") }] };
      if (ailleurs)
        return {
          texte:
            modifie || retenu
              ? binome.texte("« {nom} » a changé sur le disque. Recharger perd ce que tu n'as pas enregistré.", { nom })
              : binome.texte("« {nom} » a changé sur le disque.", { nom }),
          actions: [{ id: "recharger", texte: binome.texte("Recharger") }, { id: "garder", texte: binome.texte("Garder ma version") }],
        };
      if (refus?.copie) return { texte: binome.texte("Exporter « {nom} » n'est pas encore possible dans Binome : rien n'a été écrit.", { nom: refus.nom }), actions: [compris] };
      if (refus)
        return {
          texte: binome.texte("Enregistrer sous « {nom} » n'est pas encore possible dans Binome : rien n'a été écrit.", { nom: refus.nom }),
          actions: [...(refus.ici ? [{ id: "ici", texte: binome.texte("Enregistrer dans « {nom} »", { nom }) }] : []), compris],
        };
      if (remplace) return { texte: binome.texte("« {nom} » avait changé sur le disque : ton enregistrement a remplacé cette version.", { nom }), actions: [compris] };
      return null;
    }

    function statut() {
      if (attend) return { texte: binome.texte("Attend ton accord dans Binome"), ton: "attention" };
      if (ecriture) return { texte: binome.texte("Enregistrement…"), ton: "calme" };
      if (echec) return { texte: binome.texte("Pas enregistré"), ton: "danger" };
      if (horsDuDisque()) return { texte: binome.texte("Modifié, pas enregistré"), ton: "attention" };
      return { texte: dejaEcrit ? binome.texte("Enregistré") : binome.texte("À jour"), ton: "calme" };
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
          if (octets.length > MAX_ECRITURE) throw new Error(binome.texte("il fait {taille}, et Binome écrit 64 Mio au plus.", { taille: taille(octets.length) }));
          if (calques?.length > MAX_ECRITURE) throw new Error(binome.texte("ses calques font {taille}, et Binome écrit 64 Mio au plus.", { taille: taille(calques.length) }));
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
