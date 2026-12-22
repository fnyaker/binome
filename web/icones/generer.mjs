// Dessine les icônes PNG de l'application installée (public/) depuis icone.svg
// et les jetons du thème. À relancer à la main si l'un des deux change :
//   node icones/generer.mjs   (PW_CHROMIUM : un Chromium déjà là)
import { chromium } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const lire = (f) => readFileSync(new URL(f, import.meta.url), "utf8");
const [svg, jetons] = [lire("icone.svg"), lire("../src/theme/jetons.css")];

// `forme` : le fond ; `place` : la part occupée par le dessin (une icône
// masquable garde l'essentiel dans son cercle central, à 80 %).
const ICONES = [
  { nom: "icone-192.png", taille: 192, arrondi: "22%", place: "100%" },
  { nom: "icone-512.png", taille: 512, arrondi: "22%", place: "100%" },
  { nom: "icone-masquable-512.png", taille: 512, arrondi: "0", place: "86%" },
  { nom: "apple-touch-icon.png", taille: 180, arrondi: "0", place: "100%" },
];

const navigateur = await chromium.launch({ executablePath: process.env.PW_CHROMIUM || undefined });
for (const { nom, taille, arrondi, place } of ICONES) {
  const page = await navigateur.newPage({ viewport: { width: taille, height: taille } });
  await page.setContent(`<style>${jetons}
    html, body { margin: 0; background: none; }
    div { width: 100vw; height: 100vh; display: grid; place-items: center; background: var(--encre-ground); border-radius: ${arrondi}; }
    svg { width: ${place}; }</style><div>${svg}</div>`);
  await page.screenshot({ path: fileURLToPath(new URL(`../public/${nom}`, import.meta.url)), omitBackground: true });
  await page.close();
}
await navigateur.close();
