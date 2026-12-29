// La barre de la carte Croquis : l'outil, la couleur, l'épaisseur.

import { For, onMount } from "solid-js";

import { COULEURS, encreDe } from "../../croquis";
import type { NomIcone } from "../Icone";
import { Bouton } from "../fichier/Outils";
import type { Croquis, Outil } from "./contexte";
import { tr } from "../../langues/langue";

export const OUTILS: { id: Outil; icone: NomIcone; nom: string; touche: string }[] = [
  { id: "choisir", icone: "curseur", nom: tr("Choisir"), touche: "C" },
  { id: "stylo", icone: "crayon", nom: tr("Stylo"), touche: "S" },
  { id: "gomme", icone: "gomme", nom: tr("Gomme"), touche: "G" },
  { id: "fleche", icone: "fleche", nom: tr("Flèche"), touche: "F" },
  { id: "rectangle", icone: "rectangle", nom: tr("Rectangle"), touche: "R" },
  { id: "texte", icone: "texte", nom: tr("Texte"), touche: "T" },
];

/** Une barre d'outils : un seul arrêt de Tab, puis les flèches. */
function parLesFleches(barre: HTMLElement) {
  const boutons = () => [...barre.querySelectorAll("button")];
  const arreter = (b: HTMLButtonElement) => {
    for (const autre of boutons()) autre.tabIndex = autre === b ? 0 : -1;
  };
  onMount(() => arreter(boutons().find((b) => b.getAttribute("aria-pressed") === "true") ?? boutons()[0]));
  barre.addEventListener("focusin", (e) => arreter(e.target as HTMLButtonElement));
  barre.addEventListener("keydown", (e) => {
    const l = boutons();
    const i = l.indexOf(e.target as HTMLButtonElement);
    const vers = { ArrowRight: i + 1, ArrowLeft: i - 1 + l.length, Home: 0, End: l.length - 1 }[e.key];
    if (vers === undefined || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    l[vers % l.length].focus();
  });
}

export function Outils(props: { c: Croquis }) {
  const { c } = props;
  const couleur = () => c.choisi()?.couleur ?? c.style().couleur;
  const epais = () => c.choisi()?.epais ?? c.style().epais;
  return (
    <div class="croquis-outils" role="toolbar" aria-label={tr("Dessiner")} ref={parLesFleches}>
      <span class="croquis-groupe" role="group" aria-label={tr("Outil")}>
        <For each={OUTILS}>
          {(o) => <Bouton nom={o.icone} libelle={o.nom} touche={o.touche} actif={c.outil() === o.id} onClick={() => c.setOutil(o.id)} />}
        </For>
      </span>
      <span class="croquis-groupe" role="group" aria-label={tr("Couleur")}>
        <For each={COULEURS}>
          {(o) => (
            <button class="icon croquis-couleur" aria-label={o.nom} title={o.nom} aria-pressed={couleur() === o.id} onClick={() => c.setStyle({ couleur: o.id })}>
              <span style={{ background: encreDe(o.id) }} />
            </button>
          )}
        </For>
      </span>
      <span class="croquis-groupe" role="group" aria-label={tr("Épaisseur")}>
        <For each={[false, true]}>
          {(gros) => (
            <button
              class="icon croquis-epaisseur"
              aria-label={gros ? tr("Épais") : tr("Fin")}
              title={gros ? tr("Épais") : tr("Fin")}
              aria-pressed={epais() === gros}
              onClick={() => c.setStyle({ epais: gros })}
            >
              <span classList={{ gros }} />
            </button>
          )}
        </For>
      </span>
    </div>
  );
}
