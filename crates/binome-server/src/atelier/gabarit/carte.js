// @ts-check
/// <reference path="./binome.d.ts" />

// Les réglages de la carte (modele.json, « parametres ») : la carte se
// recharge quand ils changent.
const pas = Number(binome.parametres.lire("pas")) || 1;
const sortie = /** @type {HTMLElement} */ (document.getElementById("valeur"));

// L'état est gardé dans le projet, vu par tous et par les agents.
const valeur = () => Number(binome.etat.lire("valeur") ?? 0);
const montrer = () => (sortie.textContent = String(valeur()));
binome.etat.surChangement(montrer);
montrer();

/** @param {number} n */
async function regler(n) {
  await binome.etat.ecrire("valeur", n);
  // Prévient les autres cartes : le sujet est déclaré dans manifeste.publie.
  await binome.emettre("compteur/valeur", n);
}

/** @type {HTMLElement} */ (document.getElementById("plus")).onclick = () => regler(valeur() + pas);
/** @type {HTMLElement} */ (document.getElementById("moins")).onclick = () => regler(valeur() - pas);

// Une autre carte peut régler le compteur : manifeste.ecoute. Le premier appel
// rend la dernière valeur connue ; on ne republie pas, pour ne pas boucler.
binome.ecouter("compteur/regler", (n) => binome.etat.ecrire("valeur", n));
