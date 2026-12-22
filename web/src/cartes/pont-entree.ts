// Entrée de `/pont.js`, servi par l'origine des cartes et chargé par chaque
// page de carte avant son code (docs/cartes.md § 4).

import { type Binome, type Init, installerPont } from "./pont-carte";

declare global {
  interface Window {
    __binome?: Init;
    binome?: Binome;
  }
}

// Stryker disable all : ces deux lignes ne tournent que dans la page d'une carte, couverte par le test navigateur (e2e/cartes.spec.ts).
const init = window.__binome;
if (init) window.binome = installerPont(init, { fenetre: window, parent: window.parent }).binome;
