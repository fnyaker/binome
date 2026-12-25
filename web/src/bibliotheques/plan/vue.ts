// La vue d'un plan : où l'on est et à quel zoom, avec les gestes de la souris,
// du doigt et du clavier. Les cartes Diagramme, Vue 2D et Électronique s'en
// servent (docs/cartes.md § 3).

/** x0, y0, x1, y1. */
export type Boite = [number, number, number, number];
/** Un point du plan (px, py) s'affiche en (px · k + x, py · k + y). */
export interface Vue {
  k: number;
  x: number;
  y: number;
}

/** Le zoom va de la vue entière divisée par 8 à 2000 fois plus près. */
const MOINS = 8;
const PLUS = 2000;

/** La vue qui montre toute la boîte au milieu, avec une marge ; `kMax` évite
 * de grossir un tout petit dessin. */
export function cadrer([x0, y0, x1, y1]: Boite, largeur: number, hauteur: number, marge = 16, kMax = Number.POSITIVE_INFINITY): Vue {
  const place = (total: number) => Math.max(1, total - 2 * marge);
  const [l, h] = [x1 - x0, y1 - y0];
  // Une ligne n'a pas de hauteur : diviser par zéro laisse décider l'autre côté.
  const k = Math.min(place(largeur) / l, place(hauteur) / h, kMax);
  const kFini = Number.isFinite(k) ? k : 1;
  return { k: kFini, x: largeur / 2 - ((x0 + x1) / 2) * kFini, y: hauteur / 2 - ((y0 + y1) / 2) * kFini };
}

/** Zoome d'un facteur, le point de l'écran (px, py) restant sous le doigt. */
export function zoomer(v: Vue, facteur: number, px: number, py: number, reference: number): Vue {
  const k = Math.min(reference * PLUS, Math.max(reference / MOINS, v.k * facteur));
  return { k, x: px - ((px - v.x) * k) / v.k, y: py - ((py - v.y) * k) / v.k };
}

/** Le point du plan sous un point de l'écran. */
export const versPlan = (v: Vue, px: number, py: number): [number, number] => [(px - v.x) / v.k, (py - v.y) / v.k];

/** Amène une boîte à l'écran si elle n'y est pas ; rend la même vue sinon. */
export function montrer(v: Vue, [x0, y0, x1, y1]: Boite, largeur: number, hauteur: number): Vue {
  const [a, b] = [x0 * v.k + v.x, y0 * v.k + v.y];
  const [c, d] = [x1 * v.k + v.x, y1 * v.k + v.y];
  if (a >= 0 && b >= 0 && c <= largeur && d <= hauteur) return v;
  return { k: v.k, x: v.x + largeur / 2 - (a + c) / 2, y: v.y + hauteur / 2 - (b + d) / 2 };
}

export interface OptionsVue {
  /** La boîte du dessin, ou `null` sans dessin. */
  boite(): Boite | null;
  /** La vue a changé : à redessiner. */
  dessiner(v: Vue): void;
  /** Un clic sans glisser, au point (x, y) du plan. */
  cliquer?(x: number, y: number, e: PointerEvent): void;
  /** Le pointeur passe sur (x, y) ; `null` quand il sort. */
  survoler?(point: [number, number] | null): void;
  kMax?: number;
}

export interface Navigation {
  vue(): Vue;
  /** Montre tout le dessin. */
  cadrer(): void;
  zoomer(facteur: number): void;
  /** Amène une boîte à l'écran. */
  montrer(b: Boite): void;
}

/** Au-delà, un appui est un glisser et non un clic. */
const GLISSER = 4;
const PAS_CLAVIER = 60;

/** Rend `el` navigable : glisser, molette, pincer, clavier. La molette seule ne
 * zoome que si la carte a le clavier (un clic dedans) : sinon elle reste au
 * canevas. Avec Ctrl, ou un pincement du pavé tactile, elle zoome toujours. */
