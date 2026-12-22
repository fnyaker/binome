import { describe, expect, it } from "vitest";

import {
  BLOC_FLOU,
  adresser,
  aPlat,
  bornerImages,
  cadre,
  estCommandeBinome,
  imagesCles,
  imagesSelonHarness,
  lecture,
  mosaique,
  nomSortie,
  pasDuClip,
  placeLibre,
  signature,
  tentatives,
  texteLecture,
  trier,
  versImage,
  aChange,
} from "./captures";

const A = { id: "a1", name: "Assistant" };
const B = { id: "a2", name: "Œil" };
const C = { id: "a3", name: "Critique" };

describe("trier les fichiers joints", () => {
  const f = (name: string, type: string) => ({ name, type });

  it("garde les images des quatre types, dans la limite", () => {
    const tous = [f("a.png", "image/png"), f("b.jpg", "image/jpeg"), f("c.gif", "image/gif"), f("d.webp", "image/webp")];
    expect(trier(tous, 4, 8)).toEqual({ prises: tous, avis: null });
    expect(trier(tous, 3, 8)).toEqual({
      prises: tous.slice(0, 3),
      avis: "8 images au plus par message (réglage « Images par message ») : le reste n'est pas joint.",
    });
    expect(trier(tous, 0, 1).avis).toContain("1 image au plus");
    expect(trier(tous, 0, 1).prises).toEqual([]);
    // Moins que rien (la limite vient de baisser) : rien, pas la fin de la liste.
    expect(trier(tous, -1, 1).prises).toEqual([]);
  });

  it("dit ce qui n'est pas une image", () => {
    const bon = f("a.png", "image/png");
    expect(trier([f("x.svg", "image/svg+xml"), bon, f("", "")], 8, 8)).toEqual({
      prises: [bon],
      avis: "Pas joint : x.svg, fichier sans nom. Seules les images PNG, JPEG, GIF et WebP se joignent.",
    });
    expect(trier([f("x.pdf", "application/pdf"), bon, bon], 1, 1).avis).toBe(
      "Pas joint : x.pdf. Seules les images PNG, JPEG, GIF et WebP se joignent. " +
        "1 image au plus par message (réglage « Images par message ») : le reste n'est pas joint.",
    );
  });
});

describe("réencoder une image", () => {
  it("garde le type sans perte, sauf une photo, puis réduit jusqu'à la limite", () => {
    expect(tentatives("image/png")).toEqual([
      { type: "image/png", echelle: 1 },
      { type: "image/jpeg", echelle: 1 },
      { type: "image/jpeg", echelle: 0.5 },
      { type: "image/jpeg", echelle: 0.25 },
    ]);
    expect(tentatives("image/jpeg").map((t) => [t.type, t.echelle])).toEqual([
      ["image/jpeg", 1],
      ["image/jpeg", 0.5],
      ["image/jpeg", 0.25],
    ]);
    expect(tentatives("image/gif")[0].type).toBe("image/png");
  });

  it("le nom suit le type produit", () => {
    expect(nomSortie("photo.JPG", "image/jpeg")).toBe("photo.jpg");
    expect(nomSortie("a.b.gif", "image/png")).toBe("a.b.png");
    expect(nomSortie("sans", "image/png")).toBe("sans.png");
    expect(nomSortie("", "image/png")).toBe("image.png");
    expect(nomSortie(".png", "image/png")).toBe("image.png");
  });
});

describe("dessiner sur l'image", () => {
  it("ramène un point de l'écran à l'image, même réduite", () => {
    const vue = { left: 10, top: 20, width: 100, height: 50 };
    expect(versImage(60, 45, vue, 1000, 400)).toEqual({ x: 500, y: 200 });
    expect(versImage(10, 20, vue, 1000, 400)).toEqual({ x: 0, y: 0 });
  });

  it("fait un cadre entier dans l'image, dans n'importe quel sens", () => {
    expect(cadre({ x: 90.6, y: 5.2 }, { x: 10.4, y: 45.7 }, 100, 50)).toEqual({ x: 10, y: 5, w: 81, h: 41 });
    expect(cadre({ x: -20, y: -5 }, { x: 500, y: 500 }, 100, 50)).toEqual({ x: 0, y: 0, w: 100, h: 50 });
    // Un clic, ou un trait : pas un cadre.
    expect(cadre({ x: 10, y: 10 }, { x: 10, y: 10 }, 100, 50)).toBeNull();
    expect(cadre({ x: 10, y: 10 }, { x: 14, y: 13 }, 100, 50)).toBeNull();
    expect(cadre({ x: 10, y: 10 }, { x: 13, y: 14 }, 100, 50)).toBeNull();
    expect(cadre({ x: 10, y: 10 }, { x: 14, y: 14 }, 100, 50)).toEqual({ x: 10, y: 10, w: 4, h: 4 });
  });
});

