// Lit une pièce en 3D (STL, OBJ, PLY, glTF, 3MF, STEP, IGES, BREP) en un arbre
// d'objets three.js. La carte Vue 3D s'en sert (docs/cartes.md § 3).

import { BufferAttribute, BufferGeometry, Group, Mesh, MeshStandardMaterial } from "three";
import { strFromU8, unzipSync } from "three/examples/jsm/libs/fflate.module.js";
import { ThreeMFLoader } from "three/examples/jsm/loaders/3MFLoader.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { OBJLoader } from "three/examples/jsm/loaders/OBJLoader.js";
import { PLYLoader } from "three/examples/jsm/loaders/PLYLoader.js";
import { STLLoader } from "three/examples/jsm/loaders/STLLoader.js";

import { traducteur } from "../../langues/petit";
import en from "./trois.en.json";

const { texte } = traducteur({ en });

export interface Piece {
  /** L'axe z y monte toujours : les pièces des formats où y monte sont tournées. */
  objet: Group;
  /** L'unité que le format impose ; `null` : le fichier ne la dit pas. */
  unite: string | null;
}

type Rvb = [number, number, number];
/** Ce que rend OpenCascade (occt-import-js) d'un fichier de CAO. */
export interface ResultatCao {
  success: boolean;
  root: NoeudCao;
  meshes: {
    name: string;
    color?: Rvb;
    attributes: { position: { array: number[] }; normal?: { array: number[] } };
    index: { array: number[] };
    /** Ses faces : du premier au dernier triangle, et leur couleur s'il y en a une. */
    brep_faces?: { first: number; last: number; color: Rvb | null }[];
  }[];
}
interface NoeudCao {
  name: string;
  meshes: number[];
  children: NoeudCao[];
}
export type SorteCao = "Step" | "Iges" | "Brep";
/** Triangule un fichier de CAO, hors du fil de la page. */
export type LireCao = (sorte: SorteCao, octets: ArrayBuffer) => Promise<ResultatCao>;

const CAO: Record<string, SorteCao> = { step: "Step", stp: "Step", iges: "Iges", igs: "Iges", brep: "Brep", brp: "Brep" };
export const FORMATS = ["step", "stp", "stl", "3mf", "obj", "glb", "gltf", "ply", "iges", "igs", "brep", "brp"];

/** Une matière à la couleur du fichier, ou à celle du thème (`userData.neutre`). */
function matiere(couleur?: Rvb): MeshStandardMaterial {
  const m = new MeshStandardMaterial({ metalness: 0.1, roughness: 0.65 });
  if (couleur) m.color.fromArray(couleur);
  else m.userData.neutre = true;
  return m;
}

function maillage(g: BufferGeometry, nom: string): Mesh {
  if (!g.getAttribute("normal")) g.computeVertexNormals();
  const m = matiere();
  if (g.getAttribute("color")) {
    m.vertexColors = true;
    m.userData.neutre = false;
  }
  const objet = new Mesh(g, m);
  objet.name = nom;
  return objet;
}

/** Une face sans couleur parmi des faces peintes. */
const GRIS: Rvb = [0.6, 0.6, 0.6];

/** L'arbre d'un fichier de CAO : ses assemblages et ses pièces, avec leurs noms. */
export function deCao({ success, root, meshes }: ResultatCao): Group {
  if (!success) throw new Error(texte("OpenCascade n'a pas su lire ce fichier."));
  const noeud = (n: NoeudCao): Group => {
    const g = new Group();
    g.name = n.name;
    for (const i of n.meshes) {
      const m = meshes[i];
      const geometrie = new BufferGeometry();
      geometrie.setAttribute("position", new BufferAttribute(new Float32Array(m.attributes.position.array), 3));
      if (m.attributes.normal) geometrie.setAttribute("normal", new BufferAttribute(new Float32Array(m.attributes.normal.array), 3));
      geometrie.setIndex(new BufferAttribute(new Uint32Array(m.index.array), 1));
      if (m.brep_faces?.some((f) => f.color)) {
        const couleurs = new Float32Array(m.attributes.position.array.length);
        for (const f of m.brep_faces)
          for (const s of m.index.array.slice(f.first * 3, f.last * 3 + 3)) couleurs.set(f.color ?? m.color ?? GRIS, s * 3);
        geometrie.setAttribute("color", new BufferAttribute(couleurs, 3));
      }
      const objet = maillage(geometrie, m.name || n.name);
      if (m.color && !geometrie.getAttribute("color")) objet.material = matiere(m.color);
      g.add(objet);
    }
    for (const e of n.children) g.add(noeud(e));
    return g;
  };
  return noeud(root);
}

