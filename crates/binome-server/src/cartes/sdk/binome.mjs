// Le back-end d'une carte Binome, en JavaScript (docs/back-end.md).
//
//     import binome from "binome";
//     binome.repondreA("doubler", (donnees) => donnees * 2);
//
// La page de la carte appelle alors `await binome.backend.appeler("doubler", 21)`.
// Aucune dépendance.

import { createConnection } from "node:net";
import { join } from "node:path";
import { suites, tunnel } from "./tunnel.mjs";

import * as documents from "./documents.mjs";

const DOSSIER = process.env.BINOME_CARTE ?? "/run/carte";
const socket = createConnection(join(DOSSIER, "carte.sock"));
socket.setEncoding("utf8");

const attentes = new Map();
const fonctions = new Map();
const repondeurs = new Map();
const abonnes = new Set();
const etatChange = new Set();
let numero = 0;
let valeurs = {};
let pret;
const codeFini = new Promise((ok) => (pret = ok));

const envoyer = (message) => new Promise((ok) => socket.write(`${JSON.stringify(message)}\n`, () => ok()));
const texte = (e) => (e instanceof Error ? e.message : String(e));

const operation = (op, args = {}) =>
  new Promise((ok, ko) => {
    if (socket.destroyed) return ko(new Error("Binome a fermé la connexion."));
    numero += 1;
    attentes.set(numero, { ok, ko });
    void envoyer({ n: numero, op, args });
  });

/** Une erreur du code, avec sa ligne ; Binome la donne à l'agent qui l'a écrit. */
export const _signaler = (e) => {
  const pile = e instanceof Error ? (e.stack ?? "") : "";
  const ligne = /principal\.mjs(?:\?[^:]*)?:(\d+)/.exec(pile)?.[1];
  return envoyer({ signal: "erreur", erreur: { message: String(e), pile, ligne: ligne && Number(ligne) } });
};

suites.erreur = _signaler;

const proteger = async (f, ...args) => {
  try {
    await f(...args);
  } catch (e) {
    console.error(e);
    await _signaler(e);
  }
};

const repondreAppel = async (n, { nom, donnees }) => {
  // Le code finit peut-être de s'exécuter : la fonction va être déclarée.
  if (!fonctions.has(nom)) await codeFini;
  const f = fonctions.get(nom);
  if (!f) {
    const connues = [...fonctions.keys()].sort().join(", ") || "aucune";
    return envoyer({ n, ok: false, erreur: `Fonction inconnue du back-end : « ${nom} ». Connues : ${connues}.` });
  }
  try {
    await envoyer({ n, ok: true, valeur: (await f(donnees)) ?? null });
  } catch (e) {
    console.error(e);
    await _signaler(e);
    await envoyer({ n, ok: false, erreur: texte(e) });
  }
};

const repondreQuestion = async (f, e) => {
  try {
    await operation("bus.repondre", { appel: e.horodatage, donnees: (await f(e.donnees, e)) ?? null });
  } catch (x) {
    console.error(x);
    await operation("bus.repondre", { appel: e.horodatage, erreur: texte(x) }).catch(() => {});
  }
};

const remettre = (a, e) => {
  if (e.sujet !== a.sujet || !(e.horodatage > a.vu)) return;
  a.vu = e.horodatage;
  void proteger(a.f, e.donnees, e);
};

