// Le pont côté carte (docs/cartes.md § 4) : définit `window.binome` dans la
// page d'une carte et parle à l'interface par `postMessage`. Construit seul
// dans `web/dist/pont.js` (entrée `pont-entree.ts`) : aucune dépendance.

import { SUITE_MS, peutDefiler } from "../defiler";
import type { Catalogue } from "../langues/langue";
import { type Traducteur, langue, region, traducteur } from "../langues/petit";
import { pressee } from "../touches";
import { type Canal, creerCanal } from "./canal";
import { isoler } from "./isolement";
import { type ModuleRust, type RustDeLaPage, creerRust } from "./module-rust";
import { type Tunnel, creerTunnelsCarte } from "./tunnel-carte";
import { traduirePage } from "./page-traduite";
import { texte } from "./textes-pont";

/** L'objet que le moteur écrit dans la page (`window.__binome`). */
export interface Init {
  carte: string;
  titre: string;
  etat: Record<string, unknown>;
  /** Les paramètres du modèle de la carte (docs/modeles.md) ; `null` sans modèle. */
  parametres?: Record<string, unknown> | null;
  /** `encre`, `papier` ou `systeme`. */
  theme: string;
  /** Son module Rust (docs/rust.md) ; absent : elle n'en a pas. */
  rust?: RustDeLaPage;
  /** Ses textes dans la langue de Binome (`manifeste.textes`), s'il y en a. */
  textes?: Catalogue;
  /** Le plugin dont elle vient (docs/plugins.md § 3), et où sont ses fichiers
   * sur l'origine des cartes ; absent ou `null` : aucun. */
  plugin?: { nom: string; base: string } | null;
  /** Les fins de ligne de la page avant le html et avant le js. */
  lignes: { html: number; js: number };
}

/** Une erreur de la carte, telle que l'interface la reçoit. */
export interface ErreurCarte {
  message: string;
  champ: "js" | "html" | "bibliotheque" | "page" | "bus";
  ligne?: number;
  colonne?: number;
  pile?: string;
}

/** Un événement du bus, tel que la carte le reçoit. */
export interface Evenement {
  sujet: string;
  donnees: unknown;
  de: { id: string; nom: string };
  portee: string;
  canevas?: string;
  horodatage: number;
  /** Une question (`binome.appeler`), qui attend la réponse d'une carte. */
  appel?: boolean;
}

/** Ce qui répond à une question : une valeur, ou une promesse. */
type Repondeur = (donnees: unknown, evenement: Evenement) => unknown;

/** Un abonné du bus : son sujet, sa fonction et le dernier horodatage vu. */
interface Abonne {
  sujet: string;
  f: (donnees: unknown, evenement: Evenement) => void;
  vu: number;
}

export interface Theme {
  nom: string;
  sombre: boolean;
}

/** Un fichier qui a changé sur le disque (docs/cartes.md § 14). */
export interface ChangementFichier {
  chemin: string;
  existe: boolean;
}

/** La référence d'un document déposé (docs/back-end.md § 5) : le type d'échange
 * `document`, à passer telle quelle dans un message ou dans l'état. */
export interface ReferenceDocument {
  document: string;
  nom: string;
  type: string;
  taille: number;
}

/** Un abonné aux changements des fichiers : l'expression de son motif
 * (donnée par le moteur) et sa fonction. */
interface AbonneFichiers {
  re: RegExp;
  f: (changements: ChangementFichier[]) => void;
}

/** Ce qu'une carte reçoit d'une réponse : ce qu'il faut pour charger. */
interface Reponse {
  ok: boolean;
  status: number;
  text(): Promise<string>;
  arrayBuffer(): Promise<ArrayBuffer>;
}