describe("flouter", () => {
  /** Une image de bruit, sans deux pixels voisins pareils. */
  const bruit = (l: number, h: number) =>
    Uint8ClampedArray.from({ length: l * h * 4 }, (_, i) => (i % 4 === 3 ? 255 : (i * 7919 + (i >> 5) * 31) % 256));
  const couleurs = (p: Uint8ClampedArray, l: number, z: { x: number; y: number; w: number; h: number }) => {
    const vues = new Set<string>();
    for (let y = z.y; y < z.y + z.h; y++)
      for (let x = z.x; x < z.x + z.w; x++) vues.add(p.slice((y * l + x) * 4, (y * l + x) * 4 + 4).join());
    return vues;
  };

  it("remplace la zone par de gros pavés unis, et ne touche à rien d'autre", () => {
    const [l, h] = [200, 150];
    const avant = bruit(l, h);
    const p = avant.slice();
    const z = { x: 20, y: 10, w: 130, h: 70 };
    mosaique(p, l, z);
    // Moitié du petit côté : 35 pixels ; 130/35 → 3 colonnes, 70/35 → 2 rangs.
    expect(couleurs(p, l, z).size).toBeLessThanOrEqual(6);
    for (let y = 0; y < h; y++)
      for (let x = 0; x < l; x++) {
        const dedans = x >= 20 && x < 150 && y >= 10 && y < 80;
        const i = (y * l + x) * 4;
        if (!dedans) expect(p[i]).toBe(avant[i]);
        // Des niveaux grossiers : la moyenne exacte ne part pas non plus.
        else for (const c of [0, 1, 2]) expect(p[i + c] % 32).toBe(0);
      }
  });

  it("un pavé fait la moitié du petit côté de la zone", () => {
    // Un dégradé vers la droite et le bas : chaque pavé a sa couleur.
    const p = Uint8ClampedArray.from({ length: 250 * 160 * 4 }, (_, i) => {
      const n = Math.floor(i / 4);
      return i % 4 === 1 ? Math.floor(n / 250) * 1.5 : n % 250;
    });
    mosaique(p, 250, { x: 0, y: 0, w: 250, h: 160 });
    // Pavés de 80 : trois colonnes, deux rangs.
    expect(couleurs(p, 250, { x: 0, y: 0, w: 250, h: 1 }).size).toBe(3);
    expect(couleurs(p, 250, { x: 0, y: 0, w: 1, h: 160 }).size).toBe(2);
  });

  it("une petite zone devient un seul pavé, sans bande étroite au bord", () => {
    const p = bruit(100, 100);
    const petite = { x: 3, y: 4, w: BLOC_FLOU + 5, h: 10 };
    mosaique(p, 100, petite);
    expect(couleurs(p, 100, petite).size).toBe(1);
    const q = bruit(100, 100);
    // 65 pixels : deux pavés de plus de 32, pas deux pavés et un reste d'un pixel.
    const large = { x: 0, y: 0, w: 65, h: 40 };
    mosaique(q, 100, large);
    const ligne = Array.from({ length: 65 }, (_, x) => [...q.slice(x * 4, x * 4 + 3)].join());
    const changements = ligne.filter((c, i) => i > 0 && c !== ligne[i - 1]).length;
    expect(changements).toBeLessThanOrEqual(1);
  });

  it("prend la moyenne, arrondie, et rend la zone opaque", () => {
    const p = Uint8ClampedArray.from([0, 100, 255, 0, 200, 100, 255, 128]);
    mosaique(p, 2, { x: 0, y: 0, w: 2, h: 1 });
    expect([...p]).toEqual([96, 96, 224, 255, 96, 96, 224, 255]);
  });
});

