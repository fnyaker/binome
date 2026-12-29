// Dessine un texte Mermaid (docs/fichier.md § 1) avec la bibliothèque que Binome
// sert déjà à ses cartes. Le dessin sort en image isolée : même mal assaini, il
// ne lancerait et ne chargerait rien.

import { tr } from "../../langues/langue";

interface Mermaid {
  initialize: (c: object) => void;
  render: (id: string, texte: string) => Promise<{ svg: string }>;
}

let charge: Promise<Mermaid> | undefined;
function charger(): Promise<Mermaid> {
  charge ??= new Promise((ok, non) => {
    const s = document.createElement("script");
    s.src = "/bibliotheques/mermaid.js";
    s.onload = () => ok((window as unknown as { mermaid: Mermaid }).mermaid);
    s.onerror = () => {
      charge = undefined;
      s.remove();
      non(new Error(tr("L'outil de dessin ne s'est pas chargé. Recharge la page.")));
    };
    document.head.append(s);
  });
  return charge;
}

/** La valeur calculée d'un jeton : Mermaid ne lit pas les variables CSS. */
function couleurs() {
  const temoin = document.createElement("i");
  temoin.hidden = true;
  document.body.append(temoin);
  const toile = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
  const lire = (jeton: string) => {
    temoin.style.color = `var(--${jeton})`;
    // Mermaid ne comprend pas toutes les écritures de couleur : on la lui donne en hexadécimal.
    toile.clearRect(0, 0, 1, 1);
    toile.fillStyle = getComputedStyle(temoin).color;
    toile.fillRect(0, 0, 1, 1);
    const [r, v, b] = toile.getImageData(0, 0, 1, 1).data;
    return `#${[r, v, b].map((x) => x.toString(16).padStart(2, "0")).join("")}`;
  };
  const series = Object.fromEntries(
    [1, 2, 3, 4, 5, 6, 7, 8].flatMap((i) => [[`pie${i}`, lire(`serie-${i}`)], [`git${i - 1}`, lire(`serie-${i}`)]]),
  );
  const r = {
    background: lire("surface-1"),
    primaryColor: lire("surface-2"),
    primaryTextColor: lire("text"),
    primaryBorderColor: lire("line-strong"),
    secondaryColor: lire("surface-1"),
    tertiaryColor: lire("surface-1"),
    lineColor: lire("text-dim"),
    textColor: lire("text"),
    noteBkgColor: lire("surface-2"),
    noteTextColor: lire("text"),
    noteBorderColor: lire("line-strong"),
    errorBkgColor: lire("surface-2"),
    errorTextColor: lire("danger"),
    ...series,
  };
  temoin.remove();
  return r;
}

/** Une police du système : dans une image, celles de la page n'existent pas. */
const POLICE = "system-ui, sans-serif";
let numero = 0;

/** Le SVG d'un texte Mermaid ; rejette avec une phrase. */
export async function dessiner(texte: string): Promise<string> {
  const mermaid = await charger();
  const id = `dessin-fichier-${++numero}`;
  mermaid.initialize({
    startOnLoad: false,
    securityLevel: "strict",
    suppressErrorRendering: true,
    theme: "base",
    fontFamily: POLICE,
    // Du texte SVG : une image ne montre pas toujours du HTML.
    htmlLabels: false,
    flowchart: { htmlLabels: false },
    themeVariables: { fontFamily: POLICE, fontSize: "14px", ...couleurs() },
  });
  try {
    const { svg } = await mermaid.render(id, texte);
    const doc = new DOMParser().parseFromString(svg, "text/html").querySelector("svg")!;
    // Sa vraie taille : sans elle, l'image prendrait celle du navigateur.
    const { width, height } = doc.viewBox.baseVal;
    doc.setAttribute("width", String(Math.ceil(width)));
    doc.setAttribute("height", String(Math.ceil(height)));
    doc.style.maxWidth = "";
    return new XMLSerializer().serializeToString(doc);
  } catch (e) {
    // Mermaid laisse parfois son essai dans la page.
    document.getElementById(`d${id}`)?.remove();
    throw new Error(expliquerMermaid(e));
  }
}

/** L'erreur de Mermaid, expliquée : sa ligne, l'extrait, puis son message. */
export function expliquerMermaid(e: unknown): string {
  const brut = String((e as Error)?.message ?? e).trim();
  const lu = /^Error at line (\d+), column (\d+): (.*)\n([^]*)$/.exec(brut) ?? /^Parse error on line (\d+)()():\n([^]*)$/.exec(brut);
  if (lu) {
    const extrait = lu[4].split("\n").slice(0, 2).join("\n");
    const lieu = lu[2]
      ? tr("Erreur à la ligne {ligne}, colonne {colonne} :", { ligne: lu[1], colonne: lu[2] })
      : tr("Erreur à la ligne {ligne} :", { ligne: lu[1] });
    return [lieu, extrait, ...(lu[3] ? [tr("Mermaid dit : {message}", { message: lu[3] })] : [])].join("\n");
  }
  // pas-un-texte : le message de Mermaid, en anglais
  if (brut.startsWith("No diagram type"))
    return tr("La première ligne doit dire le genre de diagramme : flowchart LR, sequenceDiagram, stateDiagram-v2, gantt…");
  return tr("Ce diagramme ne se dessine pas. Mermaid dit : {message}", { message: brut });
}
