// Les harness qu'on peut installer, un par un ou plusieurs d'un coup, et où en
// est chaque installation (docs/harness-serveur.md § 4).

import { For, Match, Show, Switch, createEffect, createSignal, untrack } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";
import { type Catalogue, type HarnessConnu, aInstaller, direInstallation, provenance, repliee } from "../harness";
import { Groupe } from "./Ligne";
import "../harness.css";
import { tr } from "../langues/langue";

export default function HarnessInstaller(props: {
  catalogue: Catalogue;
  /** Les harness que la détection a trouvés : ils ont déjà leur fiche. */
  vus: string[];
  relire: () => Promise<unknown>;
}) {
  const [choisis, setChoisis] = createSignal<string[]>([]);
  const [erreurs, setErreurs] = createSignal<Record<string, string>>({});
  // L'ouvrir ou le replier à la main l'emporte.
  const [deplie, setDeplie] = createSignal<boolean | null>(null);
  const liste = () => aInstaller(props.catalogue, props.vus);
  // Ouverte d'office pendant une installation, elle ne se referme pas à la fin.
  createEffect(() => {
    if (untrack(deplie) === null && liste().some((h) => h.installation)) setDeplie(true);
  });
  const un = (id: string) => liste().find((h) => h.id === id);
  const libre = (h: HarnessConnu | undefined) => !!h && !h.installation && !h.installe;
  const coches = () => choisis().filter((id) => libre(un(id)));

  const faire = async (id: string, geste: (id: string) => Promise<void>) => {
    try {
      await geste(id);
      setErreurs(({ [id]: _, ...autres }) => autres);
    } catch (e) {
      setErreurs((avant) => ({ ...avant, [id]: errorText(e) }));
    }
  };
  /** Le moteur les prend l'un après l'autre, dans cet ordre. */
  const installer = async (ids: string[]) => {
    for (const id of ids) await faire(id, api.harness.installer);
    setChoisis((avant) => avant.filter((id) => !ids.includes(id)));
    await props.relire();
  };
  const annuler = async (id: string) => {
    await faire(id, api.harness.annuler);
    await props.relire();
  };

  const Rang = (rang: { id: string }) => {
    // Sur ses dernières nouvelles tant que sa ligne est là.
    const h = () => un(rang.id)!;
    const cocher = (oui: boolean) => setChoisis((avant) => [...avant.filter((id) => id !== rang.id), ...(oui ? [rang.id] : [])]);
    return (
      <li data-installer={rang.id}>
        <label class="installer-nom">
          <input
            type="checkbox"
            aria-label={tr("Choisir {nom}", { nom: h().nom })}
            disabled={!libre(h())}
            checked={choisis().includes(rang.id)}
            onChange={(e) => cocher(e.currentTarget.checked)}
          />
          <span class="element-texte">
            <span class="element-nom">{h().nom}</span>
            <span class="small muted">
              {h().editeur}, {provenance(h())}
            </span>
          </span>
        </label>
        <div class="element-actions">
          <Switch
            fallback={
              <button class="petit" aria-label={tr("Installer {nom}", { nom: h().nom })} onClick={() => void installer([rang.id])}>
                {h().echec && !h().echec!.annulee ? tr("Réessayer") : tr("Installer")}
              </button>
            }
          >
            <Match when={h().installation}>
              <button class="petit" aria-label={tr("Annuler l'installation de {nom}", { nom: h().nom })} onClick={() => void annuler(rang.id)}>{tr("Annuler")}</button>
            </Match>
            <Match when={h().installe}>
              <span class="small muted" role="status">{tr("Installé, détection en cours…")}</span>
            </Match>
          </Switch>
        </div>
        <Show when={h().avis}>
          <div class="installer-suivi">
            <p class="small">{h().avis}</p>
          </div>
        </Show>
        <Show when={h().installation}>
          {(i) => (
            <div class="installer-suivi">
              <div class="installer-barre" classList={{ attend: !i().commencee }} />
              <p class="small" classList={{ mono: i().lignes.length > 0 }} role="status">
                {direInstallation(i())}
              </p>
            </div>
          )}
        </Show>
        <Show when={h().echec}>
          {(e) => (
            <div class="installer-suivi">
              <p class="small" classList={{ error: !e().annulee }} role="status">
                {e().quoi}
              </p>
              <Show when={!e().annulee}>
                <p class="small">{e().remede}</p>
                <Show when={e().lignes.length > 0}>
                  <details>
                    <summary class="small">{tr("Ce qu'a dit l'installeur")}</summary>
                    <pre class="installer-sortie" tabindex="0">
                      {e().lignes.join("\n")}
                    </pre>
                  </details>
                </Show>
              </Show>
            </div>
          )}
        </Show>
        <Show when={erreurs()[rang.id]}>
          <p class="error small installer-suivi" role="alert">
            {erreurs()[rang.id]}
          </p>
        </Show>
      </li>
    );
  };

  return (
    <Groupe
      nu
      titre={tr("Installer un harness")}
      aide={
        props.catalogue.refus ? undefined : tr("Dans le compte où tourne Binome, sans droits d'administrateur. L'installation continue si tu fermes cette page.")
      }
    >
      <Show
        when={!props.catalogue.refus}
        fallback={
          <p class="liste-vide" role="note">
            {props.catalogue.refus}
          </p>
        }
      >
        <Show when={liste().length > 0} fallback={<p class="liste-vide">{tr("Tous les harness que Binome connaît sont installés.")}</p>}>
          <details
            class="installer"
            open={deplie() ?? !repliee(liste(), props.vus)}
            onToggle={(e) => {
              const ouvert = e.currentTarget.open;
              if (ouvert !== (deplie() ?? !repliee(liste(), props.vus))) setDeplie(ouvert);
            }}
          >
            <summary>
              {tr("À installer")} <span class="mono small muted">{liste().length}</span>
            </summary>
            <ul class="liste-reglages">
              <For each={liste().map((h) => h.id)}>{(id) => <Rang id={id} />}</For>
            </ul>
            <div class="groupe-pied">
              <p class="small muted">{tr("En cocher plusieurs : ils s'installent l'un après l'autre.")}</p>
              <button class="primary petit" disabled={coches().length === 0} onClick={() => void installer(coches())}>
                {coches().length > 1 ? tr("Installer les {n} choisis", { n: coches().length }) : tr("Installer le choix")}
              </button>
            </div>
          </details>
        </Show>
      </Show>
    </Groupe>
  );
}