describe("clip : les images clés", () => {
  const plat = (v: number) => new Array(100).fill(v);
  /** `n` cases sur 100 changées. */
  const change = (n: number, v = 200) => plat(10).map((x, i) => (i < n ? v : x));

  it("réduit une image en gris", () => {
    expect(signature(Uint8ClampedArray.from([0, 0, 0, 255, 255, 255, 255, 255, 30, 60, 90, 255]))).toEqual([0, 255, 60]);
  });

  it("voit un changement à partir d'une case sur deux cents, pas un frémissement", () => {
    expect(aChange(plat(10), plat(10))).toBe(false);
    expect(aChange(plat(10), change(1))).toBe(true);
    expect(aChange(plat(10), plat(26))).toBe(false);
    expect(aChange(plat(10), plat(27))).toBe(true);
    expect(aChange(plat(27), plat(10))).toBe(true);
    const grand = new Array(400).fill(0);
    expect(aChange(grand, grand.map((x, i) => (i < 1 ? 200 : x)))).toBe(false);
    expect(aChange(grand, grand.map((x, i) => (i < 2 ? 200 : x)))).toBe(true);
  });

  it("garde la première et celles où l'écran change", () => {
    expect(imagesCles([], 4)).toEqual([]);
    expect(imagesCles([plat(1)], 4)).toEqual([0]);
    expect(imagesCles([plat(1), plat(1), plat(1)], 4)).toEqual([0]);
    expect(imagesCles([plat(1), plat(1), plat(99), plat(99), plat(1)], 4)).toEqual([0, 2, 4]);
    // Au seuil exact, une case sur deux cents, elle compte.
    const fine = new Array(200).fill(0);
    expect(imagesCles([fine, fine.map((x, i) => (i === 7 ? 200 : x))], 4)).toEqual([0, 1]);
    // Un glissement lent finit par compter : on compare à la dernière gardée.
    expect(imagesCles([plat(0), plat(10), plat(20), plat(30)], 4)).toEqual([0, 2]);
  });

  it("au-delà de la limite, garde les bouts et les plus grands changements", () => {
    const suite = [plat(10), change(5), change(60), change(62), change(5), plat(10)];
    expect(imagesCles(suite, 9)).toEqual([0, 1, 2, 3, 4, 5]);
    expect(imagesCles(suite, 4)).toEqual([0, 2, 4, 5]);
    expect(imagesCles(suite, 3)).toHaveLength(3);
    expect(imagesCles(suite, 2)).toEqual([0, 5]);
  });

  it("regarde l'écran quatre fois par seconde", () => {
    expect(pasDuClip(5)).toBe(20);
    expect(pasDuClip(1)).toBe(4);
  });
});

