import { For, Index, Show, createEffect, createSignal, on, onCleanup } from "solid-js";
import { Portal } from "solid-js/web";

import { api } from "../api";
import { type EtatServices, type Execution, direPort, direService, enCours } from "../apercu";
import { errorText } from "../dossiers";
import Modal from "./Modal";
import { tr } from "../langues/langue";

/** L'état des services se relit à ce rythme tant qu'ils tournent. */
const RELECTURE_MS = 2000;

/** Les services du projet (docs/services.md) : ce que Binome lancera ou ce
 * qu'il refuse, puis l'état, l'adresse et le journal de chacun, et leurs
 * données d'essai. */
export default function ApercuServices(props: {
  projet: string;
  recette: string;
  execution: Execution | undefined;
  lectureSeule: boolean;
  /** Efface les données d'essai, une fois l'humain d'accord ; absente pendant
   * qu'elles s'effacent. */
  onEffacer: (() => void) | undefined;
}) {
  const [etat, setEtat] = createSignal<EtatServices | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [suivi, setSuivi] = createSignal<string | null>(null);
  const [journal, setJournal] = createSignal("");
  const [aEffacer, setAEffacer] = createSignal(false);

  const relire = async () => {
    try {
      setEtat(await api.recettes.services(props.projet, props.recette));
      const nom = suivi();
      if (nom) {
        const texte = await api.recettes.journalService(props.projet, props.recette, nom);
        if (suivi() === nom) setJournal(texte);
      }
      setErreur(null);
    } catch (e) {
      setErreur(errorText(e));
    }
  };
  createEffect(
    on([() => props.recette, () => props.execution?.id, () => props.execution?.etat, suivi], () => {
      void relire();
      if (!enCours(props.execution)) return;
      const t = setInterval(() => void relire(), RELECTURE_MS);
      onCleanup(() => clearInterval(t));
    }),
  );

  return (
    <section class="apercu-services" aria-label={tr("Services du projet")}>
      <Show when={erreur()}>
        <p class="carte-erreurs small" role="alert">{erreur()}</p>
      </Show>
      <Show when={etat()?.refus}>
        <p class="apercu-refus small" role="alert">{etat()!.refus}</p>
      </Show>
      <ul role="list">
        {/* Par rang : relus toutes les deux secondes, les services gardent leurs
            lignes, donc le clic en cours et le focus. */}
        <Index each={etat()?.services}>
          {(s) => (
            <li>
              <strong>{s().nom}</strong>
              <span class="carte-marque" classList={{ [direService(s()).ton]: !!direService(s()).ton }} title={s().detail || undefined}>
                {direService(s()).mot}
              </span>
              <span class="muted small apercu-commande" title={s().image ?? undefined}>
                {s().fabrique ? tr("Fabriqué ici") : s().image}
              </span>
              <span class="small apercu-ports">
                <For each={s().ports}>
                  {(p) => (
                    <Show when={p.pc} fallback={<span class="muted">{direPort(p)}</span>}>
                      <span class="mono" title={tr("Vers le port {conteneur} du service, depuis ce PC seulement", { conteneur: p.conteneur })}>{direPort(p)}</span>
                    </Show>
                  )}
                </For>
              </span>
              <button
                class="small"
                aria-label={tr("Journal du service {nom}", { nom: s().nom })}
                aria-expanded={suivi() === s().nom ? "true" : "false"}
                onClick={() => {
                  setJournal("");
                  setSuivi(suivi() === s().nom ? null : s().nom);
                }}
              >{tr("Journal")}</button>
            </li>
          )}
        </Index>
      </ul>
      <Show when={suivi()}>
        <pre class="apercu-journal mono small" tabindex="0" aria-label={tr("Journal du service {suivi}", { suivi: suivi() })}>{journal() || tr("Rien d'écrit.")}</pre>
      </Show>
      <Show when={etat()?.detail && !etat()!.services.length}>
        <p class="apercu-detail small">{etat()!.detail}</p>
      </Show>
      <Show when={etat()?.donnees && !etat()!.refus && !props.lectureSeule}>
        <div class="apercu-gestes">
          <button class="small" disabled={!props.onEffacer} onClick={() => setAEffacer(true)}>{tr("Effacer les données d'essai")}</button>
        </div>
      </Show>
      <Show when={aEffacer()}>
        <EffacerDonnees
          services
          onAnnuler={() => setAEffacer(false)}
          onEffacer={() => {
            setAEffacer(false);
            props.onEffacer?.();
          }}
        />
      </Show>
    </section>
  );
}

/** Une remise à zéro ne se fait qu'après ce oui. */
export function EffacerDonnees(props: { services: boolean; onAnnuler: () => void; onEffacer: () => void }) {
  return (
    <Portal>
      <Modal
        title={tr("Effacer les données d'essai ?")}
        onClose={props.onAnnuler}
        pied={
          <>
            <button autofocus onClick={props.onAnnuler}>{tr("Annuler")}</button>
            <button class="danger" onClick={props.onEffacer}>{tr("Effacer")}</button>
          </>
        }
      >
        <p class="doc-suppression">
          <Show
            when={props.services}
            fallback={tr("La recette « donnees » du projet s'exécute, puis l'application repart. Ce qu'elle efface ne revient pas.")}
          >{tr("Les volumes de ces services sont effacés, sans retour possible. Les services repartent, puis la recette « donnees » les remplit si le projet en a une. Les fichiers du projet ne changent pas.")}</Show>
        </p>
      </Modal>
    </Portal>
  );
}
