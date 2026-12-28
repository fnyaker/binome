// La main sur le bureau de Hublot : souris, molette, clavier et doigts, traduits
// en demandes (docs/hublot.md, § 2). Rien n'est pris avant `attacher()` : la
// main se demande. Ce qui est tenu est relâché dès qu'on la rend.

import { APPUI_LONG_MS, type Point, SEUIL_PX } from "../gestes";
import type { Bouton, Demande } from "./messages";

export interface OptionsMain {
  /** Sa taille (`width`, `height`) est celle du bureau ; l'image y est entière
   * et centrée (`object-fit: contain`), quel que soit le zoom de la page. */
  toile: HTMLCanvasElement;
  /** Ce qui tient le focus : un champ de texte, pour composer les accents et
   * ouvrir le clavier d'un téléphone ; à défaut, la toile. */
  clavier: HTMLElement;
  envoyer(d: Demande): void;
  /** Vrai : la touche rend la main. Elle ne part pas, tout est relâché, et le
   * reste (détacher, déplacer le focus) est à l'appelant. */
  sortie?(e: KeyboardEvent): boolean;
}

// ---- Les points -------------------------------------------------------------

interface Boite {
  left: number;
  top: number;
  width: number;
  height: number;
}
interface Taille {
  largeur: number;
  hauteur: number;
}

/** Les pixels de la page par point du bureau. */
const echelle = (b: Boite, t: Taille) => Math.min(b.width / t.largeur, b.height / t.hauteur);

/** Le point du bureau sous un point de la page, ramené au bord s'il est dans une
 * bande noire ; `null` si la toile n'a pas de surface. */
export function versBureau(p: Point, b: Boite, t: Taille): (Point & { dedans: boolean }) | null {
  const e = echelle(b, t);
  if (!(e > 0 && e < Infinity)) return null;
  const x = Math.floor((p.x - b.left - (b.width - t.largeur * e) / 2) / e);
  const y = Math.floor((p.y - b.top - (b.height - t.hauteur * e) / 2) / e);
  const dans = { x: Math.min(t.largeur - 1, Math.max(0, x)), y: Math.min(t.hauteur - 1, Math.max(0, y)) };
  return { ...dans, dedans: dans.x === x && dans.y === y };
}

/** Ce qui fait un cran, en pixels, en lignes et en pages. */
const PAR_CRAN = [100, 3, 0.1];
/** Les points du bureau que deux doigts parcourent pour un cran. */
const DOIGTS_PAR_CRAN = 50;

export function crans(e: { deltaMode: number; deltaX: number; deltaY: number }): { dx: number; dy: number } {
  const n = PAR_CRAN[e.deltaMode];
  return { dx: e.deltaX / n, dy: e.deltaY / n };
}

// ---- Les touches ------------------------------------------------------------

/** Les signes d'un clavier américain, celui du bureau : sans Maj, avec Maj. */
const SIGNES: Record<string, string> = {
  Backquote: "`~", Digit1: "1!", Digit2: "2@", Digit3: "3#", Digit4: "4$", Digit5: "5%", Digit6: "6^", Digit7: "7&",
  Digit8: "8*", Digit9: "9(", Digit0: "0)", Minus: "-_", Equal: "=+", BracketLeft: "[{", BracketRight: "]}",
  Backslash: "\\|", Semicolon: ";:", Quote: "'\"", Comma: ",<", Period: ".>", Slash: "/?",
};
for (const l of "abcdefghijklmnopqrstuvwxyz") SIGNES[`Key${l.toUpperCase()}`] = l + l.toUpperCase();

/** La touche qui donne un signe, et s'il lui faut Maj. */
const TOUCHE_DE = new Map(
  Object.entries(SIGNES).flatMap(([code, signes]) => [...signes].map((s, i) => [s, { code, maj: i === 1 }] as const)),
);

/** Le navigateur dira le texte plus tard : il compose, ou une méthode de saisie
 * (229) ou le clavier d'un téléphone écrit dans le champ. */
const compose = (e: KeyboardEvent) => e.isComposing || e.keyCode === 229 || ["Dead", "Process", "Unidentified"].includes(e.key);
/** Ce qui est tapé tient déjà compte de ces touches. */
const TUES = ["CapsLock", "NumLock", "AltGraph"];
/** Un texte ne se tape pas avec elles. */
const MODIFICATEUR = /^(Control|Alt|Meta)/;

