import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { BoxGeometry, type BufferGeometry, Color, Mesh, type MeshStandardMaterial, Scene } from "three";
import { zipSync, strToU8 } from "three/examples/jsm/libs/fflate.module.js";
import { describe, expect, it, vi } from "vitest";

import { FORMATS, type LireCao, type ResultatCao, compter, deCao, lire } from "./lire";
import { boite } from "./pieces";

const octets = (t: string) => new Uint8Array([...t].map((c) => c.charCodeAt(0))).buffer;
const jamais: LireCao = () => Promise.reject(new Error("pas de CAO ici"));
const maillages = (o: { traverse: (f: (e: object) => void) => void }) => {
  const out: Mesh<BufferGeometry, MeshStandardMaterial>[] = [];
  o.traverse((e) => void (e instanceof Mesh && out.push(e)));
  return out;
};
const STL = "solid coin\nfacet normal 0 0 0\nouter loop\nvertex 0 0 0\nvertex 3 0 0\nvertex 0 2 0\nendloop\nendfacet\nendsolid coin\n";
const OBJ = "o Cale\nmtllib a.mtl\nusemtl rouge\nv 0 0 0\nv 1 0 0\nv 0 5 0\nf 1 2 3\n";
const PLY = (couleur: boolean) =>
  `ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\n${couleur ? "property uchar red\nproperty uchar green\nproperty uchar blue\n" : ""}element face 1\nproperty list uchar int vertex_indices\nend_header\n${["0 0 0", "1 0 0", "0 1 0"].map((l) => l + (couleur ? " 255 0 0" : "")).join("\n")}\n3 0 1 2\n`;

function gltf(uri = "data:application/octet-stream;base64,") {
  const p = new Float32Array([0, 0, 0, 1, 0, 0, 0, 5, 0]);
  const b64 = btoa(String.fromCharCode(...new Uint8Array(p.buffer)));
  return JSON.stringify({
    asset: { version: "2.0" },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0, name: "Aile" }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }],
    accessors: [{ bufferView: 0, componentType: 5126, count: 3, type: "VEC3", min: [0, 0, 0], max: [1, 5, 0] }],
    bufferViews: [{ buffer: 0, byteLength: 36 }],
    buffers: [{ byteLength: 36, uri: uri.startsWith("data:") ? uri + b64 : uri }],
  });
}

/** Le même, dans l'enveloppe binaire d'un .glb. */
function glb() {
  const json = new TextEncoder().encode(gltf().padEnd(Math.ceil(gltf().length / 4) * 4));
  const v = new DataView(new ArrayBuffer(20 + json.length));
  [0x46546c67, 2, v.byteLength, json.length, 0x4e4f534a].forEach((x, i) => v.setUint32(4 * i, x, true));
  new Uint8Array(v.buffer).set(json, 20);
  return v.buffer;
}

const TROIS_MF = (unite = "") => {
  const modele = `<?xml version="1.0"?><model ${unite} xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources><object id="1" type="model" name="Bouton"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="7" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources><build><item objectid="1"/></build></model>`;
  const rels = `<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="r0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>`;
  return zipSync({ "_rels/.rels": strToU8(rels), "3D/3dmodel.model": strToU8(modele) }).slice().buffer as ArrayBuffer;
};

