import { For, Show, createResource, createSignal } from "solid-js";

import { Accord, ProjectAgent, api } from "../api";
import { errorText } from "../dossiers";
import { quoiAccord } from "../permissions";
import { ilYA } from "../quand";
import { Confirmer } from "./Champs";
import { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Les accords donnés « la première fois » et retenus depuis : ceux de
 * l'agent, ou tous. Oubliés, ils se redemandent (docs/securite.md § 2). */
export default function AccordsRetenus(props: { projet: string; agent: ProjectAgent | null }) {
  const [lus, { mutate }] = createResource(() => props.projet, api.accords);
  const [erreur, setErreur] = createSignal<string | null>(null);
  // Lire une ressource en échec relance son erreur.
  const accords = () => ((lus.error ? undefined : lus()) ?? []).filter((a) => !props.agent || a.agentId === props.agent.id);
  const oublier = async (lesquels: Parameters<typeof api.oublierAccords>[1]) => {
    try {
      mutate(await api.oublierAccords(props.projet, lesquels));
      setErreur(null);
    } catch (e) {
      setErreur(errorText(e));
    }
  };
  const de = (a: Accord) => a.agentName ?? tr("Agent retiré");
  return (
    <Groupe
      nu
      titre={tr("Accords retenus")}
      aide={tr("Donnés « la première fois », ils valent depuis sans demander. Oublié, un accord se redemande.")}
      action={
        <Show when={accords().length > 1}>
          <Confirmer nom={tr("Tout oublier")} confirme={tr("Oublier ces accords")} onOui={() => void oublier({ agent: props.agent?.id })} />
        </Show>
      }
    >
        <Show when={lus.error || erreur()}>
          <p class="error small" role="alert">
            {erreur() ?? errorText(lus.error)}
          </p>
        </Show>
        <ul class="liste-reglages">
          <For each={accords()} fallback={<li class="liste-vide">{lus.loading ? tr("Chargement…") : tr("Aucun accord retenu.")}</li>}>
            {(a) => (
              <li>
                <div class="element-texte">
                  <span class="element-nom">{quoiAccord(a)}</span>
                  <span class="small muted">
                    {de(a)}, {ilYA(a.at, Date.now())}
                  </span>
                </div>
                <div class="element-actions">
                  <button
                    class="petit discret"
                    aria-label={tr("Oublier : {quoiAccord} ({de})", { quoiAccord: quoiAccord(a), de: de(a) })}
                    onClick={() => void oublier({ agent: a.agentId, kind: a.kind, domain: a.domain })}
                  >{tr("Oublier")}</button>
                </div>
              </li>
            )}
          </For>
        </ul>
    </Groupe>
  );
}