describe("qui lit les images", () => {
  const harness = (id: string, status: unknown) => ({ id, status }) as never;
  const pret = (capabilities: unknown) => ({ state: "ready", handshake: { capabilities } });

  it("la session dit vrai, sinon ce que le harness a annoncé, sinon on ne sait pas", () => {
    const hs = [
      harness("voit", pret({ promptCapabilities: { image: true } })),
      harness("aveugle", pret({ promptCapabilities: {} })),
      harness("muet", pret(null)),
      harness("vide", pret({})),
      harness("connexion", { state: "connecting" }),
    ];
    const dit = (session: boolean | null | undefined, h: string) => imagesSelonHarness(session, h, hs);
    expect(dit(true, "aveugle")).toBe(true);
    expect(dit(false, "voit")).toBe(false);
    expect(dit(null, "voit")).toBe(true);
    expect(dit(undefined, "aveugle")).toBe(false);
    expect(dit(null, "muet")).toBe(false);
    expect(dit(null, "vide")).toBe(false);
    expect(dit(null, "connexion")).toBeNull();
    expect(dit(null, "absent")).toBeNull();
    expect(imagesSelonHarness(null, "voit", undefined)).toBeNull();
  });

  it("sépare ceux qui refusent, les inconnus, et propose les autres", () => {
    const lit = (id: string) => ({ a1: false, a2: true, a3: null })[id] ?? null;
    expect(lecture([A, C], [A, B, C], lit)).toEqual({ refusent: [A], inconnus: [C], proposes: [B] });
    expect(lecture([B], [A, B, C], lit)).toEqual({ refusent: [], inconnus: [], proposes: [] });
    // Déjà destinataire : rien de nouveau à proposer… sauf à lui seul.
    expect(lecture([A, B], [A, B, C], lit).proposes).toEqual([B]);
  });

  it("le dit clairement", () => {
    expect(texteLecture({ refusent: [A], inconnus: [], proposes: [] })).toBe(
      "Assistant ne lit pas les images : il n'aurait que le texte.",
    );
    expect(texteLecture({ refusent: [A, C], inconnus: [B], proposes: [] })).toBe(
      "Assistant et Critique ne lisent pas les images : ils n'auraient que le texte.",
    );
    expect(texteLecture({ refusent: [], inconnus: [B], proposes: [] })).toBe(
      "On ne sait pas encore si Œil lit les images : sinon, le fil le dira.",
    );
    expect(texteLecture({ refusent: [], inconnus: [A, B, C], proposes: [] })).toBe(
      "On ne sait pas encore si Assistant, Œil et Critique lisent les images : sinon, le fil le dira.",
    );
    expect(texteLecture({ refusent: [], inconnus: [], proposes: [] })).toBeNull();
  });

  it("adresse le message à un autre agent, sans les anciennes mentions", () => {
    const tous = [A, B, C];
    expect(adresser("@Assistant regarde ça", tous, "Œil")).toBe("@Œil regarde ça");
    expect(adresser("regarde @tous  ici @Critique", tous, "Œil")).toBe("@Œil regarde ici");
    expect(adresser("", tous, "Œil")).toBe("@Œil");
    expect(adresser("a@b.fr\nligne 2", tous, "Œil")).toBe("@Œil a@b.fr\nligne 2");
  });

  it("reconnaît une commande de Binome, qui n'emporte pas d'image", () => {
    expect(estCommandeBinome("/vider", [A])).toBe(true);
    expect(estCommandeBinome("  @Assistant /compacter tout", [A])).toBe(true);
    expect(estCommandeBinome("/vider @Assistant", [A])).toBe(true);
    expect(estCommandeBinome("/Vider", [A])).toBe(true);
    expect(estCommandeBinome("/arreter", [A])).toBe(true);
    expect(estCommandeBinome("/arrêter", [A])).toBe(true);
    expect(estCommandeBinome("/viderons", [A])).toBe(false);
    expect(estCommandeBinome("/compact", [A])).toBe(false);
    expect(estCommandeBinome("fais /vider", [A])).toBe(false);
    expect(estCommandeBinome("", [A])).toBe(false);
  });
});

describe("poser dans le canevas", () => {
  const e = (canvas: string, x: number, y: number, w: number) => ({ canvas, x, y, w });
  it("à droite de ce qui y est déjà", () => {
    expect(placeLibre([], "c")).toEqual({ canevas: "c", x: 0, y: 0 });
    expect(placeLibre([e("autre", 900, 900, 10)], "c")).toEqual({ canevas: "c", x: 0, y: 0 });
    expect(placeLibre([e("c", 10, 50, 200), e("c", 100, -20, 40)], "c")).toEqual({ canevas: "c", x: 242, y: -20 });
  });
});

describe("réglages des images", () => {
  it("reste dans les bornes du moteur, en entiers", () => {
    expect(bornerImages("imageMaxMb", 0)).toBe(1);
    expect(bornerImages("imageMaxMb", 21)).toBe(20);
    expect(bornerImages("imageMaxCount", 0)).toBe(1);
    expect(bornerImages("imageMaxCount", 99)).toBe(20);
    expect(bornerImages("clipSeconds", 0)).toBe(1);
    expect(bornerImages("clipSeconds", 99)).toBe(30);
    expect(bornerImages("clipFrames", 1)).toBe(2);
    expect(bornerImages("clipFrames", 99)).toBe(20);
    expect(bornerImages("clipFrames", 6.9)).toBe(6);
    expect(bornerImages("clipFrames", NaN)).toBeNull();
  });
});

it("met à plat les listes de noms", () => {
  expect(aPlat([])).toBe("");
  expect(aPlat([A])).toBe("Assistant");
  expect(aPlat([A, B])).toBe("Assistant et Œil");
  expect(aPlat([A, B, C])).toBe("Assistant, Œil et Critique");
});