describe("lire une pièce", () => {
  it("STL : au nom du fichier, à la couleur du thème, sans unité", async () => {
    const { objet, unite } = await lire("meca/v1.2/Coin.v3.STL", octets(STL), jamais);
    expect(unite).toBeNull();
    const [m] = maillages(objet);
    expect([m.name, compter(m), m.material.userData.neutre]).toEqual(["Coin.v3", 1, true]);
    // Une normale nulle dans le fichier laisserait la pièce noire.
    expect([...m.geometry.getAttribute("normal").array].slice(0, 3)).toEqual([0, 0, 1]);
    expect([m.material.metalness, m.material.roughness]).toEqual([0.1, 0.65]);
    expect(boite(objet)?.max.toArray()).toEqual([3, 2, 0]);
  });

  it("PLY : garde les couleurs des points, calcule la lumière", async () => {
    const lu = async (c: boolean) => maillages((await lire("a/scan.ply", octets(PLY(c)), jamais)).objet)[0];
    const [avec, sans] = [await lu(true), await lu(false)];
    expect(avec.name).toBe("scan");
    expect([avec.material.vertexColors, avec.material.userData.neutre]).toEqual([true, false]);
    expect([sans.material.vertexColors, sans.material.userData.neutre]).toEqual([false, true]);
    expect([...sans.geometry.getAttribute("normal").array].slice(0, 3)).toEqual([0, 0, 1]);
  });

  it("OBJ : y monte dans le fichier, z à l'écran ; la couleur du thème", async () => {
    const { objet, unite } = await lire("cale.obj", octets(OBJ), jamais);
    expect(unite).toBeNull();
    const [m] = maillages(objet);
    expect([m.name, m.material.userData.neutre]).toEqual(["Cale", true]);
    expect(boite(objet)?.max.z).toBeCloseTo(5);
  });

  it("glTF : en mètres, z monte ; refuse celui qui a des voisins", async () => {
    const { objet, unite } = await lire("aile.gltf", octets(gltf()), jamais);
    expect(unite).toBe("m");
    expect(maillages(objet)[0].name).toBe("Aile");
    expect(boite(objet)?.max.z).toBeCloseTo(5);
    await expect(lire("aile.gltf", octets(gltf("aile.bin")), jamais)).rejects.toThrow("Ce glTF a ses données dans d'autres fichiers : enregistre-le en .glb.");
    await expect(lire("aile.gltf", octets(gltf("aile.bin").replace('"uri":', '"uri" : ')), jamais)).rejects.toThrow("en .glb");
  });

  it("glTF binaire : pareil", async () => {
    const { objet, unite } = await lire("aile.GLB", glb(), jamais);
    expect([unite, maillages(objet)[0].name]).toEqual(["m", "Aile"]);
  });

  it("3MF : ses pièces et leurs noms", async () => {
    const { objet, unite } = await lire("bouton.3mf", TROIS_MF(), jamais);
    expect(unite).toBe("mm");
    const autres = { micron: "µm", millimeter: "mm", centimeter: "cm", meter: "m", inch: "po", foot: "pi" };
    for (const [nom, attendue] of Object.entries(autres)) expect((await lire("b.3mf", TROIS_MF(`xml:lang="fr" unit="${nom}"`), jamais)).unite).toBe(attendue);
    expect(boite(objet)?.max.toArray()).toEqual([7, 1, 0]);
  });

  it("CAO : la confie à OpenCascade, en millimètres", async () => {
    const lireCao = vi.fn<LireCao>(async () => RESULTAT);
    for (const [nom, sorte] of [["a.step", "Step"], ["a.STP", "Step"], ["a.iges", "Iges"], ["a.igs", "Iges"], ["a.brep", "Brep"], ["a.brp", "Brep"]]) {
      const o = octets(nom);
      const { objet, unite } = await lire(nom, o, lireCao);
      expect(lireCao).toHaveBeenLastCalledWith(sorte, o);
      expect(unite).toBe("mm");
      expect(maillages(objet)).toHaveLength(2);
    }
  });

  it("dit ce qui ne va pas", async () => {
    const formats = "Ce genre de fichier ne se montre pas ici : .step, .stp, .stl, .3mf, .obj, .glb, .gltf, .ply, .iges, .igs, .brep, .brp.";
    for (const nom of ["a.sldprt", "sans-extension", "dossier.stl/lisez-moi"]) await expect(lire(nom, octets(STL), jamais)).rejects.toThrow(formats);
    expect(FORMATS).toHaveLength(12);
    await expect(lire("vide.obj", octets("o rien\n"), jamais)).rejects.toThrow("Ce fichier ne contient aucune surface à montrer.");
  });
});

