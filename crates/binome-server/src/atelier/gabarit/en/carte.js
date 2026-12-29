// @ts-check
/// <reference path="./binome.d.ts" />

// The settings of the card (modele.json, “parametres”): the card reloads when
// they change.
const pas = Number(binome.parametres.lire("pas")) || 1;
const sortie = /** @type {HTMLElement} */ (document.getElementById("valeur"));

// The state is kept in the project, seen by everyone and by the agents.
const valeur = () => Number(binome.etat.lire("valeur") ?? 0);
const montrer = () => (sortie.textContent = String(valeur()));
binome.etat.surChangement(montrer);
montrer();

/** @param {number} n */
async function regler(n) {
  await binome.etat.ecrire("valeur", n);
  // Tells the other cards: the topic is declared in manifeste.publie.
  await binome.emettre("compteur/valeur", n);
}

/** @type {HTMLElement} */ (document.getElementById("plus")).onclick = () => regler(valeur() + pas);
/** @type {HTMLElement} */ (document.getElementById("moins")).onclick = () => regler(valeur() - pas);

// Another card can set the counter: manifeste.ecoute. The first call returns
// the last known value; it is not published again, so as not to loop.
binome.ecouter("compteur/regler", (n) => binome.etat.ecrire("valeur", n));