export interface Binome extends Traducteur {
  /** La langue de Binome (`fr`, `en`), et la région pour les nombres et les dates. */
  langue: string;
  region: string;
  carte: { id: string; titre: string };
  etat: {
    lire(cle?: string): unknown;
    ecrire(cle: string, valeur: unknown): Promise<unknown>;
    surChangement(f: (etat: Record<string, unknown>) => void): () => void;
  };
  /** Les paramètres de son modèle, ou l'un d'eux : la carte se recharge quand ils changent. */
  parametres: { lire(nom?: string): unknown };
  canevas: {
    lire(id: string): Promise<unknown>;
    modifier(id: string, champs: Record<string, unknown>): Promise<unknown>;
  };
  demander(question: string, agent?: string): Promise<unknown>;
  taille(largeur: number, hauteur: number): Promise<unknown>;
  /** Elle garde un travail pas encore enregistré, ou plus : Binome ne la
   * recharge pas et ne la quitte pas sans le dire. */
  travail(enCours: boolean): void;
  /** Ouvre les réglages de la carte : pour une carte qui attend un paramètre. */
  reglages(): Promise<unknown>;
  theme: Theme & {
    couleur(jeton: string): string;
    surChangement(f: (t: Theme) => void): () => void;
  };
  /** Publie sur le bus : rend l'événement publié. */
  emettre(sujet: string, donnees?: unknown, portee?: string): Promise<unknown>;
  /** S'abonne à un sujet : `f(donnees, evenement)`, d'abord avec la dernière
   * valeur s'il y en a une ; rend de quoi se désabonner. */
  ecouter(sujet: string, f: (donnees: unknown, evenement: Evenement) => void): Promise<() => void>;
  /** Lance un flux de `manifeste.flux` : rend son résultat, une fois fini
   * (docs/flux.md) ; l'échec du flux est une erreur. */
  flux: { lancer(nom: string, entree?: unknown): Promise<unknown> };
  /** Les fonctions de son module Rust (docs/rust.md). */
  rust(): Promise<ModuleRust>;
  /** Le plugin de la carte, `null` sans plugin (docs/plugins.md § 3). */
  plugin: {
    nom: string;
    /** L'adresse d'un fichier de `fichiers/`, pour `import()`, `fetch` ou `<img>`. */
    adresse(chemin: string): string;
  } | null;
  /** Garde une note dans la mémoire du projet (`manifeste.memoire`), ou corrige
   * celle de cet `id` ; rend `{ id }`. */
  memoire: { retenir(note: { titre: string; texte: string; id?: string }): Promise<unknown> };
  /** Les derniers événements d'un sujet écouté (100 par défaut), le plus ancien d'abord. */
  historique(sujet: string, nombre?: number): Promise<Evenement[]>;
  /** Une valeur partagée entre cartes, en temps réel (docs/echanges.md). */
  canal(sujet: string, portee?: string): Canal;
  /** Pose une question aux cartes qui répondent au sujet ; rend la première
   * réponse. `delai` en millisecondes (10 s par défaut). */
  appeler(sujet: string, donnees?: unknown, options?: { delai?: number; portee?: string }): Promise<unknown>;
  /** Son back-end (docs/back-end.md) : la réponse de la fonction `nom`. */
  backend: { appeler(nom: string, donnees?: unknown, options?: { delai?: number }): Promise<unknown> };
  /** Répond aux questions d'un sujet : ce que rend `f`, ou son erreur, part
   * vers la carte qui demande. Rend de quoi cesser de répondre. */
  repondre(sujet: string, f: Repondeur): Promise<() => void>;
  /** Un canal d'octets de `manifeste.tunnels` (docs/back-end.md § 4) : vers son
   * back-end, ou d'autres cartes pour `projet/…` et `canevas/…`. */
  tunnel(nom: string): Tunnel;
  /** Les fichiers du manifeste (docs/cartes.md § 14). */
  fichiers: {
    /** Un texte, ou un ArrayBuffer pour un binaire. */
    lire(chemin: string): Promise<string | ArrayBuffer>;
    /** L'adresse du fichier sur l'origine des cartes (`<img>`, une bibliothèque). */
    url(chemin: string): Promise<string>;
    lister(motif: string): Promise<{ chemin: string; taille: number }[]>;
    /** `f(changements)` quand des fichiers du motif changent sur le disque ;
     * rend de quoi se désabonner. */
    surChangement(motif: string, f: (changements: ChangementFichier[]) => void): Promise<() => void>;
    ecrire(chemin: string, contenu: string | ArrayBuffer | ArrayBufferView): Promise<unknown>;
  };
  /** Les gros contenus que les cartes se passent (docs/back-end.md § 5). */
  documents: {
    /** Dépose un contenu et rend sa référence ; `nom` et `type` d'un `File` par défaut. */
    deposer(
      contenu: string | Blob | ArrayBuffer | ArrayBufferView,
      options?: { nom?: string; type?: string },
    ): Promise<ReferenceDocument>;
    lire(reference: ReferenceDocument): Promise<ArrayBuffer>;
    /** Une adresse pour `<img>`, `<audio>` ou `<video>`. */
    url(reference: ReferenceDocument): Promise<string>;
  };
}

