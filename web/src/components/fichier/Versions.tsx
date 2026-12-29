// Le menu « Versions » d'un fichier (docs/fichier.md § 2) : qui l'a changé et
// quand ; en toucher une la montre à la place du disque.

import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";

import { type Version, auteurDe, parJour, recentes } from "../../code";
import { type CodeApi, PAGE_VERSIONS } from "../../codeApi";
import { type RangVersion, rangees } from "../../fichier";
import { liaisonDe } from "../../liaisonCode";
import type { ProjectSync } from "../../sync";
import { Bilan } from "../CodeDiff";
import { Echec } from "../CodeDifference";
import MenuBouton from "../MenuBouton";
import { region, tr } from "../../langues/langue";

const heure = (iso: string) => new Date(iso).toLocaleTimeString(region(), { hour: "2-digit", minute: "2-digit" });

/** Qui l'a changé, et s'il l'a créé ou supprimé. */
function auteurEtGenre(r: RangVersion): string {
  const auteur = auteurDe(r.version.auteur);
  if (r.changement.genre === "supprime") return tr("{auteur}, supprimé", { auteur });
  return r.changement.genre === "cree" ? tr("{auteur}, créé", { auteur }) : auteur;
}

export interface PropsVersions {
  sync: ProjectSync;
  code: CodeApi;
  chemin: string;
  montree: RangVersion | null;
  onChoisir: (r: RangVersion) => void;
}

export default function Versions(props: PropsVersions) {
  return (
    <MenuBouton icone="historique" libelle={tr("Versions")} taille={16}>
      {(fermer) => <Liste {...props} onChoisir={(r) => (fermer(), props.onChoisir(r))} />}
    </MenuBouton>
  );
}

function Liste(props: PropsVersions) {
  const [versions, setVersions] = createSignal<Version[] | null>(null);
  const [fini, setFini] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const lire = async () => {
    setErreur(null);
    try {
      const l = await props.code.versions({ chemin: props.chemin });
      const suite = recentes(l, versions() ?? []);
      if (suite.length === l.length) setFini(l.length < PAGE_VERSIONS);
      setVersions(suite);
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  onMount(lire);
  onCleanup(props.sync.surCode((e) => e.versions && void lire()));
  const plusAnciennes = async () => {
    const connues = versions()!;
    setOccupe(true);
    setErreur(null);
    try {
      const l = await props.code.versions({ chemin: props.chemin, avant: connues.at(-1)!.id });
      setVersions([...connues, ...l]);
      setFini(l.length < PAGE_VERSIONS);
    } catch (e) {
      setErreur((e as Error).message);
    }
    setOccupe(false);
  };
  const jours = createMemo(() =>
    parJour(rangees(versions() ?? [], props.chemin, fini()).map((r) => ({ ...r, quand: r.version.quand })), Date.now()),
  );
  const montree = (r: RangVersion) => props.montree?.version.id === r.version.id && props.montree.cote === r.cote;
  return (
    <div class="fichier-versions">
      <Show when={erreur()}>{(e) => <Echec texte={e()} onReessayer={() => void lire()} />}</Show>
      <Show when={versions()} fallback={<Show when={!erreur()}><p class="code-attente">{tr("Chargement…")}</p></Show>}>
        <For
          each={jours()}
          fallback={
            <p class="code-attente small">
              {liaisonDe(props.sync).sansHistorique()
                ? tr("Binome ne garde pas les versions de ce projet. Donne-leur de la place dans les réglages, à « Versions des fichiers ».")
                : tr("Aucune version gardée : ce fichier n'a pas changé depuis que Binome le suit.")}
            </p>
          }
        >
          {(j) => (
            <>
              <h4 class="etiquette">{j.jour}</h4>
              <For each={j.versions}>
                {(r) => (
                  <button
                    class="code-ligne"
                    classList={{ actif: montree(r) }}
                    aria-current={montree(r) ? "true" : undefined}
                    disabled={!r.garde}
                    title={r.garde ? r.version.titre || undefined : tr("Trop gros pour être gardé")}
                    onClick={() => props.onChoisir(r)}
                  >
                    <Show
                      when={!r.origine}
                      fallback={<span class="code-nom">{tr("Avant le premier changement connu")}</span>}
                    >
                      <time class="mono" datetime={r.version.quand}>
                        {heure(r.version.quand)}
                      </time>
                      <span class="code-nom">
                        {auteurEtGenre(r)}
                      </span>
                      <Show when={r.garde} fallback={<span class="code-mention">{tr("sans contenu")}</span>}>
                        <Bilan plus={r.changement.plus} moins={r.changement.moins} />
                      </Show>
                    </Show>
                  </button>
                )}
              </For>
            </>
          )}
        </For>
        <Show when={!fini() && versions()!.length > 0}>
          <button class="court code-suite" disabled={occupe()} onClick={plusAnciennes}>{tr("Plus anciennes")}</button>
        </Show>
      </Show>
    </div>
  );
}
