// Le modèle de la recherche par le sens : l'installer, suivre son
// téléchargement, le retirer. Dans la carte Connaissances et dans les Réglages.

import { Show, createResource, createSignal } from "solid-js";

import { api } from "../api";
import { modeleSens } from "../connaissances";
import { errorText } from "../dossiers";
import { applyProgress } from "../voix";
import Modeles, { suivreProgression } from "./Modeles";
import { tr } from "../langues/langue";

export default function ModeleSens() {
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [etat, { mutate, refetch }] = createResource(() => api.voix());
  const lu = () => (etat.error ? undefined : etat.latest);
  suivreProgression((p) => {
    const st = lu();
    if (st) mutate({ ...st, models: applyProgress(st.models, p) });
    // Prêt ou effacé, il ne se retire ou ne s'installe plus pareil.
    if (p.state !== "downloading") void refetch();
  });
  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    await f().catch((e) => setErreur(errorText(e)));
    await refetch();
  };
  const modele = () => modeleSens(lu()?.models ?? []);
  const probleme = () => erreur() ?? (etat.error ? errorText(etat.error) : null);
  return (
    <>
      <Show when={probleme()}>
        {(e) => (
          <p class="error small" role="alert">
            {e()}
          </p>
        )}
      </Show>
      <Show when={modele()} fallback={<Show when={lu()}><p class="muted small">{tr("Ce Binome n'a pas de modèle de sens : la recherche se fait par mots.")}</p></Show>}>
        {(m) => <Modeles models={[m()]} onInstall={(id) => agir(() => api.installModel(id))} onRemove={(id) => agir(() => api.removeModel(id))} />}
      </Show>
    </>
  );
}
