// Rejouer une exécution (docs/flux.md § 6) : d'où repartir, et ce qui a le
// droit d'agir une seconde fois.

import { For, Show, createSignal } from "solid-js";

import { api } from "../../api";
import type { Flux } from "../../flux/modele";
import type { Recit } from "../../flux/recits";
import { departsPossibles, effetsJoues } from "../../flux/rejouer";
import { TetePanneau } from "./PanneauEtape";
import { Case } from "./reglages";
import { tr } from "../../langues/langue";

export default function Rejouer(props: {
  projet: string;
  /** L'exécution, avec ses valeurs. */
  recit: Recit;
  /** Le flux tel qu'il est maintenant. */
  flux: Flux;
  depuis: string | null;
  onLance: (execution: string) => void;
  onFermer: () => void;
}) {
  const [depuis, setDepuis] = createSignal(props.depuis);
  const [effets, setEffets] = createSignal(false);
  const [pas, setPas] = createSignal(false);
  const [envoi, setEnvoi] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const agissent = () => effetsJoues(props.flux, props.recit.etapes, depuis());
  const rejouer = async (e: Event) => {
    e.preventDefault();
    setEnvoi(true);
    setErreur(null);
    try {
      const voulu = { depuis: depuis() ?? undefined, effets: effets() && agissent().length > 0, pas: pas() };
      props.onLance((await api.flux.relancer(props.projet, props.recit.id, voulu)).execution);
    } catch (x) {
      setErreur((x as Error).message);
    } finally {
      setEnvoi(false);
    }
  };
  return (
    <aside class="flux-panneau" aria-label={tr("Rejouer")}>
      <TetePanneau titre={tr("Rejouer")} aide={tr("La même entrée, avec le flux tel qu'il est maintenant")} onFermer={props.onFermer} />
      <form class="flux-panneau-corps" onSubmit={rejouer}>
        <label class="flux-reglage">
          <span class="muted small">{tr("À partir de")}</span>
          <select value={depuis() ?? ""} onChange={(e) => setDepuis(e.currentTarget.value || null)}>
            <option value="">{tr("Du début")}</option>
            <For each={departsPossibles(props.flux, props.recit.etapes)}>{(n) => <option value={n.id}>{n.nom}</option>}</For>
          </select>
          <Show when={depuis()}>
            <span class="muted small">{tr("Ce qu'ont donné les étapes d'avant est gardé.")}</span>
          </Show>
        </label>
        <Show when={agissent().length > 0}>
          <Case
            nom={tr("Refaire aussi : {etapes}", { etapes: agissent().map((n) => n.nom).join(", ") })}
            aide={tr("Sinon, chacune rend ce qu'elle avait donné. Si elle devait agir sur autre chose, le flux s'arrête et te le demande.")}
            valeur={effets()}
            onChange={setEffets}
          />
        </Show>
        <Case nom={tr("Pas à pas")} aide={tr("Le flux attend avant chaque étape.")} valeur={pas()} onChange={setPas} />
        <Show when={erreur()}>
          <p class="error small" role="alert">
            {erreur()}
          </p>
        </Show>
        <button type="submit" class="petit primary" disabled={envoi()}>{tr("Rejouer")}</button>
      </form>
    </aside>
  );
}