/** La fenêtre de la carte (avec sa console). */
export type Fenetre = Window & typeof globalThis;

export interface Environnement {
  fenetre: Fenetre;
  parent: { postMessage(message: unknown, cible: string, transfert?: Transferable[]): void };
  /** Charge une adresse (un gros fichier) ; le `fetch` de la fenêtre par défaut. */
  charger?: (url: string) => Promise<Reponse>;
}

/** Les propriétés de l'accent propre d'un projet (theme/accent.ts). */
export const PROPRIETES_ACCENT = ["--accent-surface", "--on-accent", "--accent-ink"];
const BATTEMENT_MS = 500;

/** Où se trouve une ligne de la page : dans le js, le html ou la tête de la
 * page, ou dans une bibliothèque. */
export function situer(
  ligne: number | undefined,
  lignes: Init["lignes"],
  fichier: string | undefined,
): Pick<ErreurCarte, "champ" | "ligne"> {
  if (fichier?.includes("/bibliotheques/")) return { champ: "bibliotheque", ligne };
  if (!ligne) return { champ: "page" };
  if (ligne > lignes.js) return { champ: "js", ligne: ligne - lignes.js };
  if (ligne > lignes.html) return { champ: "html", ligne: ligne - lignes.html };
  return { champ: "page", ligne };
}

/** Une valeur en texte lisible : message d'une erreur, JSON sinon. */
function enTexte(v: unknown): string {
  if (typeof v === "string") return v;
  if (v instanceof Error) return String(v);
  try {
    return JSON.stringify(v) ?? String(v);
  } catch {
    return String(v);
  }
}

const copie = <T>(v: T): T => (v === undefined ? v : (JSON.parse(JSON.stringify(v)) as T));

/** Des octets en base64, et l'inverse. */
function versBase64(octets: Uint8Array): string {
  let binaire = "";
  for (const o of octets) binaire += String.fromCharCode(o);
  return btoa(binaire);
}

function depuisBase64(texte: string): ArrayBuffer {
  return Uint8Array.from(atob(texte), (c) => c.charCodeAt(0)).buffer;
}

