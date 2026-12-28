// « Envoyer à l'agent » : l'image du croquis et ses formes en mots, dans le fil.

import { For, Show, createSignal, onMount } from "solid-js";

import { imagesApi, sessionToken } from "../../api";
import { champGarde } from "../../brouillons";
import { FIL } from "../../chat";
import type { AgentNomme } from "../../notifier";
import type { ProjectSync } from "../../sync";
import type { Image } from "../imagesNavigateur";

/** Les formes en mots : le moteur les dit, pour l'interface comme pour l'outil
 * `lire_carte`. */
async function enMots(projet: string, carte: string): Promise<string> {
  const r = await fetch(`/api/projects/${encodeURIComponent(projet)}/cartes/${encodeURIComponent(carte)}/croquis`, {
    headers: { "x-binome-token": sessionToken() },
  });
  if (!r.ok) throw new Error((await r.text()) || `Erreur ${r.status}`);
  return ((await r.json()) as { texte: string }).texte;
}

export function Envoyer(props: {
  sync: ProjectSync;
  id: string;
  titre: string;
  agents: AgentNomme[];
  image: (maxOctets: number) => Promise<Image>;
  onFermer: () => void;
  onEnvoye: (agent: AgentNomme) => void;
  onEchec: (e: unknown) => void;
}) {
  const { sync } = props;
  const [mot, setMot] = champGarde(`croquis.${sync.projectId}.${props.id}`);
  const [vers, setVers] = createSignal(props.agents[0].id);
  const [envoi, setEnvoi] = createSignal(false);
  const agent = () => props.agents.find((a) => a.id === vers()) ?? props.agents[0];
  const aveugle = () => sync.chat().images[agent().id] === false;
  const envoyer = async () => {
    setEnvoi(true);
    const a = agent();
    try {
      const texte = await enMots(sync.projectId, props.id);
      const images = [];
      if (!aveugle()) {
        const { blob, nom } = await props.image((await imagesApi.reglages(sync.projectId)).maxMb * 1024 * 1024);
        images.push(await imagesApi.ajouter(sync.projectId, blob, nom));
      }
      const contexte = {
        id: props.id,
        kind: "code" as const,
        title: `Croquis « ${props.titre} »`,
        text: `${texte}\n(Carte ${props.id} : dessiner_croquis y dessine.)`,
      };
      if (!sync.say(`@${a.name} ${mot().trim() || "Regarde ce croquis."}`, FIL, [contexte], images))
        throw new Error("Pas envoyé : la connexion est coupée.");
      setMot("");
      props.onEnvoye(a);
    } catch (e) {
      props.onEchec(e);
    }
    setEnvoi(false);
  };
  let champ!: HTMLInputElement;
  onMount(() => champ.focus({ preventScroll: true }));
  return (
    <form
      class="code-saisie croquis-envoi"
      aria-label="Envoyer le croquis"
      onSubmit={(e) => (e.preventDefault(), void envoyer())}
      on:keydown={(e: KeyboardEvent) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        e.stopPropagation();
        props.onFermer();
      }}
    >
      <label>
        Ton message
        <input ref={champ} type="text" placeholder="Regarde ce croquis." value={mot()} onInput={(e) => setMot(e.currentTarget.value)} />
      </label>
      <Show when={props.agents.length > 1}>
        <label class="croquis-agent">
          À qui
          <select aria-label="À qui" value={agent().id} onChange={(e) => setVers(e.currentTarget.value)}>
            <For each={props.agents}>{(a) => <option value={a.id}>{a.name}</option>}</For>
          </select>
        </label>
      </Show>
      <button class="court" type="button" onClick={props.onFermer}>
        Annuler
      </button>
      <button class="court primary" type="submit" disabled={envoi()}>
        {envoi() ? "Envoi…" : `Envoyer à ${agent().name}`}
      </button>
      <p class="small muted croquis-joint">
        {aveugle()
          ? `${agent().name} ne lit pas les images : ce croquis lui arrive en mots, forme par forme.`
          : "L'image du croquis et la liste de ses formes sont jointes."}
      </p>
    </form>
  );
}
