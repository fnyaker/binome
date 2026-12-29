import { For, Show, createSignal } from "solid-js";

import { lignesDe } from "../connaissances";
import { majuscule } from "../heritage";
import type { FamilleOutils } from "../api";
import { FAMILLES, basculerFamille } from "../permissions";
import { lireBorne } from "../nombre";
import { parseShortcut, shortcutFromEvent } from "../securite";
import type { Lien } from "./Ligne";
import { tr } from "../langues/langue";

/** Une liste déroulante. La valeur choisie reste montrée même quand elle n'est
 * pas (ou plus) proposée, par exemple un modèle retiré. */
export function Choix(
  props: Partial<Lien> & {
    label?: string;
    valeur: string;
    options: readonly { valeur: string; libelle: string }[];
    disabled?: boolean;
    /** Des noms à ne pas réécrire : sans capitale ajoutée. */
    brut?: boolean;
    onChange: (v: string) => void;
  },
) {
  const absente = () => !props.options.some((o) => o.valeur === props.valeur);
  return (
    <select
      id={props.id}
      aria-describedby={props["aria-describedby"]}
      aria-label={props.label}
      disabled={props.disabled}
      onChange={(e) => props.onChange(e.currentTarget.value)}
    >
      <Show when={absente()}>
        <option value={props.valeur} selected>{tr("{valeur} (introuvable)", { valeur: props.valeur })}</option>
      </Show>
      <For each={props.options}>
        {(o) => (
          <option value={o.valeur} selected={o.valeur === props.valeur}>
            {props.brut ? o.libelle : majuscule(o.libelle)}
          </option>
        )}
      </For>
    </select>
  );
}

/** Un nombre entre ses bornes, entier sauf `pas` décimal ; trop grand ou trop
 * petit, il est ramené à la borne, vidé, il revient à la valeur enregistrée. */
export function Nombre(
  props: Partial<Lien> & {
    label?: string;
    valeur: number;
    min: number;
    max?: number;
    pas?: number;
    disabled?: boolean;
    onChange: (n: number) => void;
  },
) {
  return (
    <input
      type="number"
      id={props.id}
      aria-describedby={props["aria-describedby"]}
      aria-label={props.label}
      min={props.min}
      max={props.max}
      step={props.pas ?? 1}
      disabled={props.disabled}
      value={props.valeur}
      onChange={(e) => {
        const n = lireBorne(e.currentTarget.value, props.min, props.max, props.pas);
        e.currentTarget.value = String(n ?? props.valeur);
        if (n !== null && n !== props.valeur) props.onChange(n);
      }}
    />
  );
}

/** Les familles d'outils de Binome : cochée, proposée aux agents. */
export function Familles(props: { label: string; retirees: string[]; onChange: (retirees: FamilleOutils[]) => void }) {
  return (
    <div class="listes-reseau" role="group" aria-label={props.label}>
      <For each={FAMILLES}>
        {(f) => (
          <label>
            <input
              type="checkbox"
              aria-label={`${props.label} : ${f.libelle}`}
              checked={!props.retirees.includes(f.valeur)}
              onChange={() => props.onChange(basculerFamille(props.retirees, f.valeur))}
            />
            {f.libelle}
          </label>
        )}
      </For>
    </div>
  );
}

/** Des motifs de fichiers ou de commandes, un par ligne ; c'est le moteur qui
 * les vérifie. */
export function Motifs(
  props: Partial<Lien> & { label?: string; valeur: string[]; exemple?: string; onChange: (motifs: string[]) => void },
) {
  return (
    <div class="domaines">
      <textarea
        class="mono"
        rows="3"
        id={props.id}
        aria-describedby={props["aria-describedby"]}
        aria-label={props.label}
        placeholder={props.exemple ?? "archives/**"}
        value={props.valeur.join("\n")}
        onChange={(e) => props.onChange(lignesDe(e.currentTarget.value))}
      />
    </div>
  );
}

/** Ce que dit l'aide d'un champ de motifs. */
export const AIDE_MOTIFS = tr("Un motif par ligne, depuis le dossier de travail : archives/**, **/*.log.");

/** Un raccourci : le champ prend la combinaison pressée. Tab et Échap gardent
 * leur rôle. */
export function Raccourci(props: Partial<Lien> & { label?: string; valeur: string; onChange: (combinaison: string) => void }) {
  return (
    <input
      class="mono"
      id={props.id}
      aria-describedby={props["aria-describedby"]}
      aria-label={props.label}
      readOnly
      value={props.valeur}
      onKeyDown={(e) => {
        if (e.key === "Tab" || e.key === "Escape") return;
        e.preventDefault();
        const combinaison = shortcutFromEvent(e);
        if (combinaison && parseShortcut(combinaison)) props.onChange(combinaison);
      }}
    />
  );
}

/** Ce que dit l'aide d'un champ de raccourci. */
export const AIDE_RACCOURCI = tr("Choisis le champ, puis presse les touches (avec Ctrl, Alt ou Meta).");

/** Un bouton qui demande une seconde fois : ce qu'il fait ne se rattrape pas.
 * Quitté, il oublie la première. */
export function Confirmer(props: {
  nom: string;
  /** Le nom à la seconde demande. */
  confirme: string;
  titre?: string;
  disabled?: boolean;
  onOui: () => void;
}) {
  const [demande, setDemande] = createSignal(false);
  return (
    <button
      type="button"
      class="petit"
      classList={{ danger: demande(), discret: !demande() }}
      title={props.titre}
      aria-label={props.titre && !demande() ? props.titre : undefined}
      disabled={props.disabled}
      onBlur={() => setDemande(false)}
      onClick={() => {
        if (!demande()) return setDemande(true);
        setDemande(false);
        props.onOui();
      }}
    >
      {demande() ? props.confirme : props.nom}
    </button>
  );
}
