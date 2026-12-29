import { Show, createSignal } from "solid-js";

import { api } from "../../api";
import { type Fiche, entreeDe } from "../../flux/modele";
import { Case } from "./reglages";
import Formulaire, { type Valeurs, completer } from "./Formulaire";
import { tr } from "../../langues/langue";

/** Ce qu'un flux demande avant de partir. */
export default function Lancement(props: { projet: string; flux: Fiche; onLance: (execution: string) => void }) {
  const [valeurs, setValeurs] = createSignal<Valeurs>({});
  const [pas, setPas] = createSignal(false);
  const [envoi, setEnvoi] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const lancer = async (e: Event) => {
    e.preventDefault();
    setEnvoi(true);
    setErreur(null);
    try {
      props.onLance((await api.flux.lancer(props.projet, props.flux.id, completer(entreeDe(props.flux), valeurs()), pas())).execution);
    } catch (x) {
      setErreur((x as Error).message);
    } finally {
      setEnvoi(false);
    }
  };
  return (
    <form class="flux-formulaire" aria-label={tr("Lancer {nom}", { nom: props.flux.nom })} onSubmit={lancer}>
      <Formulaire champs={entreeDe(props.flux)} valeurs={valeurs()} onChange={(nom, v) => setValeurs({ ...valeurs(), [nom]: v })} />
      <Case nom={tr("Pas à pas")} aide={tr("Le flux attend avant chaque étape.")} valeur={pas()} onChange={setPas} />
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
      <button type="submit" class="petit primary" disabled={envoi()}>{tr("Lancer")}</button>
    </form>
  );
}
