import { For, Show, createEffect, createSignal, on } from "solid-js";

import { NetworkCatalog } from "../api";
import { basculer, domainesDe, groupesDe, lireDomaines } from "../reseau";
import type { Lien } from "./Ligne";
import { tr } from "../langues/langue";

/** Les listes toutes faites à cocher, par groupe. `harness` : celui de
 * l'agent, pour montrer les domaines de son fournisseur. */
export function ListesReseau(props: {
  label: string;
  catalogue: NetworkCatalog | undefined;
  harness?: string;
  value: string[];
  onChange: (listes: string[]) => void;
}) {
  return (
    <Show when={props.catalogue} fallback={<span class="muted small">{tr("Chargement…")}</span>}>
      {(c) => (
        <div class="listes-reseau" role="group" aria-label={props.label}>
          <For each={groupesDe(c(), props.harness)}>
            {(g) => (
              <fieldset>
                <legend>{g.groupe}</legend>
                <For each={g.listes}>
                  {(l) => (
                    <label title={l.domains.join(", ")}>
                      <input
                        type="checkbox"
                        aria-label={`${props.label} : ${l.name}`}
                        checked={props.value.includes(l.id)}
                        onChange={() => props.onChange(basculer(props.value, l.id))}
                      />
                      {l.name}
                    </label>
                  )}
                </For>
              </fieldset>
            )}
          </For>
        </div>
      )}
    </Show>
  );
}

/** Des domaines perso, un par ligne ; un domaine mal écrit est signalé et
 * rien n'est enregistré. */
export function DomainesField(props: Partial<Lien> & { label: string; value: string[]; onChange: (d: string[]) => void }) {
  const [texte, setTexte] = createSignal(domainesDe(props.value));
  const [erreur, setErreur] = createSignal<string | null>(null);
  // Valeur changée ailleurs (Hériter, autre onglet) : le champ la reprend.
  createEffect(on(() => props.value, (v) => setTexte(domainesDe(v)), { defer: true }));
  return (
    <div class="domaines">
      <textarea
        class="mono"
        rows="3"
        id={props.id}
        aria-describedby={props["aria-describedby"]}
        aria-invalid={erreur() !== null}
        aria-label={props.label}
        placeholder={tr("exemple.fr")}
        value={texte()}
        onInput={(e) => setTexte(e.currentTarget.value)}
        onChange={(e) => {
          const { domaines, erreur } = lireDomaines(e.currentTarget.value);
          setErreur(erreur);
          if (!erreur) props.onChange(domaines);
        }}
      />
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
    </div>
  );
}