const RESULTAT: ResultatCao = {
  success: true,
  root: { name: "", meshes: [], children: [{ name: "Carter", meshes: [0], children: [{ name: "Axe", meshes: [1], children: [] }] }] },
  meshes: [
    { name: "Coque", color: [1, 0, 0.5], attributes: { position: { array: [0, 0, 0, 1, 0, 0, 0, 1, 0] }, normal: { array: [0, 1, 0, 0, 1, 0, 0, 1, 0] } }, index: { array: [0, 1, 2] } },
    { name: "", attributes: { position: { array: [0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 1, 0] } }, index: { array: [0, 1, 2, 1, 3, 2] } },
  ],
};

describe("l'arbre d'OpenCascade", () => {
  it("garde les assemblages, les noms, les couleurs et les normales", () => {
    const g = deCao(RESULTAT);
    const carter = g.children[0];
    expect(carter.name).toBe("Carter");
    expect(carter.children.map((c) => c.name)).toEqual(["Coque", "Axe"]);
    const [coque, axe] = maillages(g);
    expect(axe.name).toBe("Axe");
    expect(coque.material.color.equals(new Color().setRGB(1, 0, 0.5))).toBe(true);
    expect([coque.material.userData.neutre, axe.material.userData.neutre]).toEqual([undefined, true]);
    expect([...coque.geometry.getAttribute("normal").array].slice(0, 3)).toEqual([0, 1, 0]);
    expect([...axe.geometry.getAttribute("normal").array].slice(0, 3)).toEqual([0, 0, 1]);
    expect([compter(coque), compter(axe)]).toEqual([1, 2]);
  });

  it("peint chaque face à sa couleur, les autres à celle de la pièce", () => {
    const [coque, axe] = RESULTAT.meshes;
    const peinte = (color?: [number, number, number]) => maillages(deCao({ ...RESULTAT, meshes: [coque, { ...axe, color, brep_faces: [{ first: 0, last: 0, color: [0, 1, 0] }, { first: 1, last: 1, color: null }] }] }))[1];
    const m = peinte([1, 0, 0]);
    expect([m.material.vertexColors, m.material.userData.neutre]).toEqual([true, false]);
    // Le triangle 1 a repris les sommets 1 et 2 : les faces d'OpenCascade n'en partagent pas.
    expect([...m.geometry.getAttribute("color").array]).toEqual([0, 1, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0]);
    expect([...peinte().geometry.getAttribute("color").array].slice(3, 6).map((x) => x.toFixed(1))).toEqual(["0.6", "0.6", "0.6"]);
    const nue = deCao({ ...RESULTAT, meshes: [coque, { ...axe, brep_faces: [{ first: 0, last: 1, color: null }] }] });
    expect(maillages(nue)[1].material.vertexColors).toBe(false);
  });

  it("dit quand il n'a pas su lire", () => {
    expect(() => deCao({ ...RESULTAT, success: false })).toThrow("OpenCascade n'a pas su lire ce fichier.");
  });

  it("lit un vrai STEP avec le vrai OpenCascade", async () => {
    const occt = await createRequire(import.meta.url)("occt-import-js")();
    const step = readFileSync("e2e/exemples/cube.step");
    const { objet } = await lire("cube.step", step.buffer.slice(step.byteOffset, step.byteOffset + step.length) as ArrayBuffer, async (sorte, o) => occt[`Read${sorte}File`](new Uint8Array(o), null));
    const b = boite(objet);
    expect(b?.max.clone().sub(b.min).toArray().map(Math.round)).toEqual([10, 10, 10]);
    expect(maillages(objet).reduce((n, m) => n + compter(m), 0)).toBe(12);
  });
});

it("compte les triangles, indexés ou non", () => {
  const g = new BoxGeometry();
  expect(compter(new Mesh(g))).toBe(12);
  expect(compter(new Mesh(g.toNonIndexed()))).toBe(12);
  expect(compter(new Mesh())).toBe(0);
  expect(new Scene().children).toEqual([]);
});
