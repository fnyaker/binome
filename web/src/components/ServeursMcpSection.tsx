import { For, Show, createSignal } from "solid-js";

import type { ProjectAgent, ServeurMcp } from "../api";
import { type Saisie, ajouter, lireConfiguration, recoit, resume, saisieDe, saisieVide, serveurDe } from "../serveursMcp";

const GENRES: Record<ServeurMcp["kind"], string> = {
  command: "Commande",
  http: "Adresse HTTP",
  sse: "Adresse HTTP (ancien protocole SSE)",
};

/** Rubrique « Serveurs MCP » des réglages et des réglages du projet : des
 * outils en plus pour les agents, par exemple un logiciel de CAO (voir
 * docs/serveurs-mcp.md). `onChange` reçoit la nouvelle liste (et le renommage
 * éventuel) et rend l'erreur du moteur, ou `null`. */
export default function ServeursMcpSection(props: {
  serveurs: ServeurMcp[];
  /** Vu d'un projet : ses agents, et les serveurs des réglages. */
  projet?: { agents: ProjectAgent[]; herites: ServeurMcp[]; onAgent: (id: string, s: ServeurMcp) => void };
  onChange: (liste: ServeurMcp[], renomme?: { de: string; vers: string }) => Promise<string | null>;
}) {
  const [saisie, setSaisie] = createSignal<Saisie | null>(null);
  // Le serveur modifié ; aucun : un ajout.
  const [modifie, setModifie] = createSignal<string | null>(null);
  const [collage, setCollage] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  // Ajouté à un projet, un serveur sert d'abord à ses agents ; dans les
  // réglages, l'humain choisit s'il va à tous les projets.
  const office = () => props.projet !== undefined;
  const roster = () => props.projet?.agents.filter((a) => !a.spawnedBy) ?? [];
  const fermer = () => {
    setSaisie(null);
    setModifie(null);
    setCollage(null);
    setErreur(null);
  };
  const ouvrir = (s: Saisie, nom: string | null) => {
    fermer();
    setSaisie(s);
    setModifie(nom);
  };
  const changer = (c: Partial<Saisie>) => setSaisie({ ...saisie()!, ...c });
  const envoyer = async (liste: ServeurMcp[], renomme?: { de: string; vers: string }) => {
    const faute = await props.onChange(liste, renomme);
    if (faute === null) fermer();
    else setErreur(faute);
  };
  const valider = (e: Event) => {
    e.preventDefault();
    const s = serveurDe(saisie()!);
    if (typeof s === "string") return setErreur(s);
    const ancien = modifie();
    if (ancien === null) {
      if (props.serveurs.some((x) => x.name.toLowerCase() === s.name.toLowerCase()))
        return setErreur(`un serveur s'appelle déjà « ${s.name} »`);
      return envoyer([...props.serveurs, s]);
    }
    const liste = props.serveurs.map((x) => (x.name === ancien ? s : x));
    return envoyer(liste, s.name === ancien ? undefined : { de: ancien, vers: s.name });
  };
  const importer = (e: Event) => {
    e.preventDefault();
    const lus = lireConfiguration(collage()!, office());
    if (typeof lus === "string") return setErreur(lus);
    return envoyer(ajouter(props.serveurs, lus));
  };

  const ligne = (s: ServeurMcp, herite: boolean) => (
    <tr data-serveur={s.name}>
      <td class="mono">{s.name}</td>
      <td class="mono small">{resume(s)}</td>
      <td>
        <Show
          when={props.projet}
          fallback={
            <input
              type="checkbox"
              aria-label={`${s.name} à tous les agents`}
              checked={s.everyone}
              onChange={() => envoyer(props.serveurs.map((x) => (x.name === s.name ? { ...x, everyone: !x.everyone } : x)))}
            />
          }
        >
          <For each={roster()}>
            {(a) => (
              <label class="small">
                <input
                  type="checkbox"
                  aria-label={`${a.name} reçoit ${s.name}`}
                  checked={recoit(a, s)}
                  onChange={() => props.projet!.onAgent(a.id, s)}
                />{" "}
                {a.name}
              </label>
            )}
          </For>
        </Show>
      </td>
      <td class="row-actions">
        <Show when={!herite} fallback={<span class="chip">hérité des réglages</span>}>
          <button class="link small" aria-label={`Modifier ${s.name}`} onClick={() => ouvrir(saisieDe(s), s.name)}>
            Modifier
          </button>
          <button
            class="icon"
            title={`Retirer ${s.name}`}
            onClick={() => envoyer(props.serveurs.filter((x) => x.name !== s.name))}
          >
            ×
          </button>
        </Show>
      </td>
    </tr>
  );
  const vide = () => props.serveurs.length === 0 && (props.projet?.herites.length ?? 0) === 0;

  return (
    <section class="serveurs-mcp">
      <h3>Serveurs MCP</h3>
      <p class="muted small">
        Des outils en plus pour les agents, par exemple pour piloter un logiciel de CAO. Une commande est lancée là où
        tourne l'agent, dans son conteneur ou sur le PC.
        {props.projet
          ? " Coche les agents qui les reçoivent."
          : " Proposés à tous les projets ; un serveur non coché attend d'être choisi dans les réglages d'un projet."}
      </p>
      <table class="agents-table serveurs-table">
        <thead>
          <tr>
            <th>Nom</th>
            <th>Commande ou adresse</th>
            <th>{props.projet ? "Agents" : "À tous les agents"}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          <For each={props.projet?.herites ?? []}>{(s) => ligne(s, true)}</For>
          <For each={props.serveurs}>{(s) => ligne(s, false)}</For>
          <Show when={vide()}>
            <tr>
              <td colSpan={4} class="muted small">
                Aucun serveur ajouté.
              </td>
            </tr>
          </Show>
        </tbody>
      </table>
      <Show when={saisie()}>
        {(s) => (
          <form class="serveur-saisie" aria-label="Serveur MCP" onSubmit={valider}>
            <label>
              <span>Nom</span>
              <input class="mono" placeholder="freecad" value={s().name} onInput={(e) => changer({ name: e.currentTarget.value })} />
            </label>
            <label>
              <span>Se joint par</span>
              <select
                value={s().kind}
                onChange={(e) => changer({ kind: e.currentTarget.value as ServeurMcp["kind"] })}
              >
                <For each={Object.entries(GENRES)}>{([k, titre]) => <option value={k}>{titre}</option>}</For>
              </select>
            </label>
            <label>
              <span>{s().kind === "command" ? "Commande" : "Adresse"}</span>
              <input
                class="mono"
                placeholder={s().kind === "command" ? "uvx freecad-mcp" : "http://localhost:9876/mcp"}
                value={s().cible}
                onInput={(e) => changer({ cible: e.currentTarget.value })}
              />
            </label>
            <label>
              <span>{s().kind === "command" ? "Variables" : "En-têtes"}</span>
              <textarea
                class="mono"
                rows={2}
                placeholder={s().kind === "command" ? "CLE=${secret:MA_CLE}" : "Authorization: Bearer ${secret:MA_CLE}"}
                value={s().variables}
                onInput={(e) => changer({ variables: e.currentTarget.value })}
              />
            </label>
            <p class="muted small">
              Une par ligne. {"${secret:NOM}"} prend la valeur d'un secret : une clé écrite ici resterait en clair dans
              les réglages.
            </p>
            <label>
              <span>Ports du PC</span>
              <input
                class="mono"
                placeholder="9875"
                value={s().ports}
                onInput={(e) => changer({ ports: e.currentTarget.value })}
              />
            </label>
            <p class="muted small">
              Ceux que le serveur doit joindre sur ce PC, par exemple celui du logiciel piloté. Utile seulement dans un
              conteneur au réseau filtré ; le port d'une adresse locale est ouvert d'office.
            </p>
            <label class="serveur-office">
              <input type="checkbox" checked={s().everyone} onChange={(e) => changer({ everyone: e.currentTarget.checked })} />
              Donner à tous les agents
            </label>
            <div class="inline-form">
              <button type="submit">Enregistrer le serveur</button>
              <button type="button" onClick={fermer}>
                Annuler
              </button>
            </div>
          </form>
        )}
      </Show>
      <Show when={collage() !== null}>
        <form class="serveur-saisie" aria-label="Configuration MCP" onSubmit={importer}>
          <label>
            <span>Configuration</span>
            <textarea
              class="mono"
              rows={6}
              placeholder={'{ "mcpServers": { "freecad": { "command": "uvx", "args": ["freecad-mcp"] } } }'}
              value={collage()!}
              onInput={(e) => setCollage(e.currentTarget.value)}
            />
          </label>
          <div class="inline-form">
            <button type="submit">Ajouter ces serveurs</button>
            <button type="button" onClick={fermer}>
              Annuler
            </button>
          </div>
        </form>
      </Show>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
      <Show when={saisie() === null && collage() === null}>
        <div class="inline-form">
          <button onClick={() => ouvrir(saisieVide(office()), null)}>Ajouter un serveur</button>
          <button
            onClick={() => {
              fermer();
              setCollage("");
            }}
          >
            Coller une configuration
          </button>
        </div>
      </Show>
    </section>
  );
}