/** Le nom d'un fichier, sans son dossier ni son extension. */
const nomSeul = (chemin: string) => chemin.replace(/^.*\//, "").replace(/\.[^.]*$/, "");

const UNITES: Record<string, string> = { micron: "µm", centimeter: "cm", meter: "m" };

/** L'unité d'un 3MF : des millimètres, sauf si son modèle en dit une autre. */
function unite3mf(octets: ArrayBuffer): string {
  const modeles = Object.values(unzipSync(new Uint8Array(octets), { filter: (f) => f.name.endsWith("3dmodel.model") }));
  const nom = /<model[^>]*\sunit="(\w+)"/.exec(strFromU8(modeles[0]))?.[1] ?? "";
  // Un Français lit un pouce et un pied.
  if (nom === "inch") return texte("po");
  if (nom === "foot") return texte("pi");
  return UNITES[nom] ?? "mm";
}

/** Lit une pièce d'après l'extension de son nom ; lève une erreur lisible. */
export async function lire(chemin: string, octets: ArrayBuffer, lireCao: LireCao): Promise<Piece> {
  const ext = /\.([^./]+)$/.exec(chemin)?.[1].toLowerCase() ?? "";
  const objet = new Group();
  const contenu = () => new TextDecoder().decode(octets);
  let unite: string | null = null;
  let yMonte = false;
  if (ext in CAO) {
    objet.add(deCao(await lireCao(CAO[ext], octets)));
    unite = "mm";
  } else if (ext === "stl") {
    // Beaucoup d'exports laissent des normales nulles : elles se recalculent.
    const g = new STLLoader().parse(octets).deleteAttribute("normal");
    objet.add(maillage(g, nomSeul(chemin)));
  } else if (ext === "ply") objet.add(maillage(new PLYLoader().parse(octets), nomSeul(chemin)));
  else if (ext === "3mf") {
    objet.add(new ThreeMFLoader().parse(octets));
    unite = unite3mf(octets);
  } else if (ext === "obj") {
    const o = new OBJLoader().parse(contenu());
    // Les couleurs d'un OBJ sont dans un autre fichier : la pièce prend celle du thème.
    o.traverse((e) => {
      if (e instanceof Mesh) e.material = matiere();
    });
    objet.add(o);
    yMonte = true;
  } else if (ext === "glb" || ext === "gltf") {
    if (ext === "gltf" && /"uri"\s*:\s*"(?!data:)/.test(contenu())) throw new Error(texte("Ce glTF a ses données dans d'autres fichiers : enregistre-le en .glb."));
    objet.add((await new GLTFLoader().parseAsync(octets, "")).scene);
    unite = "m";
    yMonte = true;
  } else throw new Error(texte("Ce genre de fichier ne se montre pas ici : {formats}.", { formats: FORMATS.map((f) => `.${f}`).join(", ") }));
  if (yMonte) objet.rotation.x = Math.PI / 2;
  objet.updateMatrixWorld(true);
  let vide = true;
  objet.traverse((e) => {
    if (e instanceof Mesh && compter(e) > 0) vide = false;
  });
  if (vide) throw new Error(texte("Ce fichier ne contient aucune surface à montrer."));
  return { objet, unite };
}

/** Le nombre de triangles d'un maillage. */
export const compter = (m: Mesh): number => {
  const g = m.geometry as BufferGeometry;
  return Math.floor((g.index?.count ?? g.getAttribute("position")?.count ?? 0) / 3);
};
