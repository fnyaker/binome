// Lire les messages à voix haute (docs/lecture.md) : ce qui se lit d'un
// message, phrase par phrase, et la file de lecture. Le son vient du moteur
// (`POST /api/voix/lire`), le haut-parleur est dans hautParleur.ts.

import { etapes, texteDe } from "./activite";
import type { Speech, VoiceName } from "./api";
import type { ChatMessage } from "./chat";
import { type Block, type Inline, parseMarkdown } from "./markdown";
import { tr } from "./langues/langue";

/** Au-delà, une phrase se coupe : le modèle lit mal les textes longs. */
export const PHRASE_MAX = 280;

/** Après elles, un point ne finit pas la phrase. */
const ABREVIATIONS = /(?:^|[\s(])(?:M|MM|Mme|Mmes|Mlle|Dr|Pr|St|Ste|cf|ex|p|art|fig|vol|env|vs|[A-Z])\.$/;

/** Une fin de phrase : sa ponctuation, ce qui se ferme avec elle, une espace,
 * et la suite (pas un guillemet fermant qui vient de s'écrire). Les espaces
 * sont déjà resserrées. */
const FIN = /[.!?…](?:["'”)]| ?»)* (?=([^»]))/gu;

/** Les phrases d'un paragraphe. */
export function decouper(paragraphe: string): string[] {
  const texte = paragraphe.replace(/\s+/g, " ").trim();
  const phrases: string[] = [];
  let debut = 0;
  for (const m of texte.matchAll(FIN)) {
    const fin = m.index + m[0].length;
    const dite = texte.slice(debut, fin).trim();
    // « p. ex. ceci » : une phrase ne commence pas par une minuscule.
    if (/\p{Ll}/u.test(m[1]) || ABREVIATIONS.test(dite)) continue;
    phrases.push(dite);
    debut = fin;
  }
  phrases.push(texte.slice(debut));
  return phrases.flatMap(raccourcir);
}

/** Coupe une phrase trop longue à une virgule, sinon entre deux mots. */
function raccourcir(phrase: string): string[] {
  const mots = phrase.split(" ");
  const morceaux: string[] = [];
  let ici = "";
  for (const mot of mots) {
    const suite = ici === "" ? mot : `${ici} ${mot}`;
    if (suite.length <= PHRASE_MAX) {
      ici = suite;
      continue;
    }
    const virgule = Math.max(ici.lastIndexOf(", "), ici.lastIndexOf("; "), ici.lastIndexOf(": "));
    const apres = `${ici.slice(virgule + 2)} ${mot}`;
    // Trop tôt, la virgule ferait un morceau de deux mots ; et ce qui la suit
    // doit tenir avec ce mot, sinon il se perdrait avec lui.
    const coupe = virgule > PHRASE_MAX / 3 && apres.length <= PHRASE_MAX;
    morceaux.push(coupe ? ici.slice(0, virgule + 1) : ici);
    ici = coupe ? apres : mot;
  }
  morceaux.push(ici);
  // Un mot seul peut dépasser (une clé, une adresse) : il ne se lit pas.
  return morceaux.filter((m) => m.length <= PHRASE_MAX);
}

function texteInline(noeuds: Inline[]): string {
  return noeuds
    .map((n): string => {
      switch (n.t) {
        case "text":
        case "code":
          return n.text;
        case "a": {
          const dit = texteInline(n.children);
          return /^https?:/.test(dit) ? tr("un lien") : dit;
        }
        default:
          // Stryker disable next-line ConditionalExpression,StringLiteral: une image ou un retour à la ligne ne vient que d'un document, jamais d'un message.
          return "children" in n ? texteInline(n.children) : "";
      }
    })
    .join("");
}

/** Les signes de mise en forme restés seuls (une réponse pas finie) et les
 * pictogrammes ne se lisent pas. */
const dicible = (texte: string) =>
  texte
    .replace(/[*`~#|[\]\\]/g, "")
    .replace(/[\p{Extended_Pictographic}\u{1f1e6}-\u{1f1ff}\ufe0f\u200d]/gu, " ")
    .replace(/\s+/g, " ")
    .trim();

const s = (n: number) => (n > 1 ? "s" : "");

function phrasesDe(bloc: Block): string[] {
  switch (bloc.t) {
    case "p":
    case "h":
      return decouper(texteInline(bloc.inline));
    case "quote":
      return bloc.blocs.flatMap(phrasesDe);
    case "ul":
    case "ol":
      return bloc.items.flatMap((i) => i.blocs.flatMap(phrasesDe));
    case "code":
      return [tr("Bloc de code.")];
    case "table":
      return [`Tableau de ${bloc.lignes.length} ligne${s(bloc.lignes.length)}.`];
    case "hr":
      return [];
  }
}

/** Ce qui se lit d'un message, phrase par phrase : ni la réflexion, ni les
 * outils, ni le code. Tant qu'il s'écrit (`fini` faux), la phrase en cours
 * attend sa suite : la liste ne fait que s'allonger. */
export function aLire(m: Pick<ChatMessage, "text" | "activities">, fini: boolean): string[] {
  const phrases = etapes(m).flatMap((e, i, toutes) => {
    const texte = texteDe(e);
    if (!texte) return [];
    const lues = parseMarkdown(texte).flatMap(phrasesDe);
    return fini || i < toutes.length - 1 ? lues : lues.slice(0, -1);
  });
  return phrases.map(dicible).filter((p) => /[\p{L}\p{N}]/u.test(p));
}

/** Un message de la file. */
export interface ALire {
  id: string;
  /** L'agent qui l'a écrit : sa voix, sa vitesse. */
  agent: string | null;
  auteur: string;
  phrases: string[];
  /** Plus rien ne s'y ajoutera. */
  fini: boolean;
}

/** Ce que l'interface montre de la lecture. */
export interface EnLecture {
  id: string;
  auteur: string;
  /** La phrase qui sonne ; `null` : le son se prépare, ou la suite s'écrit. */
  phrase: string | null;
}

export interface Sortie {
  /** Demande le son d'une phrase au moteur. */
  lire: (phrase: string, agent: string | null, signal: AbortSignal) => Promise<ArrayBuffer>;
  /** Joue un son jusqu'au bout, ou jusqu'à l'abandon. */
  jouer: (son: ArrayBuffer, signal: AbortSignal) => Promise<void>;
  change: (e: EnLecture | null) => void;
  echec: (e: unknown) => void;
}

/** Lit les messages l'un après l'autre. La phrase suivante se prépare pendant
 * que l'une sonne. */
export class Lecteur {
  private file: ALire[] = [];
  private stop: AbortController | null = null;
  /** Réveille la lecture qui attend la suite d'un message. */
  private suite: () => void = () => {};

  constructor(private sortie: Sortie) {}

  /** Lit ce message tout de suite, à la place du reste. */
  lire(m: ALire) {
    this.arreter();
    this.ajouter(m);
  }

  /** Met un message à la suite, ou apporte ce qui s'y est écrit depuis. */
  ajouter(m: ALire) {
    const i = this.file.findIndex((x) => x.id === m.id);
    if (i < 0) this.file.push(m);
    else this.file[i] = m;
    this.suite();
    if (!this.stop) void this.derouler();
  }

  a(id: string): boolean {
    return this.file.some((m) => m.id === id);
  }

  /** Se tait et oublie la file ; rend les messages qui y étaient. */
  arreter(): string[] {
    const ids = this.file.map((m) => m.id);
    this.file = [];
    const stop = this.stop;
    this.stop = null;
    stop?.abort();
    if (stop) this.sortie.change(null);
    return ids;
  }

  private async derouler() {
    const stop = new AbortController();
    this.stop = stop;
    const { signal } = stop;
    const prets = new Map<string, Promise<ArrayBuffer>>();
    const preparer = (m: ALire, n: number) => {
      const cle = `${m.id} ${n}`;
      let son = prets.get(cle);
      if (!son) {
        son = this.sortie.lire(m.phrases[n], m.agent, signal);
        // L'erreur se dit quand vient le tour de cette phrase.
        son.catch(() => {});
        prets.set(cle, son);
      }
      return son;
    };
    try {
      let n = 0;
      while (!signal.aborted && this.file.length > 0) {
        const m = this.file[0];
        if (n < m.phrases.length) {
          const phrase = m.phrases[n];
          this.sortie.change({ id: m.id, auteur: m.auteur, phrase: null });
          const son = await preparer(m, n);
          if (signal.aborted) return;
          prets.delete(`${m.id} ${n}`);
          n++;
          if (n < this.file[0].phrases.length) void preparer(this.file[0], n);
          else if (this.file[1]?.phrases.length) void preparer(this.file[1], 0);
          this.sortie.change({ id: m.id, auteur: m.auteur, phrase });
          await this.sortie.jouer(son, signal);
        } else if (m.fini) {
          this.file.shift();
          n = 0;
        } else {
          this.sortie.change({ id: m.id, auteur: m.auteur, phrase: null });
          await new Promise<void>((r) => (this.suite = r));
        }
      }
    } catch (e) {
      if (signal.aborted) return;
      this.file = [];
      stop.abort();
      this.sortie.echec(e);
    } finally {
      if (this.stop === stop) {
        this.stop = null;
        this.sortie.change(null);
      }
    }
  }
}

/** Les messages d'agents à lire sans qu'on le demande : ceux d'un agent dont
 * c'est le réglage (`lisible`), écrits après un message de cette page. Deux
 * écrans ouverts ne lisent donc pas ensemble. */
export function aSuivre(messages: ChatMessage[], moi: string, lisible: (agent: string) => boolean): ChatMessage[] {
  const miens = new Map<string, boolean>();
  return messages.filter((m) => {
    if (m.authorKind === "human") miens.set(m.channel, m.authorId === moi);
    return m.authorKind === "agent" && miens.get(m.channel) === true && lisible(m.authorId);
  });
}

/** Le mode d'un agent : le sien, sinon celui du projet. */
export const modeDe = (projet: Speech, agent: { speech?: Speech | null } | undefined): Speech => agent?.speech ?? projet;

/** Les voix au choix dans les réglages : automatique, celles de ce PC, et la
 * choisie si elle a disparu. */
export function choixDeVoix(voix: VoiceName[], choisie: string): { valeur: string; libelle: string }[] {
  const trouvees = voix.map((v) => ({ valeur: v.id, libelle: `${v.name}, ${v.source}` }));
  const auto = { valeur: "auto", libelle: tr("automatique (la première en français)") };
  if (choisie === "auto" || voix.some((v) => v.id === choisie)) return [auto, ...trouvees];
  return [auto, ...trouvees, { valeur: choisie, libelle: tr("{choisie} (introuvable)", { choisie }) }];
}

const CHAMPS = 'textarea, [contenteditable]:not([contenteditable="false"]), input:not([type]), input[type="text"], input[type="search"]';

/** L'humain écrit : pas s'il coche une case ou déplace un curseur. */
export const ecrit = (cible: EventTarget | null): boolean => cible instanceof Element && cible.closest(CHAMPS) !== null;
