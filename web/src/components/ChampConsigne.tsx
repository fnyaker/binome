import { Show, createResource } from "solid-js";

import { api } from "../api";
import { MAX_CONSIGNE, consigneAGarder, texteConsigne } from "../consigne";
import type { Lien } from "./Ligne";

export const AIDE_CONSIGNE =
  "Donnée à chaque agent au début de sa session, et redite dès le message suivant si elle change. {humain} y devient ton nom.";

/** Au niveau d'un projet ou d'un agent (docs/methodes.md § 5). */
export const AIDE_AJOUT =
  "S'ajoute à la consigne de l'application, et pour un agent à celle du projet aussi ; en cas de désaccord, la plus proche de l'agent l'emporte. {humain} y devient ton nom.";

/** Ce qu'un projet ou un agent ajoute à la consigne de l'application. */
export function ChampAjout(props: Lien & { label?: string; valeur: string; onChange: (ajout: string) => void }) {
  return (
    <div class="champ-consigne">
      <textarea
        id={props.id}
        aria-describedby={props["aria-describedby"]}
        aria-label={props.label}
        rows={6}
        maxLength={MAX_CONSIGNE}
        placeholder="Rien d'ajouté."
        value={props.valeur}
        onChange={(e) => props.onChange(e.currentTarget.value.trim())}
      />
    </div>
  );
}

/** Le texte qui dit aux agents comment travailler : celui de Binome tant que
 * personne ne l'a récrit. */
export default function ChampConsigne(
  props: Lien & { label?: string; valeur: string; onChange: (consigne: string) => void },
) {
  const [deBinome] = createResource(api.consigneAgents);
  return (
    <Show when={deBinome.error} fallback={
      <Show when={deBinome()}>
        {(texte) => (
          <div class="champ-consigne">
            <textarea
              id={props.id}
              aria-describedby={props["aria-describedby"]}
              aria-label={props.label}
              rows={12}
              maxLength={MAX_CONSIGNE}
              value={texteConsigne(props.valeur, texte())}
              onChange={(e) => {
                const garder = consigneAGarder(e.currentTarget.value, texte());
                // Vidé : la consigne de Binome revient aussitôt dans le champ.
                e.currentTarget.value = texteConsigne(garder, texte());
                props.onChange(garder);
              }}
            />
            <div class="champ-consigne-pied">
              <span class="small muted">{props.valeur ? "Texte modifié" : "Texte fourni par Binome"}</span>
              <Show when={props.valeur}>
                <button class="petit" onClick={() => props.onChange("")}>
                  Revenir au texte de Binome
                </button>
              </Show>
            </div>
          </div>
        )}
      </Show>
    }>
      <p class="error small" role="alert">La consigne de Binome n'a pas pu être lue.</p>
    </Show>
  );
}
