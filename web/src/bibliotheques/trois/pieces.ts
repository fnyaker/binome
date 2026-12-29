// Ce qu'on fait d'une pièce en 3D sans la dessiner : son arbre, les vues
// toutes faites, la coupe et les points où une mesure s'accroche.

import { Box3, type Camera, type Intersection, Mesh, type Object3D, Plane, Vector3 } from "three";

import { traducteur } from "../../langues/petit";
import en from "./trois.en.json";

const { texte } = traducteur({ en });

/** Une ligne de l'arbre des pièces. */
export interface Noeud {
  nom: string;
  niveau: number;
  objet: Object3D;
}

/** L'arbre des pièces, à plat : un groupe sans nom ou au nom de son seul
 * enfant ne fait pas de ligne. */
export function arbre(racine: Object3D): Noeud[] {
  const out: Noeud[] = [];
  const suivre = (o: Object3D, niveau: number) => {
    const seul = o.children.length === 1 ? o.children[0] : null;
    const muet = !(o instanceof Mesh) && (o.name === "" || o.name === seul?.name);
    if (!muet) out.push({ nom: o.name || texte("Pièce {n}", { n: out.length + 1 }), niveau, objet: o });
    for (const e of o.children) suivre(e, muet ? niveau : niveau + 1);
  };
  suivre(racine, 0);
  return out;
}

/** La boîte de ce qui est visible ; `null` : rien. */
export function boite(racine: Object3D): Box3 | null {
  const b = new Box3();
  racine.traverseVisible((o) => {
    if (o instanceof Mesh) b.expandByObject(o);
  });
  return b.isEmpty() ? null : b;
}

/** D'où l'on regarde, l'axe z vers le haut. */
export const VUES: Record<string, [number, number, number]> = {
  iso: [1, -1.2, 0.9],
  face: [0, -1, 0],
  arriere: [0, 1, 0],
  gauche: [-1, 0, 0],
  droite: [1, 0, 0],
  // Un rien de travers : à la verticale, « le haut » de l'écran n'existe pas.
  dessus: [0, -1e-4, 1],
  dessous: [0, -1e-4, -1],
};

/** La place de la caméra pour voir toute la boîte depuis `direction`. */
export function placer(b: Box3, direction: Vector3, champ: number, rapport: number): { position: Vector3; cible: Vector3; rayon: number } {
  const cible = b.getCenter(new Vector3());
  const rayon = b.getSize(new Vector3()).length() / 2 || 1;
  // Le plus serré des deux angles, en hauteur ou en largeur.
  const vertical = (champ * Math.PI) / 360;
  const angle = Math.min(vertical, Math.atan(Math.tan(vertical) * rapport));
  const distance = rayon / Math.sin(angle);
  return { position: direction.clone().normalize().multiplyScalar(distance).add(cible), cible, rayon };
}

export type Axe = "x" | "y" | "z";

/** Le plan qui ne laisse voir que la part de la boîte avant `part` (0 à 1) de l'axe. */
export function coupe(b: Box3, axe: Axe, part: number): Plane {
  const normale = new Vector3();
  normale[axe] = -1;
  return new Plane(normale, b.min[axe] + (b.max[axe] - b.min[axe]) * part);
}

/** Le sommet du triangle touché s'il est à `rayon` pixels du point, sinon le point. */
export function accrocher(touche: Intersection, camera: Camera, largeur: number, hauteur: number, rayon: number): Vector3 {
  const ecran = (p: Vector3) => {
    const q = p.clone().project(camera);
    return [(q.x * largeur) / 2, (q.y * hauteur) / 2];
  };
  const [x, y] = ecran(touche.point);
  let mieux = touche.point;
  let d = rayon;
  if (touche.face && touche.object instanceof Mesh) {
    for (const i of [touche.face.a, touche.face.b, touche.face.c]) {
      const s = touche.object.getVertexPosition(i, new Vector3()).applyMatrix4(touche.object.matrixWorld);
      const [sx, sy] = ecran(s);
      const e = Math.hypot(sx - x, sy - y);
      if (e <= d) [mieux, d] = [s, e];
    }
  }
  return mieux.clone();
}
