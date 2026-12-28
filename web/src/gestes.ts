// Le canevas au doigt (docs/telephone.md) : un doigt déplace la vue, deux la
// zooment. Un élément ne bouge qu'après un appui long, ou si l'humain a choisi
// « Déplacer ». Tous les points sont en pixels, depuis le coin de la vue.

export interface Camera {
  x: number;
  y: number;
  z: number;
}
export interface Point {
  x: number;
  y: number;
}
export interface Boite extends Point {
  w: number;
  h: number;
}

export const CAMERA_DEPART: Camera = { x: 80, y: 80, z: 1 };
export const APPUI_LONG_MS = 450;
/** Un minuteur plus en retard que ça : la page était figée. */
const RETARD_MS = 100;
/** En deçà, un doigt tremble : ce n'est pas un geste. */
export const SEUIL_PX = 10;
const ZOOM_MAX = 3;
export const ZOOM_MIN = 0.2;
/** Un petit écran voit le canevas de plus loin. */
const ZOOM_MIN_DOIGT = 0.1;
const MARGE = 16;

/** Zoome à l'échelle `z` en gardant en place ce qui est sous (px, py). */
export function zoomer(c: Camera, px: number, py: number, z: number, min = ZOOM_MIN): Camera {
  const n = Math.min(ZOOM_MAX, Math.max(min, z));
  return { z: n, x: px - ((px - c.x) * n) / c.z, y: py - ((py - c.y) * n) / c.z };
}

const milieu = ([a, b]: [Point, Point]) => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
const ecart = ([a, b]: [Point, Point]) => Math.max(1, Math.hypot(a.x - b.x, a.y - b.y));

/** La caméra quand deux doigts passent de `avant` à `apres`. */
export function pincer(c: Camera, avant: [Point, Point], apres: [Point, Point]): Camera {
  const [m, n] = [milieu(avant), milieu(apres)];
  const d = zoomer(c, m.x, m.y, (c.z * ecart(apres)) / ecart(avant), ZOOM_MIN_DOIGT);
  return { z: d.z, x: d.x + n.x - m.x, y: d.y + n.y - m.y };
}

/** La caméra qui montre toutes les boîtes dans une vue de `largeur` par `hauteur`. */
export function toutVoir(boites: Boite[], largeur: number, hauteur: number): Camera {
  if (boites.length === 0 || largeur <= 0) return CAMERA_DEPART;
  const x = Math.min(...boites.map((b) => b.x));
  const y = Math.min(...boites.map((b) => b.y));
  const w = Math.max(...boites.map((b) => b.x + b.w)) - x;
  const h = Math.max(...boites.map((b) => b.y + b.h)) - y;
  const z = Math.max(ZOOM_MIN_DOIGT, Math.min(1, (largeur - 2 * MARGE) / w, (hauteur - 2 * MARGE) / h));
  return { z, x: (largeur - w * z) / 2 - x * z, y: (hauteur - h * z) / 2 - y * z };
}

/** Un élément tenu par un doigt ; (dx, dy) est compté depuis sa saisie. */
export interface Prise {
  bouger(dx: number, dy: number): void;
  finir(): void;
}
export interface HoteGestes {
  camera(): Camera;
  poserCamera(c: Camera): void;
  saisir(element: string): Prise;
}

export function creerGestes(hote: HoteGestes) {
  const doigts = new Map<number, Point>();
  /** Où le doigt seul a commencé, et la caméra d'alors. */
  let depart: { p: Point; cam: Camera };
  let pince: { deux: [Point, Point]; cam: Camera } | null = null;
  let prise: { doigt: number; p: Point; tenue: Prise } | null = null;
  let attente: ReturnType<typeof setTimeout> | undefined;
  let bouge = false;

  const saisir = (doigt: number, element: string) => {
    bouge = true;
    prise = { doigt, p: doigts.get(doigt)!, tenue: hote.saisir(element) };
  };
  /** Saisit après un appui long. La page figée entre-temps, le doigt a pu bouger
   * sans qu'elle le sache encore : on laisse arriver ses mouvements. */
  const appuyer = (doigt: number, element: string) => {
    const debut = Date.now();
    attente = setTimeout(() => {
      if (Date.now() - debut <= APPUI_LONG_MS + RETARD_MS) saisir(doigt, element);
      else attente = setTimeout(() => saisir(doigt, element), RETARD_MS);
    }, APPUI_LONG_MS);
  };
  /** Les deux premiers doigts posés. */
  const deux = () => [...doigts.values()].slice(0, 2) as [Point, Point];

  return {
    /** Le geste en cours, ou le dernier, a-t-il fait autre chose qu'appuyer ? */
    aBouge: () => bouge,
    /** Un doigt se pose, peut-être sur un élément ; `choisi` : « Déplacer » est allumé pour lui. */
    poser(doigt: number, p: Point, element: string | null, choisi: boolean) {
      doigts.set(doigt, p);
      clearTimeout(attente);
      if (doigts.size === 1) {
        bouge = false;
        depart = { p, cam: hote.camera() };
        if (element && choisi) saisir(doigt, element);
        else if (element) appuyer(doigt, element);
      } else {
        bouge = true;
        pince = { deux: deux(), cam: hote.camera() };
      }
    },
    bouger(doigt: number, p: Point) {
      if (!doigts.has(doigt)) return;
      doigts.set(doigt, p);
      if (prise) {
        if (prise.doigt === doigt) prise.tenue.bouger(p.x - prise.p.x, p.y - prise.p.y);
      } else if (pince) {
        hote.poserCamera(pincer(pince.cam, pince.deux, deux()));
      } else {
        const [dx, dy] = [p.x - depart.p.x, p.y - depart.p.y];
        if (!bouge && Math.hypot(dx, dy) <= SEUIL_PX) return;
        bouge = true;
        clearTimeout(attente);
        hote.poserCamera({ ...depart.cam, x: depart.cam.x + dx, y: depart.cam.y + dy });
      }
    },
    lever(doigt: number) {
      if (!doigts.delete(doigt)) return;
      clearTimeout(attente);
      if (prise?.doigt === doigt) {
        prise.tenue.finir();
        prise = null;
      }
      // Les doigts qui restent repartent d'ici, sans saut.
      const cam = hote.camera();
      pince = doigts.size >= 2 ? { deux: deux(), cam } : null;
      depart = { p: [...doigts.values()][0], cam };
    },
  };
}
