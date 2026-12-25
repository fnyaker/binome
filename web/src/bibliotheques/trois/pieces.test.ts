import { Box3, BoxGeometry, BufferGeometry, Group, type Intersection, Mesh, OrthographicCamera, PerspectiveCamera, Vector3 } from "three";
import { describe, expect, it } from "vitest";

import { VUES, accrocher, arbre, boite, coupe, placer } from "./pieces";

const cube = (nom = "", x = 0) => {
  const m = new Mesh(new BoxGeometry(2, 2, 2));
  m.name = nom;
  m.position.x = x;
  return m;
};
const groupe = (nom: string, ...enfants: (Group | Mesh)[]) => {
  const g = new Group();
  g.name = nom;
  if (enfants.length) g.add(...enfants);
  return g;
};

describe("l'arbre des pièces", () => {
  it("garde les assemblages et passe les groupes qui ne disent rien", () => {
    const vis = cube("Vis");
    const a = arbre(groupe("", groupe("Boîtier", groupe("Vis", vis), cube("Couvercle"), groupe("Lot", cube())), cube()));
    expect(a.map((n) => [n.niveau, n.nom])).toEqual([
      [0, "Boîtier"],
      [1, "Vis"],
      [1, "Couvercle"],
      [1, "Lot"],
      [2, "Pièce 5"],
      [0, "Pièce 6"],
    ]);
    expect(a[1].objet).toBe(vis);
  });

  it("garde une pièce qui porte le nom de la sienne", () => {
    const dehors = cube("A");
    dehors.add(cube("A"));
    expect(arbre(dehors)).toHaveLength(2);
    expect(arbre(groupe("A", cube("A"), cube("A")))).toHaveLength(3);
    expect(arbre(groupe("Vide"))).toHaveLength(1);
  });
});

describe("ce qu'on voit", () => {
  it("la boîte suit ce qui est montré", () => {
    const [a, b] = [cube("a"), cube("b", 10)];
    const g = groupe("", a, b);
    expect(boite(g)).toEqual(new Box3(new Vector3(-1, -1, -1), new Vector3(11, 1, 1)));
    b.visible = false;
    expect(boite(g)?.max.x).toBe(1);
    a.visible = false;
    expect(boite(g)).toBeNull();
  });

  it("la caméra voit toute la boîte, en large comme en haut", () => {
    const b = new Box3(new Vector3(0, 0, 0), new Vector3(20, 10, 4));
    for (const rapport of [2, 0.4])
      for (const [nom, direction] of Object.entries(VUES)) {
        const { position, cible, rayon } = placer(b, new Vector3(...direction), 40, rapport);
        const camera = new PerspectiveCamera(40, rapport, 0.1, 1000);
        camera.up.set(0, 0, 1);
        camera.position.copy(position);
        camera.lookAt(cible);
        camera.updateMatrixWorld(true);
        let loin = 0;
        for (const x of [0, 20]) for (const y of [0, 10]) for (const z of [0, 4]) {
          const p = new Vector3(x, y, z).project(camera);
          loin = Math.max(loin, Math.abs(p.x), Math.abs(p.y));
        }
        expect(loin, nom).toBeLessThanOrEqual(1);
        // De près, sans se perdre au loin.
        expect(loin, nom).toBeGreaterThan(0.2);
        expect(cible.toArray()).toEqual([10, 5, 2]);
        expect(rayon).toBeCloseTo(Math.hypot(20, 10, 4) / 2);
        expect(position.distanceTo(cible)).toBeCloseTo(rayon / Math.sin(Math.min(Math.PI / 9, Math.atan(Math.tan(Math.PI / 9) * rapport))));
      }
    expect(placer(new Box3(new Vector3(), new Vector3()), new Vector3(1, 0, 0), 40, 1).rayon).toBe(1);
  });

  it("chaque vue regarde de son côté", () => {
    const cote = (nom: string) => VUES[nom].map((x) => Math.round(x));
    expect(["face", "arriere", "gauche", "droite", "dessus", "dessous"].map(cote).map((v) => v.map((x) => x + 0))).toEqual([
      [0, -1, 0], [0, 1, 0], [-1, 0, 0], [1, 0, 0], [0, 0, 1], [0, 0, -1],
    ]);
    expect(VUES.iso.map(Math.sign)).toEqual([1, -1, 1]);
    // À la verticale exacte, la caméra ne saurait pas où est le haut.
    expect(VUES.dessus[1]).toBeLessThan(0);
    expect(VUES.dessous[1]).toBeLessThan(0);
  });

  it("la coupe cache ce qui dépasse", () => {
    const b = new Box3(new Vector3(-10, 0, 0), new Vector3(30, 8, 4));
    const p = coupe(b, "x", 0.25);
    expect(p.distanceToPoint(new Vector3(0, 3, 3))).toBe(0);
    expect(p.distanceToPoint(new Vector3(-10, 0, 0))).toBe(10);
    expect(p.distanceToPoint(new Vector3(30, 0, 0))).toBe(-30);
    expect(coupe(b, "z", 1).distanceToPoint(new Vector3(0, 0, 4))).toBe(0);
  });
});

describe("l'accroche d'une mesure", () => {
  // 200 × 100 pixels pour 20 × 10 unités : 10 pixels l'unité.
  const camera = new OrthographicCamera(-10, 10, 5, -5, 0.1, 100);
  camera.position.z = 50;
  camera.updateMatrixWorld(true);
  const triangle = new BufferGeometry().setFromPoints([new Vector3(0, 0, 0), new Vector3(4, 0, 0), new Vector3(0, 4, 0)]);
  const m = new Mesh(triangle);
  m.position.set(1, 0, 0);
  m.updateMatrixWorld(true);
  const viser = (x: number, y: number, rayon = 10, face: Intersection["face"] = { a: 0, b: 1, c: 2, normal: new Vector3(), materialIndex: 0 }) =>
    accrocher({ point: new Vector3(x, y, 0), object: m, face, distance: 1 }, camera, 200, 100, rayon).toArray();

  it("prend le sommet tout près, en pixels", () => {
    expect(viser(1.5, 0.5)).toEqual([1, 0, 0]);
    expect(viser(4.8, 0.1)).toEqual([5, 0, 0]);
    expect(viser(1.1, 3.5)).toEqual([1, 4, 0]);
    expect(viser(2, 0, 10)).toEqual([1, 0, 0]);
    expect(viser(1, 1, 10)).toEqual([1, 0, 0]);
    // Le plus près des deux.
    expect(viser(2.5, 0, 100)).toEqual([1, 0, 0]);
    expect(viser(3.5, 0, 100)).toEqual([5, 0, 0]);
  });

  it("garde le point touché sinon", () => {
    expect(viser(2.2, 1)).toEqual([2.2, 1, 0]);
    expect(viser(1.1, 0, 10, null)).toEqual([1.1, 0, 0]);
    const point = new Vector3(1, 0, 0);
    const autre = { point, object: new Group(), face: { a: 0, b: 1, c: 2, normal: new Vector3(), materialIndex: 0 }, distance: 1 };
    const p = accrocher(autre, camera, 200, 100, 10);
    expect(p).toEqual(point);
    expect(p).not.toBe(point);
  });
});
