import { For, Show, createResource, createSignal } from "solid-js";

import { ProjectAgent, SecretView, api } from "../api";
import { errorText } from "../dossiers";
import { MASQUE, agentsDuSecret, basculerAgent, nomSecretErreur, valeurSecretErreur } from "../reseau";
import { Confirmer } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Rubrique « Secrets » : jetons et clés donnés aux agents en variables
 * d'environnement. La valeur va au trousseau du système et ne revient
 * jamais à l'interface ; seuls les noms restent dans les réglages. Sans
 * `projet` : ceux de l'application, pour tous les agents ; sinon ceux du
 * projet, chacun pour tous ses agents ou certains (voir docs/securite.md). */
export default function SecretsSection(props: { projet?: { id: string; agents: ProjectAgent[] }; onChange?: () => void }) {
  const [vue, { mutate }] = createResource(() => api.secrets(props.projet?.id));
  const [nom, setNom] = createSignal("");
  const [valeur, setValeur] = createSignal("");
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [fait, setFait] = createSignal<string | null>(null);
  let champValeur!: HTMLInputElement;
  // Lire une ressource en échec relance son erreur.
  const lus = () => (vue.error ? undefined : vue());
  const roster = () => props.projet?.agents.filter((a) => !a.spawnedBy) ?? [];
  const liste = (): SecretView[] => (props.projet ? lus()?.project : lus()?.app) ?? [];
  const herites = () => (props.projet ? (lus()?.app ?? []).filter((a) => !liste().some((s) => s.name === a.name)) : []);

  const envoyer = async (corps: () => Promise<{ app: SecretView[]; project: SecretView[] }>) => {
    setFait(null);
    try {
      mutate(await corps());
      props.onChange?.();
      setErreur(null);
      return true;
    } catch (e) {
      setErreur(errorText(e));
      return false;
    }
  };
  const ajouter = async (e: Event) => {
    e.preventDefault();
    const n = nom().trim();
    const faute = nomSecretErreur(n) ?? valeurSecretErreur(valeur());
    if (faute) return setErreur(faute);
    const existant = liste().find((s) => s.name === n);
    if (valeur() === "" && !existant?.hasValue && !(props.projet && lus()?.app.some((s) => s.name === n)))
      return setErreur(tr("Donne aussi la valeur de {n}.", { n }));
    const ok = await envoyer(() =>
      api.putSecret({ project: props.projet?.id, name: n, value: valeur(), agents: props.projet ? existant?.agents : undefined }),
    );
    if (ok) {
      setFait(tr("{n} est enregistré : les agents l'ont à leur prochain message.", { n }));
      setNom("");
      setValeur("");
    }
  };
  const agents = (s: SecretView, id: string) =>
    envoyer(() => api.putSecret({ project: props.projet!.id, name: s.name, agents: basculerAgent(s.agents, id, roster()) ?? null }));

  const titre = () => (props.projet ? tr("Secrets du projet") : tr("Secrets de l'application"));

  return (
    <section class="secrets">
      <Groupe
        nu
        cle={titre()}
        aide={
          props.projet
            ? tr("Un secret du projet remplace celui de l'application de même nom ; sans valeur, il reprend la sienne.")
            : tr("Donnés à tous les agents, en variables d'environnement. La valeur va au trousseau du système et ne s'affiche plus.")
        }
      >
        <ul class="liste-reglages">
          <For each={liste()} fallback={
              <Show when={herites().length === 0}>
                <li class="liste-vide">{vue.loading ? tr("Chargement…") : tr("Aucun secret.")}</li>
              </Show>
            }>
            {(s) => (
              <li data-secret={s.name}>
                <div class="element-texte">
                  <span class="element-nom mono">{s.name}</span>
                  <Show when={s.hasValue} fallback={<span class="ligne-aide">{tr("Valeur de l'application")}</span>}>
                    <span class="mono muted small">{MASQUE}</span>
                  </Show>
                </div>
                <div class="element-actions">
                  <button
                    class="petit discret"
                    aria-label={tr("Remplacer la valeur de {name}", { name: s.name })}
                    onClick={() => {
                      setNom(s.name);
                      champValeur.focus();
                    }}
                  >{tr("Remplacer")}</button>
                  <Confirmer
                    nom={tr("Supprimer")}
                    titre={tr("Supprimer le secret {name}", { name: s.name })}
                    confirme={tr("Supprimer pour de bon")}
                    onOui={() => envoyer(() => api.deleteSecret({ project: props.projet?.id, name: s.name }))}
                  />
                </div>
                <Show when={props.projet && roster().length > 0}>
                  <div class="element-cases" role="group" aria-label={tr("Agents qui reçoivent {name}", { name: s.name })}>
                    <span class="ligne-aide">{tr("Reçu par {agentsDuSecret}", { agentsDuSecret: agentsDuSecret(s.agents, roster()) })}</span>
                    <For each={roster()}>
                      {(a) => (
                        <label>
                          <input
                            type="checkbox"
                            aria-label={tr("{name} reçoit {name2}", { name: a.name, name2: s.name })}
                            checked={s.agents === undefined || s.agents.includes(a.id)}
                            onChange={() => agents(s, a.id)}
                          />
                          {a.name}
                        </label>
                      )}
                    </For>
                  </div>
                </Show>
              </li>
            )}
          </For>
          <For each={herites()}>
            {(s) => (
              <li class="herite">
                <span class="element-texte element-nom mono">{s.name}</span>
                <span class="etat-herite">{tr("Hérité de l'application")}</span>
              </li>
            )}
          </For>
        </ul>
      </Groupe>
      <Groupe titre={tr("Ajouter ou remplacer un secret")}>
        <form onSubmit={ajouter}>
          <Ligne nom={tr("Nom")} cle={tr("Nom du secret")}>
            {(l) => (
              <input
                {...l}
                class="mono"
                autocomplete="off"
                spellcheck={false}
                aria-label={tr("Nom du secret")}
                placeholder={tr("JETON_GITHUB")}
                value={nom()}
                onInput={(e) => setNom(e.currentTarget.value)}
              />
            )}
          </Ligne>
          <Ligne nom={tr("Valeur")} cle={tr("Valeur du secret")}>
            {(l) => (
              <input
                {...l}
                ref={champValeur}
                type="password"
                autocomplete="new-password"
                aria-label={tr("Valeur du secret")}
                value={valeur()}
                onInput={(e) => setValeur(e.currentTarget.value)}
              />
            )}
          </Ligne>
          <div class="groupe-pied">
            <Show when={fait()}>
              <p class="small" role="status">
                {fait()}
              </p>
            </Show>
            <Show when={erreur() ?? (vue.error && errorText(vue.error))}>
              {(t) => (
                <p class="error small" role="alert">
                  {t()}
                </p>
              )}
            </Show>
            <button type="submit" class="primaire" disabled={nom().trim() === ""}>{tr("Enregistrer le secret")}</button>
          </div>
        </form>
      </Groupe>
    </section>
  );
}
