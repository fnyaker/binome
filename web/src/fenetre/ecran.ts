// La page de l'écran d'une application à fenêtre (docs/apercu.md § 4) : l'image
// de TigerVNC, la souris, le clavier et la taille. Elle vit sur l'origine de
// l'aperçu, servie par recettes/ecran.rs avec ecran.html.

import RFB from "@novnc/novnc";

import { langue, traducteur } from "../langues/petit";
import { frappes } from "./clavier";
import en from "./ecran.en.json";

const { texte } = traducteur({ en });

const REPRISE_MS = 1000;
const GUET_MS = 2000;

const dit = document.getElementById("dit")!;
const saisie = document.getElementById("saisie") as HTMLTextAreaElement;
let rfb: RFB | null = null;

// ecran.html est écrit en français.
if (langue() !== "fr") {
  document.title = texte("Écran de l'application");
  saisie.setAttribute("aria-label", texte("Écrire dans l'application"));
  document.getElementById("clavier")!.textContent = texte("Clavier");
  dit.textContent = texte("Connexion à l'écran de l'application…");
}

function ouvrir() {
  const r = new RFB(document.getElementById("ecran")!, `${location.origin.replace("http", "ws")}/flux`);
  // L'écran prend la taille de la carte ; à deux, l'autre le voit réduit.
  r.resizeSession = true;
  r.scaleViewport = true;
  r.background = "transparent";
  r.addEventListener("connect", () => {
    rfb = r;
    dit.textContent = "";
    void guetter();
  });
  r.addEventListener("disconnect", () => {
    rfb = null;
    dit.textContent = texte("L'écran de l'application ne répond plus. Nouvel essai…");
    setTimeout(ouvrir, REPRISE_MS);
  });
}

/** L'application peut tourner sans aucune fenêtre : l'écran vide le dit. */
async function guetter() {
  const ouverte: unknown = await fetch("/fenetre")
    .then((r) => (r.ok ? r.json() : null))
    .catch(() => null);
  // Regardé après la réponse : l'écran a pu se couper en l'attendant.
  if (!rfb || ouverte === null) return;
  dit.textContent = ouverte ? "" : texte("Aucune fenêtre ouverte : l'application tourne toujours. Relance-la pour la rouvrir.");
}

let avant = "";
saisie.addEventListener("input", () => {
  for (const t of frappes(avant, saisie.value)) rfb?.sendKey(t, null);
  avant = saisie.value;
});
document.getElementById("clavier")!.addEventListener("click", () => {
  avant = saisie.value = "";
  saisie.focus();
});

setInterval(() => void guetter(), GUET_MS);
ouvrir();