const binome = {
  carte: undefined,
  /** Les paramètres du modèle de la carte. */
  parametres: undefined,
  etat: {
    lire: (cle) => structuredClone(cle === undefined ? valeurs : valeurs[cle]),
    /** 64 Kio au plus par clé ; `null` la retire. */
    ecrire: (cle, valeur) => {
      const v = valeur ?? null;
      if (v === null) delete valeurs[cle];
      else valeurs[cle] = structuredClone(v);
      return operation("etat.ecrire", { cle, valeur: v });
    },
    /** `f(etat)` à chaque changement, d'où qu'il vienne. */
    surChangement: (f) => {
      etatChange.add(f);
      return () => etatChange.delete(f);
    },
  },
  /** Déclare la fonction que la page appelle par `binome.backend.appeler(nom)`. */
  repondreA: (nom, f) => void fonctions.set(nom, f),
  emettre: (sujet, donnees, portee) => operation("bus.emettre", { sujet, donnees: donnees ?? null, portee }),
  /** `f(donnees, evenement)`, d'abord avec la dernière valeur. */
  ecouter: async (sujet, f) => {
    const a = { sujet, f, vu: 0 };
    abonnes.add(a);
    const derniere = await operation("bus.ecouter", { sujet });
    if (derniere) remettre(a, derniere);
    return () => void abonnes.delete(a);
  },
  historique: (sujet, nombre = 100) => operation("bus.historique", { sujet, nombre }),
  /** Pose une question aux autres cartes ; `delai` en millisecondes. */
  appeler: async (sujet, donnees, { delai, portee } = {}) =>
    (await operation("bus.appeler", { sujet, donnees: donnees ?? null, delai, portee })).donnees,
  /** Répond aux questions des autres cartes et des agents sur ce sujet. */
  repondre: async (sujet, f) => {
    repondeurs.set(sujet, f);
    await operation("bus.ecouter", { sujet });
  },
  /** Un canal d'octets vers la page : `surMessage`, `surOuverture`, `surFermeture`. */
  tunnel,
  demander: (question, agent) => operation("demander", { question, agent }),
  canevas: {
    lire: (id) => operation("canevas.lire", { id }),
    modifier: (id, champs) => operation("canevas.modifier", { id, champs }),
  },
  flux: { lancer: (nom, entree) => operation("flux.lancer", { nom, entree: entree ?? {} }) },
  memoire: { retenir: (note) => operation("memoire.retenir", { ...note }) },
  /** Les gros contenus que les cartes se passent (docs/back-end.md § 5). */
  documents,
  /** Les fichiers de `manifeste.fichiers` et `fichiersEcrits`. */
  fichiers: {
    /** Un texte, ou un Buffer pour un binaire. */
    lire: async (chemin) => {
      const v = await operation("fichiers.lire", { chemin });
      return v.sorte === "texte" ? v.texte : Buffer.from(v.base64, "base64");
    },
    lister: (motif) => operation("fichiers.lister", { motif }),
    ecrire: (chemin, contenu) =>
      operation(
        "fichiers.ecrire",
        typeof contenu === "string"
          ? { chemin, texte: contenu }
          : { chemin, base64: Buffer.from(contenu).toString("base64") },
      ),
  },
};

const recevoir = (m) => {
  if (m.op === "appel") return void repondreAppel(m.n, m.args);
  if (m.n !== undefined) {
    const a = attentes.get(m.n);
    attentes.delete(m.n);
    return m.ok ? a?.ok(m.valeur) : a?.ko(new Error(m.erreur));
  }
  if (m.evenement === "etat") {
    valeurs = m.etat ?? {};
    for (const f of etatChange) void proteger(f, structuredClone(valeurs));
  } else if (m.evenement === "bus") {
    const e = m.bus;
    const f = repondeurs.get(e.sujet);
    if (!e.appel) for (const a of abonnes) remettre(a, e);
    else if (f) void repondreQuestion(f, e);
  }
};

const depart = Promise.withResolvers();
let reste = "";
socket.on("data", (morceau) => {
  const lignes = (reste + morceau).split("\n");
  reste = lignes.pop();
  for (const ligne of lignes) {
    const m = JSON.parse(ligne);
    if (m.evenement === "depart") depart.resolve(m);
    else recevoir(m);
  }
});
socket.on("error", depart.reject);
// La connexion est finie : Binome arrête la carte, ou s'arrête.
socket.on("close", () => process.exit(0));

const init = await depart.promise;
binome.carte = init.carte;
binome.parametres = init.parametres;
valeurs = init.etat;

export const _attendre = () => pret();
export default binome;
