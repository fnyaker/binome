// Les commandes d'un fichier, sous son nom : segments, zoom, recherche.

import { For, type JSX, Show } from "solid-js";
import { Portal } from "solid-js/web";

import { nomDe } from "../../code";
import Icone, { type NomIcone } from "../Icone";
import type { ContexteFichier } from "./contexte";
import { tr } from "../../langues/langue";

/** Les commandes d'une vue : elles se rangent dans la barre de la carte. */
export function BarreOutils(props: { f: ContexteFichier; children: JSX.Element }) {
  return <Show when={props.f.barre()}>{(m) => <Portal mount={m()}>{props.children}</Portal>}</Show>;
}

/** Range le fichier, ou la version montrée, dans les téléchargements. */
export function telecharger(f: Pick<ContexteFichier, "api" | "chemin" | "source">) {
  const a = document.createElement("a");
  a.href = f.api.telechargement(f.chemin, f.source());
  a.download = nomDe(f.chemin);
  a.click();
}

export function Telecharger(props: { f: ContexteFichier }) {
  return (
    <button class="court" onClick={() => telecharger(props.f)}>
      <Icone nom="telecharger" taille={14} />
      {tr("Télécharger")}
    </button>
  );
}

export function Bouton(props: { nom: NomIcone; libelle: string; touche?: string; actif?: boolean; disabled?: boolean; onClick: () => void }) {
  return (
    <button
      class="icon"
      aria-label={props.libelle}
      title={props.touche ? `${props.libelle} (${props.touche})` : props.libelle}
      aria-pressed={props.actif}
      disabled={props.disabled}
      onClick={() => props.onClick()}
    >
      <Icone nom={props.nom} taille={16} />
    </button>
  );
}

export function Segments<T extends string>(props: {
  libelle: string;
  valeur: T;
  options: { id: T; libelle: string; titre?: string }[];
  onChange: (v: T) => void;
}) {
  return (
    <span class="segments" role="group" aria-label={props.libelle}>
      <For each={props.options}>
        {(o) => (
          <button class="court" title={o.titre} aria-pressed={props.valeur === o.id} onClick={() => props.onChange(o.id)}>
            {o.libelle}
          </button>
        )}
      </For>
    </span>
  );
}

/** Moins, le taux, plus, et les ajustements. */
export function CommandesZoom(props: {
  echelle: number;
  zoom: number | "page" | "largeur" | undefined;
  onCran: (sens: 1 | -1) => void;
  onZoom: (z: number | "page" | "largeur") => void;
}) {
  return (
    <span class="fichier-zoom" role="group" aria-label={tr("Zoom")}>
      <Bouton nom="moins" libelle={tr("Zoom arrière")} touche="-" onClick={() => props.onCran(-1)} />
      <button class="fichier-taux mono" aria-label={tr("Taille réelle")} title={tr("Taille réelle (1)")} onClick={() => props.onZoom(1)}>
        {Math.round(props.echelle * 100)} %
      </button>
      <Bouton nom="plus" libelle={tr("Zoom avant")} touche="+" onClick={() => props.onCran(1)} />
      <Bouton nom="largeur" libelle={tr("Ajuster à la largeur")} actif={props.zoom === "largeur"} onClick={() => props.onZoom("largeur")} />
      <Bouton nom="plein" libelle={tr("Voir en entier")} touche="0" actif={(props.zoom ?? "page") === "page"} onClick={() => props.onZoom("page")} />
    </span>
  );
}

/** Les touches du zoom : + − 0 1, hors d'un champ. Rend vrai si elle a servi. */
export function toucheZoom(e: KeyboardEvent, onCran: (sens: 1 | -1) => void, onZoom: (z: number | "page") => void): boolean {
  if (e.ctrlKey || e.metaKey || e.altKey || (e.target as Element).matches?.("input, textarea, select")) return false;
  if (e.key === "+" || e.key === "=") onCran(1);
  else if (e.key === "-") onCran(-1);
  else if (e.key === "0") onZoom("page");
  else if (e.key === "1") onZoom(1);
  else return false;
  e.preventDefault();
  return true;
}

/** Rien à montrer : une icône, une phrase, de quoi continuer. */
export function Rien(props: { icone: NomIcone; titre?: string; children: JSX.Element }) {
  return (
    <div class="code-rien fichier-rien">
      <Icone nom={props.icone} taille={26} />
      <Show when={props.titre}>
        <strong>{props.titre}</strong>
      </Show>
      {props.children}
    </div>
  );
}
