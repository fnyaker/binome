// « Essayer cette étape » : elle seule s'exécute, avec des valeurs d'exemple.

import { For, Show, createResource, createSignal } from "solid-js";

import { api } from "../../api";
import { type Fiche, type Noeud, exemple, sources } from "../../flux/modele";
import { type Recit, direDuree, direEtape, enCours, enTexte, questions } from "../../flux/recits";
import type { ProjectSync } from "../../sync";
import { Champ } from "../Ligne";
import QuestionFlux from "./Question";
import { tr } from "../../langues/langue";

export default function EssaiEtape(props: { sync: ProjectSync; flux: Fiche; noeud: Noeud }) {
  const projet = props.sync.projectId;
  const [valeurs, setValeurs] = createSignal<Record<string, string>>({});
  const [execution, setExecution] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const vif = (): Recit | undefined => props.sync.flux().find((r) => r.id === execution());
  // Les annonces du moteur ne portent pas les valeurs : on les lit à la fin.
  const [fini] = createResource(
    () => vif() && !enCours(vif()!) && execution(),
    (e) => api.flux.recit(projet, e).catch((x: Error) => (setErreur(x.message), undefined)),
  );
  const recit = () => (fini()?.id === execution() ? fini() : vif());
  const etape = () => recit()?.etapes[props.noeud.id];
  const demandees = () => sources(props.flux, props.noeud);
  const essayer = async () => {
    setErreur(null);
    const cles = demandees().map((s) => s.cle);
    const donnees = Object.fromEntries(Object.entries(valeurs()).filter(([c]) => cles.includes(c)));
    try {
      setExecution((await api.flux.essayer(projet, props.flux.id, props.noeud.id, exemple(donnees))).execution);
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  const arreter = () => api.flux.arreter(projet, execution()!).catch((e: Error) => setErreur(e.message));
  return (
    <details class="flux-plus">
      <summary>{tr("Essayer cette étape")}</summary>
      <p class="muted small">{tr("Elle s'exécute pour de vrai, sans les autres.")}</p>
      <For each={demandees()}>
        {(s) => (
          <Champ nom={s.libelle}>
            {(l) => (
              <textarea {...l} rows={2} value={valeurs()[s.cle] ?? ""} onInput={(e) => setValeurs({ ...valeurs(), [s.cle]: e.currentTarget.value })} />
            )}
          </Champ>
        )}
      </For>
      <Show
        when={recit() && enCours(recit()!)}
        fallback={
          <button class="petit" onClick={essayer}>{tr("Essayer")}</button>
        }
      >
        <button class="petit" onClick={arreter}>{tr("Arrêter")}</button>
      </Show>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
      <For each={questions(props.sync.flux()).filter((q) => q.execution === execution())}>{(q) => <QuestionFlux sync={props.sync} question={q} />}</For>
      <Show when={etape()}>
        {(e) => (
          <div class="flux-essai" role="status">
            <span class="small">
              {direEtape(e())}
              <Show when={e().passages.at(-1)?.duree !== undefined}>{" "}{tr("en {direDuree}", { direDuree: direDuree(e().passages.at(-1)!.duree!) })}</Show>
            </span>
            <Show when={e().passages.at(-1)?.erreur}>{(t) => <pre class="flux-valeur error">{t()}</pre>}</Show>
            <Show when={enTexte(e().passages.at(-1)?.sortie)}>{(t) => <pre class="flux-valeur">{t()}</pre>}</Show>
          </div>
        )}
      </Show>
    </details>
  );
}
