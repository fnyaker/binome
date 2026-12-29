// L'image d'un croquis, telle qu'elle se voit : la feuille, son fond, les
// formes. Couvert par e2e/croquis.spec.ts : ici, il n'y a que le navigateur.

import { HAUTEUR, LARGEUR, type Mesurer, type Trait, corps, encreDe, epaisseur, interligne } from "../../croquis";
import { type Image, encoder, toile } from "../imagesNavigateur";
import { base } from "./Feuille";
import { dessiner } from "./trace";
import { tr } from "../../langues/langue";

/** Plus de pixels que d'unités : un agent relit mieux les petits textes. */
const NET = 1.25;

/** La police de la feuille, pour mesurer et dessiner hors d'elle. */
const police = (epais: boolean, famille: string) => `${corps(epais)}px ${famille}`;

export function creerMesure(famille: () => string): Mesurer {
  const ctx = toile(1, 1);
  return (ligne, epais) => {
    ctx.font = police(epais, famille());
    return ctx.measureText(ligne).width;
  };
}

/** `feuille` : l'élément à l'écran, dont les couleurs se lisent. */
export async function imageDe(feuille: HTMLElement, traits: Trait[], fond: string | null, nom: string, maxOctets: number): Promise<Image> {
  const temoin = document.createElement("span");
  feuille.append(temoin);
  const couleur = (v: string) => {
    temoin.style.color = v;
    return getComputedStyle(temoin).color;
  };
  try {
    const ctx = toile(LARGEUR * NET, HAUTEUR * NET);
    ctx.scale(NET, NET);
    ctx.fillStyle = getComputedStyle(feuille).backgroundColor;
    ctx.fillRect(0, 0, LARGEUR, HAUTEUR);
    if (fond) {
      const i = new Image();
      i.src = fond;
      await i.decode().catch(() => {
        throw new Error(tr("L'image de fond ne se lit pas : choisis-en une autre, ou retire-la."));
      });
      const [w, h] = [i.naturalWidth || 300, i.naturalHeight || 150];
      const k = Math.min(LARGEUR / w, HAUTEUR / h);
      ctx.drawImage(i, (LARGEUR - w * k) / 2, (HAUTEUR - h * k) / 2, w * k, h * k);
    }
    ctx.lineCap = ctx.lineJoin = "round";
    const famille = getComputedStyle(feuille).fontFamily;
    for (const t of traits) {
      ctx.fillStyle = ctx.strokeStyle = couleur(encreDe(t.couleur));
      if (t.forme === "texte") {
        ctx.font = police(t.epais, famille);
        t.texte.split("\n").forEach((l, i) => ctx.fillText(l, t.x, t.y + i * interligne(t.epais) + base(t.epais)));
        continue;
      }
      const { d, plein } = dessiner(t);
      ctx.lineWidth = epaisseur(t.epais);
      if (plein) ctx.fill(new Path2D(d));
      else ctx.stroke(new Path2D(d));
    }
    return await encoder(ctx.canvas, "image/png", nom, maxOctets);
  } finally {
    temoin.remove();
  }
}
