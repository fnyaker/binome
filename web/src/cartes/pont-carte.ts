// Le pont côté carte (docs/cartes.md § 4) : définit `window.binome` dans la
// page d'une carte et parle à l'interface par `postMessage`. Construit seul
// dans `web/dist/pont.js` (entrée `pont-entree.ts`) : aucune dépendance.

/** L'objet que le moteur écrit dans la page (`window.__binome`). */
export interface Init {
  carte: string;
  titre: string;
  etat: Record<string, unknown>;
  /** `encre`, `papier` ou `systeme`. */
  theme: string;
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
}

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

export interface Binome {
  carte: { id: string; titre: string };
  etat: {
    lire(cle?: string): unknown;
    ecrire(cle: string, valeur: unknown): Promise<unknown>;
    surChangement(f: (etat: Record<string, unknown>) => void): () => void;
  };
  canevas: {
    lire(id: string): Promise<unknown>;
    modifier(id: string, champs: Record<string, unknown>): Promise<unknown>;
  };
  demander(question: string, agent?: string): Promise<unknown>;
  taille(largeur: number, hauteur: number): Promise<unknown>;
  theme: Theme & {
    couleur(jeton: string): string;
    surChangement(f: (t: Theme) => void): () => void;
  };
  /** Publie sur le bus : rend l'événement publié. */
  emettre(sujet: string, donnees?: unknown, portee?: string): Promise<unknown>;
  /** S'abonne à un sujet : `f(donnees, evenement)`, d'abord avec la dernière
   * valeur s'il y en a une ; rend de quoi se désabonner. */
  ecouter(sujet: string, f: (donnees: unknown, evenement: Evenement) => void): Promise<() => void>;
  flux: { lancer(nom: string, entree?: unknown): Promise<never> };
}

/** La fenêtre de la carte (avec sa console). */
export type Fenetre = Window & { console: Console };

export interface Environnement {
  fenetre: Fenetre;
  parent: { postMessage(message: unknown, cible: string): void };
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

export function installerPont(init: Init, env: Environnement) {
  const { fenetre, parent } = env;
  const racine = fenetre.document.documentElement;
  let etat: Record<string, unknown> = copie(init.etat ?? {});
  let theme = init.theme;
  let numero = 0;
  const attente = new Map<number, { ok: (v: unknown) => void; ko: (e: Error) => void }>();
  const abonnesEtat = new Set<(e: Record<string, unknown>) => void>();
  const abonnesTheme = new Set<(t: Theme) => void>();
  const abonnesBus = new Set<Abonne>();

  const envoyer = (message: Record<string, unknown>) => parent.postMessage({ binome: 1, ...message }, "*");
  const signaler = (erreur: ErreurCarte) => envoyer({ signal: "erreur", erreur });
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
    if (typeof m.n === "number") {
      const a = attente.get(m.n);
      // Stryker disable next-line CallExpression: équivalent, une promesse tenue ignore une seconde réponse ; la suppression ne fait que libérer la mémoire.
      attente.delete(m.n);
      if (m.ok === true) a?.ok(m.valeur);
      else a?.ko(new Error(enTexte(m.erreur)));
    } else if (m.evenement === "etat") {
      etat = copie((m.etat ?? {}) as Record<string, unknown>);
      prevenir(abonnesEtat, () => copie(etat));
    } else if (m.evenement === "theme") {
      appliquerTheme((m.theme ?? {}) as Record<string, unknown>);
    } else if (m.evenement === "bus") {
      const e = m.bus as Evenement | null;
      if (typeof e?.sujet === "string") for (const a of abonnesBus) remettre(a, e);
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

  const pasEncore = (texte: string) => () => Promise.reject(new Error(texte));
  /** Un appel du bus : son refus est déjà rangé par le moteur (champ bus) ;
   * marqué comme suivi, il ne remonte pas une seconde fois. */
  const appelBus = (op: string, args: Record<string, unknown>) => {
    const p = appeler(op, args);
    p.catch(() => {});
    return p;
  };
  const binome: Binome = {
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
    canevas: {
      lire: (id) => appeler("canevas.lire", { id }),
      modifier: (id, champs) => appeler("canevas.modifier", { id, champs }),
    },
    demander: (question, agent) => appeler("demander", agent === undefined ? { question } : { question, agent }),
    taille: (largeur, hauteur) => appeler("taille", { largeur, hauteur }),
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
    emettre: (sujet, donnees, portee) =>
      appelBus("bus.emettre", { sujet, donnees: donnees ?? null, ...(portee === undefined ? {} : { portee }) }),
    ecouter: (sujet, f) => {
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
    },
    flux: { lancer: pasEncore("Les flux arrivent avec le chantier 11.") },
  };

  envoyer({ signal: "pret" });
  return {
    binome,
    recevoir,
    /** Retire les écouteurs (tests). */
    arreter: () => {
      clearInterval(battement);
      fenetre.removeEventListener("error", surErreur);
      fenetre.removeEventListener("unhandledrejection", surRejet);
      fenetre.removeEventListener("message", ecouteur);
      console.error = consoleError;
    },
  };
}