/** Ce qu'il faut envoyer pour une touche appuyée. */
function traduire(e: KeyboardEvent, majTenue: boolean): { code: string } | { texte: string } {
  if ([...e.key].length !== 1) {
    // Verr. Num éteint, le pavé numérique déplace le curseur.
    const pave = e.code.startsWith("Numpad") && e.key !== "Enter";
    return { code: pave || !e.code ? e.key : e.code };
  }
  if (e.key === " ") return { code: "Space" };
  const altGr = e.getModifierState("AltGraph");
  const touche = TOUCHE_DE.get(e.key);
  if (!altGr && touche && (e.ctrlKey || e.altKey || e.metaKey || touche.maj === majTenue)) return { code: touche.code };
  if (!altGr && !touche && (e.ctrlKey || e.metaKey)) return { code: e.code };
  return { texte: e.key };
}

// ---- La main ----------------------------------------------------------------

const BOUTONS: [masque: number, bouton: Bouton][] = [
  [1, "gauche"],
  [2, "droit"],
  [4, "milieu"],
];

export function creerMain({ toile, clavier, envoyer, sortie }: OptionsMain) {
  let ecoute: AbortController | null = null;
  let actionTactile = "";

  // Un déplacement et un défilement au plus par image affichée.
  let image: number | undefined;
  let place: Point | null = null;
  let roue = { dx: 0, dy: 0 };
  const pousser = () => {
    if (image !== undefined) cancelAnimationFrame(image);
    image = undefined;
    if (place) envoyer({ t: "souris", x: place.x, y: place.y });
    if (roue.dx !== 0 || roue.dy !== 0) envoyer({ t: "molette", ...roue });
    place = null;
    roue = { dx: 0, dy: 0 };
  };
  const bientot = () => {
    image ??= requestAnimationFrame(pousser);
  };
  const deplacer = (p: Point) => {
    place = p;
    bientot();
  };
  const defiler = (dx: number, dy: number) => {
    roue = { dx: roue.dx + dx, dy: roue.dy + dy };
    bientot();
  };

  const taille = (): Taille => ({ largeur: toile.width, hauteur: toile.height });
  const viser = (p: Point) => versBureau(p, toile.getBoundingClientRect(), taille());

  // ---- Souris et stylet

  const appuyes = new Set<Bouton>();
  const accorderBoutons = (masque: number) => {
    for (const [m, bouton] of BOUTONS) {
      const bas = (masque & m) !== 0;
      if (bas === appuyes.has(bouton)) continue;
      pousser();
      envoyer({ t: "bouton", bouton, bas });
      if (bas) appuyes.add(bouton);
      else appuyes.delete(bouton);
    }
  };
  const souris = (e: PointerEvent) => {
    const p = viser({ x: e.clientX, y: e.clientY });
    if (e.type === "pointerdown") {
      if (!p?.dedans) return;
      toile.setPointerCapture(e.pointerId);
      clavier.focus({ preventScroll: true });
    }
    if (p && e.type !== "pointercancel") deplacer(p);
    // Un bouton appuyé ailleurs n'entre pas avec le pointeur.
    if (e.type === "pointerdown" || appuyes.size > 0) accorderBoutons(e.buttons);
  };

  // ---- Doigts

  const doigts = new Map<number, Point>();
  let depart: Point;
  /** `toucher` peut encore devenir un clic ; `fini` attend que tout se lève. */
  let geste: "toucher" | "glisser" | "defiler" | "fini" = "fini";
  let milieu: Point;
  let attente: ReturnType<typeof setTimeout> | undefined;

  const cliquer = (p: Point, bouton: Bouton) => {
    const la = viser(p);
    if (!la?.dedans) return;
    place = la;
    pousser();
    envoyer({ t: "bouton", bouton, bas: true });
    envoyer({ t: "bouton", bouton, bas: false });
  };
  const centre = () => {
    const [a, b] = [...doigts.values()];
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  };
  const poser = (id: number, p: Point) => {
    doigts.set(id, p);
    clearTimeout(attente);
    if (doigts.size === 1) {
      depart = p;
      geste = "toucher";
      attente = setTimeout(() => {
        geste = "fini";
        cliquer(p, "droit");
      }, APPUI_LONG_MS);
    } else if (doigts.size === 2) {
      geste = "defiler";
      milieu = centre();
      const la = viser(milieu);
      if (la) deplacer(la);
    } else geste = "fini";
  };
  const glisser = (id: number, p: Point) => {
    doigts.set(id, p);
    if (geste === "toucher" && Math.hypot(p.x - depart.x, p.y - depart.y) > SEUIL_PX) {
      clearTimeout(attente);
      geste = "glisser";
    }
    if (geste === "glisser") {
      const la = viser(p);
      if (la) deplacer(la);
    } else if (geste === "defiler") {
      const m = centre();
      // La page suit les doigts : ils montent, elle descend.
      const n = echelle(toile.getBoundingClientRect(), taille()) * DOIGTS_PAR_CRAN;
      defiler((milieu.x - m.x) / n, (milieu.y - m.y) / n);
      milieu = m;
    }
  };
  const lever = (id: number, annule: boolean) => {
    doigts.delete(id);
    clearTimeout(attente);
    if (geste === "toucher" && !annule) cliquer(depart, "gauche");
    geste = "fini";
  };
  const doigt = (e: PointerEvent) => {
    const p = { x: e.clientX, y: e.clientY };
    if (e.type === "pointerdown") poser(e.pointerId, p);
    else if (!doigts.has(e.pointerId)) return;
    else if (e.type === "pointermove") glisser(e.pointerId, p);
    else lever(e.pointerId, e.type === "pointercancel");
  };

  // ---- Clavier

  /** Les touches tenues : celle du clavier, et celle envoyée. */
  const tenues = new Map<string, string>();
  const relacher = (choix: (code: string) => boolean) => {
    for (const [touche, code] of tenues) {
      if (!choix(code)) continue;
      tenues.delete(touche);
      envoyer({ t: "touche", code, bas: false });
    }
  };
  const relacherTouches = () => relacher(() => true);
  const taper = (texte: string) => {
    relacher((code) => MODIFICATEUR.test(code));
    envoyer({ t: "texte", texte });
  };
  const frapper = (code: string) => {
    envoyer({ t: "touche", code, bas: true });
    envoyer({ t: "touche", code, bas: false });
  };
  const garder = (e: Event) => {
    e.preventDefault();
    e.stopPropagation();
  };

  const appuyer = (e: KeyboardEvent) => {
    if (sortie?.(e)) return relacherTouches();
    if (compose(e)) return;
    garder(e);
    const touche = e.code || e.key;
    if (TUES.includes(e.key) || tenues.has(touche)) return;
    const quoi = traduire(e, [...tenues.values()].some((c) => c.startsWith("Shift")));
    if ("texte" in quoi) return taper(quoi.texte);
    tenues.set(touche, quoi.code);
    envoyer({ t: "touche", code: quoi.code, bas: true });
  };
  const lacher = (e: KeyboardEvent) => {
    const touche = e.code || e.key;
    const code = tenues.get(touche);
    if (code === undefined) return;
    garder(e);
    // macOS ne dit pas la fin des touches appuyées avec Cmd.
    if (e.key === "Meta") return relacherTouches();
    tenues.delete(touche);
    envoyer({ t: "touche", code, bas: false });
  };

  const viderChamp = () => {
    if ("value" in clavier) clavier.value = "";
  };
  const saisir = (e: InputEvent) => {
    if (e.isComposing) return;
    viderChamp();
    if (e.inputType === "insertLineBreak") frapper("Enter");
    else if (e.inputType === "deleteContentBackward") frapper("Backspace");
    else if (e.data && (e.inputType === "insertText" || e.inputType === "insertReplacementText")) taper(e.data);
  };
  const composer = (e: CompositionEvent) => {
    viderChamp();
    if (e.data) taper(e.data);
  };

  const molette = (e: WheelEvent) => {
    // Pincer un pavé tactile se lit comme Ctrl et la molette, sans la touche.
    if (e.ctrlKey && ![...tenues.values()].some((c) => c.startsWith("Control"))) return;
    e.preventDefault();
    const { dx, dy } = crans(e);
    defiler(dx, dy);
  };

  return {
    attachee: () => ecoute !== null,
    attacher() {
      if (ecoute) return;
      ecoute = new AbortController();
      const { signal } = ecoute;
      const pointeur = (e: PointerEvent) => (e.pointerType === "touch" ? doigt(e) : souris(e));
      for (const type of ["pointerdown", "pointermove", "pointerup", "pointercancel"] as const)
        toile.addEventListener(type, pointeur, { signal });
      // `mousedown` déplacerait le focus.
      for (const type of ["mousedown", "contextmenu"] as const)
        toile.addEventListener(type, (e) => e.preventDefault(), { signal });
      toile.addEventListener("wheel", molette, { signal, passive: false });
      clavier.addEventListener("keydown", appuyer, { signal });
      clavier.addEventListener("keyup", lacher, { signal });
      clavier.addEventListener("blur", relacherTouches, { signal });
      clavier.addEventListener("input", (e) => saisir(e as InputEvent), { signal });
      clavier.addEventListener("compositionend", composer, { signal });
      // Sans quoi le navigateur défile et prend le geste.
      actionTactile = toile.style.touchAction;
      toile.style.touchAction = "none";
    },
    /** Rend la main : boutons et touches tenus sont relâchés. */
    detacher() {
      if (!ecoute) return;
      ecoute.abort();
      ecoute = null;
      toile.style.touchAction = actionTactile;
      clearTimeout(attente);
      doigts.clear();
      place = null;
      roue = { dx: 0, dy: 0 };
      pousser();
      accorderBoutons(0);
      relacherTouches();
    },
  };
}