export function installerPont(init: Init, env: Environnement) {
  const { fenetre, parent } = env;
  const racine = fenetre.document.documentElement;
  let etat: Record<string, unknown> = copie(init.etat ?? {});
  let theme = init.theme;
  /** Celles d'origine, jusqu'à ce que l'interface dise les siennes. */
  let touches = { annuler: ["Ctrl+Z"], retablir: ["Ctrl+Maj+Z", "Ctrl+Y"] };
  let numero = 0;
  const attente = new Map<number, { ok: (v: unknown) => void; ko: (e: Error) => void }>();
  const abonnesEtat = new Set<(e: Record<string, unknown>) => void>();
  const abonnesTheme = new Set<(t: Theme) => void>();
  const abonnesBus = new Set<Abonne>();
  const repondeurs = new Map<string, Repondeur>();
  const abonnesFichiers = new Set<AbonneFichiers>();
  const charger = env.charger ?? ((url: string) => fenetre.fetch(url));
  const absolue = (url: string) => new URL(url, fenetre.location.href).href;

  const envoyer = (message: Record<string, unknown>, transfert?: Transferable[]) =>
    parent.postMessage({ binome: 1, ...message }, "*", transfert);
  const signaler = (erreur: ErreurCarte) => envoyer({ signal: "erreur", erreur });
  const siens = traducteur({ [langue()]: init.textes });
  const rendreTextes = init.textes ? traduirePage(fenetre, siens.texte) : () => {};
  const rendreIsolement = isoler(fenetre, (message) => signaler({ message, champ: "html" }));
  const appeler = (op: string, args: Record<string, unknown>) =>
    new Promise<unknown>((ok, ko) => {
      numero += 1;
      attente.set(numero, { ok, ko });
      envoyer({ n: numero, op, args });
    });
  /** Appelle chaque abonné ; une erreur de l'un est remontée sans arrêter les autres. */
  const prevenir = <T>(abonnes: Set<(v: T) => void>, valeur: () => T) => {
    for (const f of abonnes) {
      try {
        f(valeur());
      } catch (e) {
        signaler({ message: enTexte(e), champ: "js", pile: (e as Error).stack });
      }
    }
  };
  /** Donne un événement à un abonné, s'il est plus récent que ce qu'il a vu. */
  const remettre = (a: Abonne, e: Evenement) => {
    if (e.sujet !== a.sujet || !(e.horodatage > a.vu)) return;
    a.vu = e.horodatage;
    prevenir(new Set([(v: Evenement) => a.f(v.donnees, v)]), () => copie(e));
  };
  const sombre = () =>
    theme === "encre" || (theme === "systeme" && !!fenetre.matchMedia?.("(prefers-color-scheme: dark)").matches);
  const vueTheme = (): Theme => ({ nom: theme, sombre: sombre() });

  const appliquerTheme = (t: { nom?: unknown; accent?: unknown }) => {
    theme = typeof t.nom === "string" ? t.nom : theme;
    if (theme === "systeme") racine.removeAttribute("data-theme");
    else racine.setAttribute("data-theme", theme);
    const accent = (t.accent ?? {}) as Record<string, unknown>;
    for (const p of PROPRIETES_ACCENT) {
      const v = accent[p];
      if (typeof v === "string") racine.style.setProperty(p, v);
      else racine.style.removeProperty(p);
    }
    prevenir(abonnesTheme, vueTheme);
  };

  const recevoir = (ev: { data: unknown; source: unknown }) => {
    if (ev.source !== parent) return;
    const m = ev.data as Record<string, unknown> | null;
    if (m?.binome !== 1) return;
    if (typeof m.tunnel === "number") tunnels.recevoir(m);
    else if (typeof m.n === "number") {
      const a = attente.get(m.n);
      // Stryker disable next-line CallExpression: équivalent, une promesse tenue ignore une seconde réponse ; la suppression ne fait que libérer la mémoire.
      attente.delete(m.n);
      if (m.ok === true) a?.ok(m.valeur);
      else a?.ko(new Error(enTexte(m.erreur)));
    } else if (m.evenement === "etat") {
      etat = copie((m.etat ?? {}) as Record<string, unknown>);
      prevenir(abonnesEtat, () => copie(etat));
    } else if (m.evenement === "touches") {
      touches = m.touches as typeof touches;
    } else if (m.evenement === "theme") {
      appliquerTheme((m.theme ?? {}) as Record<string, unknown>);
    } else if (m.evenement === "bus") {
      const e = m.bus as Evenement | null;
      if (typeof e?.sujet !== "string") return;
      if (e.appel) void traiterQuestion(e);
      else for (const a of abonnesBus) remettre(a, e);
    } else if (m.evenement === "fichiers" && Array.isArray(m.chemins)) {
      const chemins = (m.chemins as ChangementFichier[]).filter((c) => typeof c?.chemin === "string");
      for (const a of abonnesFichiers) {
        const siens = chemins.filter((c) => a.re.test(c.chemin));
        if (siens.length > 0) prevenir(new Set([a.f]), () => copie(siens));
      }
    }
  };

  // Les erreurs de la page : window.onerror, promesses rejetées, console.error.
  const surErreur = (e: ErrorEvent) =>
    signaler({
      message: e.message,
      ...situer(e.lineno, init.lignes, e.filename),
      ...(e.colno ? { colonne: e.colno } : {}),
      ...(e.error instanceof Error && e.error.stack ? { pile: e.error.stack } : {}),
    });
  const surRejet = (e: Event) => {
    const raison = (e as PromiseRejectionEvent).reason;
    signaler({
      message: enTexte(raison),
      champ: "js",
      ...(raison instanceof Error && raison.stack ? { pile: raison.stack } : {}),
    });
  };
  const ecouteur = (e: MessageEvent) => recevoir(e);
  // Échap rend une carte agrandie à sa taille : le focus est souvent dans la
  // carte, dont les touches n'arrivent pas à l'interface.
  const surTouche = (e: KeyboardEvent) => {
    if (e.key === "Escape") envoyer({ signal: "echap" });
    // Ctrl+Z annule aussi ce qu'a fait la carte (son état est dans le projet),
    // sauf dans un champ, où il annule la saisie.
    if (e.defaultPrevented) return;
    if ((e.target as Element).matches?.("input, textarea, select, [contenteditable]")) return;
    const signal = (["annuler", "retablir"] as const).find((s) => pressee(e, touches[s]));
    if (!signal) return;
    e.preventDefault();
    envoyer({ signal });
  };
  // Le code de la carte reçoit `submit` ; le formulaire, lui, ne part jamais
  // (la CSP le refuse, mais le refus remplacerait la page de la carte).
  const surEnvoi = (e: Event) => e.preventDefault();
  // La molette et le touchpad au-dessus d'une carte n'arrivent pas au canevas :
  // ce qu'elle n'en fait pas (défiler, retenir l'événement) y remonte.
  let finGeste = -Infinity;
  let dedans: boolean;
  const relayer = (e: WheelEvent) => {
    if (e.defaultPrevented) return;
    const { deltaMode, deltaX, deltaY, ctrlKey, metaKey, clientX: x, clientY: y } = e;
    const { wheelDeltaY } = e as WheelEvent & { wheelDeltaY?: number };
    if (!ctrlKey && !metaKey) {
      const defile = peutDefiler(e.target as Element, null, deltaX, deltaY);
      const t = Date.now();
      if (t - finGeste >= SUITE_MS) dedans = defile;
      finGeste = t;
      if (dedans) {
        // Au bout, le reste du geste ne pousse pas la vue.
        if (!defile) e.preventDefault();
        return;
      }
    }
    e.preventDefault();
    envoyer({ signal: "molette", molette: { deltaMode, deltaX, deltaY, wheelDeltaY, ctrlKey, metaKey, x, y } });
  };
  // Posé à chaque fois pendant la descente : il passe après les écouteurs de la
  // carte, qui ont pu retenir l'événement.
  const surMolette = () => {
    fenetre.removeEventListener("wheel", relayer);
    fenetre.addEventListener("wheel", relayer, { passive: false });
  };
  // Stryker disable next-line BooleanLiteral: équivalent, cet écouteur ne retient jamais rien.
  fenetre.addEventListener("wheel", surMolette, { capture: true, passive: true });
  fenetre.addEventListener("submit", surEnvoi);
  fenetre.addEventListener("keydown", surTouche);
  fenetre.addEventListener("error", surErreur);
  fenetre.addEventListener("unhandledrejection", surRejet);
  fenetre.addEventListener("message", ecouteur);
  const console = fenetre.console;
  const consoleError = console.error;
  console.error = (...args: unknown[]) => {
    consoleError.apply(console, args);
    signaler({ message: args.map(enTexte).join(" "), champ: "js" });
  };
  const battement = setInterval(() => envoyer({ signal: "battement" }), BATTEMENT_MS);

  /** Un appel du bus : son refus est déjà rangé par le moteur (champ bus) ;
   * marqué comme suivi, il ne remonte pas une seconde fois. */
  const appelBus = (op: string, args: Record<string, unknown>) => {
    const p = appeler(op, args);
    p.catch(() => {});
    return p;
  };
  const traiterQuestion = async (e: Evenement) => {
    const f = repondeurs.get(e.sujet);
    if (!f) return;
    const appel = e.horodatage;
    try {
      const donnees = (await f(copie(e.donnees), copie(e))) ?? null;
      await appelBus("bus.repondre", { appel, donnees });
    } catch (x) {
      void appelBus("bus.repondre", { appel, erreur: x instanceof Error ? x.message : enTexte(x) });
    }
  };
  const emettre: Binome["emettre"] = (sujet, donnees, portee) =>
    appelBus("bus.emettre", { sujet, donnees: donnees ?? null, portee });
  const ecouter: Binome["ecouter"] = (sujet, f) => {
    const a: Abonne = { sujet, f, vu: 0 };
    abonnesBus.add(a);
    const fin = () => abonnesBus.delete(a);
    const p = appelBus("bus.ecouter", { sujet }).then(
      (derniere) => {
        if (derniere) remettre(a, derniere as Evenement);
        return () => void fin();
      },
      (e: unknown) => {
        fin();
        throw e;
      },
    );
    p.catch(() => {});
    return p;
  };
  const proteger = (f: () => void) => prevenir(new Set([f]), () => undefined);
  const tunnels = creerTunnelsCarte({
    dire: envoyer,
    proteger,
    signaler: (message) => signaler({ message, champ: "js" }),
  });
  const lien = {
    garder: (sujet: string, donnees: unknown, portee?: string) => envoyer({ signal: "garder", sujet, donnees, portee }),
    carte: init.carte,
    emettre,
    ecouter,
    proteger,
  };
  const urlDocument = async ({ document, nom, type }: ReferenceDocument) =>
    absolue(((await appeler("documents.url", { document, nom, type })) as { url: string }).url);

  /** Un chemin de `fichiers/` : jamais vide, absolu, ni qui remonte. */
  const adressePlugin = (base: string, chemin: string) => {
    const segments = String(chemin ?? "").split("/");
    if (segments.some((s) => ["", ".", ".."].includes(s)))
      throw new Error(texte("« {chemin} » n'est pas un chemin de « fichiers/ » du plugin : écris par exemple « app.js » ou « polices/a.woff2 ».", { chemin: chemin ?? "" }));
    return absolue(base + segments.map(encodeURIComponent).join("/"));
  };
  const binome: Binome = {
    langue: langue(),
    region: region(),
    ...siens,
    carte: { id: init.carte, titre: init.titre },
    etat: {
      lire: (cle) => copie(cle === undefined ? etat : etat[cle]),
      ecrire: (cle, valeur) => {
        const v = valeur ?? null;
        if (v === null) delete etat[cle];
        else etat[cle] = copie(v);
        return appeler("etat.ecrire", { cle, valeur: v });
      },
      surChangement: (f) => {
        abonnesEtat.add(f);
        return () => abonnesEtat.delete(f);
      },
    },
    parametres: {
      lire: (nom) => copie(nom === undefined ? (init.parametres ?? {}) : init.parametres?.[nom]),
    },
    canevas: {
      lire: (id) => appeler("canevas.lire", { id }),
      modifier: (id, champs) => appeler("canevas.modifier", { id, champs }),
    },
    demander: (question, agent) => appeler("demander", agent === undefined ? { question } : { question, agent }),
    taille: (largeur, hauteur) => appeler("taille", { largeur, hauteur }),
    travail: (enCours) => envoyer({ signal: "travail", enCours: !!enCours }),
    reglages: () => appeler("reglages", {}),
    theme: {
      get nom() {
        return theme;
      },
      get sombre() {
        return sombre();
      },
      couleur: (jeton) => {
        // La valeur calculée d'un jeton : une sonde le prend pour couleur.
        const sonde = fenetre.document.createElement("span");
        sonde.style.color = `var(--${jeton.replace(/^--/, "")})`;
        fenetre.document.body.append(sonde);
        const valeur = fenetre.getComputedStyle(sonde).color;
        sonde.remove();
        return valeur;
      },
      surChangement: (f) => {
        abonnesTheme.add(f);
        return () => abonnesTheme.delete(f);
      },
    },
    emettre,
    ecouter,
    historique: (sujet, nombre = 100) => appelBus("bus.historique", { sujet, nombre }) as Promise<Evenement[]>,
    canal: (sujet, portee) => creerCanal(lien, sujet, portee),
    // Sans réponse, la promesse est rejetée : non suivi, ce rejet se signale.
    appeler: (sujet, donnees, { delai, portee } = {}) =>
      appeler("bus.appeler", { sujet, donnees: donnees ?? null, delai, portee }),
    repondre: (sujet, f) => {
      repondeurs.set(sujet, f);
      const fin = () => {
        if (repondeurs.get(sujet) === f) repondeurs.delete(sujet);
      };
      // Le moteur vérifie que la carte écoute ce sujet.
      const p = appelBus("bus.ecouter", { sujet }).then(
        () => fin,
        (e: unknown) => {
          fin();
          throw e;
        },
      );
      p.catch(() => {});
      return p;
    },
    backend: {
      appeler: (nom, donnees, { delai } = {}) => appeler("backend.appeler", { nom, donnees: donnees ?? null, delai }),
    },
    tunnel: (nom) => tunnels.ouvrir(nom),
    rust: () => moduleRust(),
    plugin: init.plugin ? { nom: init.plugin.nom, adresse: (chemin) => adressePlugin(init.plugin!.base, chemin) } : null,
    memoire: { retenir: (note) => appeler("memoire.retenir", { ...note }) },
    flux: { lancer: (nom, entree) => appeler("flux.lancer", { nom, entree: entree ?? {} }) },
    fichiers: {
      lire: async (chemin) => {
        const v = (await appeler("fichiers.lire", { chemin })) as Record<string, unknown>;
        if (v.sorte === "texte") return v.texte as string;
        if (v.sorte === "binaire") return depuisBase64(v.base64 as string);
        // Un gros fichier : par son adresse, sans passer par postMessage.
        const r = await charger(absolue(v.url as string));
        if (!r.ok) throw new Error(texte("Lecture impossible : « {chemin} » ({statut}).", { chemin, statut: r.status }));
        return v.texte ? r.text() : r.arrayBuffer();
      },
      url: async (chemin) => absolue(((await appeler("fichiers.url", { chemin })) as { url: string }).url),
      lister: async (motif) =>
        ((await appeler("fichiers.lister", { motif })) as { fichiers: { chemin: string; taille: number }[] }).fichiers,
      surChangement: async (motif, f) => {
        const { expression } = (await appeler("fichiers.motif", { motif })) as { expression: string };
        const a: AbonneFichiers = { re: new RegExp(expression), f };
        abonnesFichiers.add(a);
        return () => void abonnesFichiers.delete(a);
      },
      ecrire: (chemin, contenu) => {
        if (typeof contenu === "string") return appeler("fichiers.ecrire", { chemin, texte: contenu });
        const octets =
          contenu instanceof ArrayBuffer
            ? new Uint8Array(contenu)
            : ArrayBuffer.isView(contenu)
              ? new Uint8Array(contenu.buffer, contenu.byteOffset, contenu.byteLength)
              : null;
        if (!octets)
          return Promise.reject(new Error(texte("Le contenu doit être un texte, un ArrayBuffer ou un tableau d'octets.")));
        return appeler("fichiers.ecrire", { chemin, base64: versBase64(octets) });
      },
    },
    documents: {
      deposer: async (contenu, { nom, type } = {}) => {
        const { name, type: sien } = (contenu instanceof Blob ? contenu : {}) as Partial<File>;
        const octets = contenu instanceof ArrayBuffer || ArrayBuffer.isView(contenu);
        if (typeof contenu !== "string" && sien === undefined && !octets)
          throw new Error(texte("Le contenu doit être un texte, un Blob, un ArrayBuffer ou un tableau d'octets."));
        return (await appeler("documents.deposer", {
          // Un Blob passe d'une page à l'autre sans que ses octets soient copiés.
          contenu: new Blob([contenu as BlobPart]),
          // pas-un-texte : un nom de fichier
          nom: nom ?? name ?? "document",
          type: type ?? sien ?? (octets ? "" : "text/plain"),
        })) as ReferenceDocument;
      },
      lire: async (reference) => {
        const r = await charger(await urlDocument(reference));
        if (!r.ok) throw new Error(texte("Lecture impossible : « {nom} » ({statut}).", { nom: reference.nom, statut: r.status }));
        return r.arrayBuffer();
      },
      url: urlDocument,
    },
  };

  const moduleRust = creerRust(init.rust, { ...binome, journal: (message) => console.log(message) });

  envoyer({ signal: "pret" });
  return {
    binome,
    recevoir,
    /** Retire les écouteurs (tests). */
    arreter: () => {
      clearInterval(battement);
      rendreIsolement();
      rendreTextes();
      fenetre.removeEventListener("error", surErreur);
      fenetre.removeEventListener("unhandledrejection", surRejet);
      fenetre.removeEventListener("message", ecouteur);
      fenetre.removeEventListener("keydown", surTouche);
      fenetre.removeEventListener("submit", surEnvoi);
      fenetre.removeEventListener("wheel", surMolette, { capture: true });
      fenetre.removeEventListener("wheel", relayer);
      console.error = consoleError;
    },
  };
}