export function naviguer(el: HTMLElement, o: OptionsVue): Navigation {
  let v: Vue = { k: 1, x: 0, y: 0 };
  let reference = 1;
  /** Tant que personne n'a bougé la vue, elle suit la taille de la carte. */
  let auto = true;
  const doigts = new Map<number, { x: number; y: number }>();
  let depart: { x: number; y: number } | null = null;

  const poser = (n: Vue) => {
    v = n;
    o.dessiner(v);
  };
  const nav: Navigation = {
    vue: () => v,
    cadrer() {
      const b = o.boite();
      auto = true;
      if (!b) return;
      const n = cadrer(b, el.clientWidth, el.clientHeight, 16, o.kMax);
      reference = n.k;
      poser(n);
    },
    zoomer(facteur) {
      auto = false;
      poser(zoomer(v, facteur, el.clientWidth / 2, el.clientHeight / 2, reference));
    },
    montrer(b) {
      const n = montrer(v, b, el.clientWidth, el.clientHeight);
      if (n === v) return;
      auto = false;
      poser(n);
    },
  };
  const ici = (e: { clientX: number; clientY: number }) => {
    const b = el.getBoundingClientRect();
    return { x: e.clientX - b.left, y: e.clientY - b.top };
  };

  el.addEventListener(
    "wheel",
    (e) => {
      if (!e.ctrlKey && !el.ownerDocument.hasFocus()) return;
      e.preventDefault();
      auto = false;
      const p = ici(e);
      // Un cran de molette (100) ou un geste fin du pavé tactile (1 à 10).
      const delta = e.deltaMode === 1 ? e.deltaY * 20 : e.deltaY;
      poser(zoomer(v, Math.exp(-delta * (e.ctrlKey && Math.abs(delta) < 50 ? 0.01 : 0.002)), p.x, p.y, reference));
    },
    { passive: false },
  );
  el.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 && e.button !== 1) return;
    const p = ici(e);
    doigts.set(e.pointerId, p);
    depart = doigts.size === 1 ? p : null;
    el.setPointerCapture(e.pointerId);
  });
  el.addEventListener("pointermove", (e) => {
    const p = ici(e);
    o.survoler?.(versPlan(v, p.x, p.y));
    const avant = doigts.get(e.pointerId);
    if (!avant) return;
    if (depart && Math.hypot(p.x - depart.x, p.y - depart.y) <= GLISSER) return;
    // Le glisser part de l'appui, pas du seuil.
    const la = depart ?? avant;
    depart = null;
    auto = false;
    const autre = [...doigts].find(([id]) => id !== e.pointerId)?.[1];
    doigts.set(e.pointerId, p);
    if (!autre) return poser({ k: v.k, x: v.x + p.x - la.x, y: v.y + p.y - la.y });
    // Deux doigts : le milieu glisse, l'écart zoome.
    const ecart = (a: { x: number; y: number }) => Math.max(1, Math.hypot(a.x - autre.x, a.y - autre.y));
    const milieu = { x: (p.x + autre.x) / 2, y: (p.y + autre.y) / 2 };
    const glisse = { k: v.k, x: v.x + (p.x - la.x) / 2, y: v.y + (p.y - la.y) / 2 };
    poser(zoomer(glisse, ecart(p) / ecart(la), milieu.x, milieu.y, reference));
  });
  const lever = (e: PointerEvent) => {
    const p = depart;
    doigts.delete(e.pointerId);
    depart = null;
    if (p && e.type === "pointerup" && e.button === 0) o.cliquer?.(...versPlan(v, p.x, p.y), e);
  };
  el.addEventListener("pointerup", lever);
  el.addEventListener("pointercancel", lever);
  el.addEventListener("pointerleave", () => o.survoler?.(null));
  el.addEventListener("keydown", (e) => {
    if (e.target !== el || e.ctrlKey || e.metaKey || e.altKey) return;
    const deplacer = (x: number, y: number) => {
      auto = false;
      poser({ k: v.k, x: v.x + x, y: v.y + y });
    };
    const gestes: Record<string, () => void> = {
      "+": () => nav.zoomer(1.4),
      "=": () => nav.zoomer(1.4),
      "-": () => nav.zoomer(1 / 1.4),
      "0": nav.cadrer,
      ArrowLeft: () => deplacer(PAS_CLAVIER, 0),
      ArrowRight: () => deplacer(-PAS_CLAVIER, 0),
      ArrowUp: () => deplacer(0, PAS_CLAVIER),
      ArrowDown: () => deplacer(0, -PAS_CLAVIER),
    };
    const geste = gestes[e.key];
    if (!geste) return;
    e.preventDefault();
    geste();
  });
  new ResizeObserver(() => (auto ? nav.cadrer() : o.dessiner(v))).observe(el);
  return nav;
}
