import { For, Show, createResource, createSignal } from "solid-js";

import { ProjectAgent, SecretView, api } from "../api";
import { errorText } from "../dossiers";
import { MASQUE, agentsDuSecret, basculerAgent, nomSecretErreur, valeurSecretErreur } from "../reseau";

/** Rubrique « Secrets » : jetons et clés donnés aux agents en variables
 * d'environnement. La valeur va au trousseau du système et ne revient
 * jamais à l'interface ; seuls les noms restent dans les réglages. Sans
 * `projet` : ceux de l'application, pour tous les agents ; sinon ceux du
 * projet, chacun pour tous ses agents ou certains (voir docs/securite.md). */
export default function SecretsSection(props: { projet?: { id: string; agents: ProjectAgent[] } }) {
  const [vue, { mutate }] = createResource(() => api.secrets(props.projet?.id));
  const [nom, setNom] = createSignal("");
  const [valeur, setValeur] = createSignal("");
  const [erreur, setErreur] = createSignal<string | null>(null);
  const roster = () => props.projet?.agents.filter((a) => !a.spawnedBy) ?? [];
  const liste = (): SecretView[] => (props.projet ? vue()?.project : vue()?.app) ?? [];
  const herites = () => (props.projet ? (vue()?.app ?? []) : []);

  const envoyer = async (corps: () => Promise<{ app: SecretView[]; project: SecretView[] }>) => {
    try {
      mutate(await corps());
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
    const ok = await envoyer(() =>
      api.putSecret({ project: props.projet?.id, name: n, value: valeur(), agents: props.projet ? existant?.agents : undefined }),
    );
    if (ok) {
      setNom("");
      setValeur("");
    }
  };
  const agents = (s: SecretView, id: string) =>
    envoyer(() => api.putSecret({ project: props.projet!.id, name: s.name, agents: basculerAgent(s.agents, id, roster()) ?? null }));

  return (
    <section class="secrets">
      <h3>Secrets</h3>
      <p class="muted small">
        Jetons et clés d'API donnés aux agents en variables d'environnement. La valeur est rangée dans le trousseau
        du système ; elle n'est jamais montrée, ni aux agents dans leurs consignes, ni dans le fil ou le journal, où
        elle est masquée.
        {props.projet
          ? " Un secret du projet remplace celui de l'application de même nom ; sans valeur, il reprend la sienne."
          : " Ceux de l'application vont à tous les agents de tous les projets."}
      </p>
      <table class="agents-table secrets-table">
        <thead>
          <tr>
            <th>Nom</th>
            <th>Valeur</th>
            <Show when={props.projet}>
              <th>Agents</th>
            </Show>
            <th />
          </tr>
        </thead>
        <tbody>
          <For
            each={liste()}
            fallback={
              <tr>
                <td colSpan={4} class="muted small">
                  Aucun secret.
                </td>
              </tr>
            }
          >
            {(s) => (
              <tr data-secret={s.name}>
                <td class="mono">{s.name}</td>
                <td class="mono">
                  {s.hasValue ? MASQUE : <span class="muted small">celle de l'application</span>}
                </td>
                <Show when={props.projet}>
                  <td>
                    <div class="small muted">{agentsDuSecret(s.agents, roster())}</div>
                    <For each={roster()}>
                      {(a) => (
                        <label class="small">
                          <input
                            type="checkbox"
                            aria-label={`${a.name} reçoit ${s.name}`}
                            checked={s.agents === undefined || s.agents.includes(a.id)}
                            onChange={() => agents(s, a.id)}
                          />{" "}
                          {a.name}
                        </label>
                      )}
                    </For>
                  </td>
                </Show>
                <td class="row-actions">
                  <button
                    class="icon"
                    title={`Supprimer le secret ${s.name}`}
                    onClick={() => envoyer(() => api.deleteSecret({ project: props.projet?.id, name: s.name }))}
                  >
                    ×
                  </button>
                </td>
              </tr>
            )}
          </For>
        </tbody>
      </table>
      <Show when={herites().length > 0}>
        <p class="muted small">De l'application : {herites().map((s) => s.name).join(", ")}.</p>
      </Show>
      <form class="inline-form" onSubmit={ajouter}>
        <input class="mono" aria-label="Nom du secret" placeholder="JETON_GITHUB" value={nom()} onInput={(e) => setNom(e.currentTarget.value)} />
        <input
          type="password"
          autocomplete="off"
          aria-label="Valeur du secret"
          placeholder="valeur"
          value={valeur()}
          onInput={(e) => setValeur(e.currentTarget.value)}
        />
        <button type="submit" disabled={nom().trim() === ""}>
          Enregistrer le secret
        </button>
      </form>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
    </section>
  );
}
