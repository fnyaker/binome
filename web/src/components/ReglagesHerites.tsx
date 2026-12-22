import { For, Match, Show, Switch, createSignal } from "solid-js";

import { Limit, LocalServer, NetworkCatalog, Overrides, ProjectAgent, Settings } from "../api";
import { condenseurs } from "../conversation";
import { Cle, Reglage, afficher, ecrire, etat, reglagesDe } from "../heritage";
import ChampContexte from "./ChampContexte";
import LimitField from "./LimitField";
import { DomainesField, ListesReseau } from "./Reseau";

/** Rubrique « Réglages hérités » des réglages du projet : pour le projet ou un
 * de ses agents, chaque réglage avec sa source (hérité ou remplacé) et un
 * bouton « Hériter » (voir docs/securite.md). */
export default function ReglagesHerites(props: {
  settings: Settings;
  projet: Overrides;
  agents: ProjectAgent[];
  onProjet: (o: Overrides) => void;
  onAgent: (a: ProjectAgent) => void;
  /** Les listes toutes faites du réseau. */
  catalogue?: NetworkCatalog;
  /** Les modèles de transcription proposés pour la voix (`GET /api/voix`). */
  modeles?: { valeur: string; libelle: string }[];
  /** Les serveurs de modèles locaux, pour le condenseur. */
  serveurs?: LocalServer[];
}) {
  // "" : le projet ; sinon l'id d'un agent.
  const [niveau, setNiveau] = createSignal("");
  const agent = () => props.agents.find((a) => a.id === niveau()) ?? null;
  const nom = () => agent()?.name ?? "Projet";
  const reglages = () => reglagesDe(agent() ? "agent" : "projet");
  const changer = (cle: Cle, valeur: string | number | boolean | string[] | undefined) => {
    const a = agent();
    if (a) props.onAgent(ecrire(a, cle, valeur));
    else props.onProjet(ecrire(props.projet, cle, valeur));
  };

  const Controle = (p: { r: Reglage }) => {
    const e = () => etat(props.settings, props.projet, agent(), p.r.cle);
    const label = () => `${p.r.libelle} (${nom()})`;
    return (
      <Switch>
        <Match when={p.r.sorte === "choix"}>
          <select aria-label={label()} value={String(e().valeur)} onChange={(ev) => changer(p.r.cle, ev.currentTarget.value)}>
            <For each={p.r.choix}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
          </select>
        </Match>
        <Match when={p.r.sorte === "modele"}>
          <select aria-label={label()} value={String(e().valeur)} onChange={(ev) => changer(p.r.cle, ev.currentTarget.value)}>
            <option value="auto">{afficher(p.r.cle, "auto")}</option>
            <For each={props.modeles ?? []}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
          </select>
        </Match>
        <Match when={p.r.sorte === "condenseur"}>
          <select aria-label={label()} value={String(e().valeur)} onChange={(ev) => changer(p.r.cle, ev.currentTarget.value)}>
            <option value="">{afficher(p.r.cle, "")}</option>
            <For each={condenseurs(props.serveurs ?? [], String(e().valeur))}>{(c) => <option value={c.valeur}>{c.libelle}</option>}</For>
          </select>
        </Match>
        <Match when={p.r.sorte === "case"}>
          <input
            type="checkbox"
            aria-label={label()}
            checked={e().valeur === true}
            onChange={(ev) => changer(p.r.cle, ev.currentTarget.checked)}
          />
        </Match>
        <Match when={p.r.sorte === "nombre"}>
          <input
            type="number"
            min={p.r.min}
            step="1"
            aria-label={label()}
            value={e().valeur as number}
            onChange={(ev) => {
              const v = ev.currentTarget.valueAsNumber;
              if (Number.isFinite(v)) changer(p.r.cle, Math.max(p.r.min ?? 0, Math.floor(v)));
            }}
          />
        </Match>
        <Match when={p.r.sorte === "limite"}>
          <LimitField
            label={label()}
            value={e().valeur as Limit}
            min={p.r.min ?? 1}
            auto={afficher(p.r.cle, "auto")}
            onChange={(l) => changer(p.r.cle, l)}
          />
        </Match>
        <Match when={p.r.sorte === "listes"}>
          <ListesReseau
            label={label()}
            catalogue={props.catalogue}
            harness={agent()?.harness}
            value={e().valeur as string[]}
            onChange={(l) => changer(p.r.cle, l)}
          />
        </Match>
        <Match when={p.r.sorte === "facultatif"}>
          <ChampContexte
            label={label()}
            cle={p.r.cle as "contextMax" | "compactAt"}
            value={e().remplace ? (e().valeur as number) : null}
            placeholder={afficher(p.r.cle, e().valeur)}
            onChange={(v) => changer(p.r.cle, v ?? undefined)}
          />
        </Match>
        <Match when={p.r.sorte === "texte"}>
          {/* Vide : le projet hérite de l'application. Le moteur vérifie la valeur. */}
          <input
            type="text"
            aria-label={label()}
            value={String(e().valeur)}
            onChange={(ev) => changer(p.r.cle, ev.currentTarget.value.trim() || undefined)}
          />
        </Match>
        <Match when={p.r.sorte === "domaines"}>
          <DomainesField label={label()} value={e().valeur as string[]} onChange={(d) => changer(p.r.cle, d)} />
        </Match>
      </Switch>
    );
  };

  return (
    <section class="reglages-herites">
      <h3>Réglages hérités</h3>
      <p class="muted small">
        Chaque réglage vient des Réglages de l'application ; le projet peut le remplacer, et chaque agent peut
        remplacer celui du projet.
      </p>
      <label class="field">
        Niveau
        <select aria-label="Niveau des réglages" value={niveau()} onChange={(e) => setNiveau(e.currentTarget.value)}>
          <option value="">Projet</option>
          <For each={props.agents}>{(a) => <option value={a.id}>Agent {a.name}</option>}</For>
        </select>
      </label>
      <table class="agents-table reglages-table">
        <tbody>
          <For each={reglages()}>
            {(r) => {
              const e = () => etat(props.settings, props.projet, agent(), r.cle);
              return (
                <tr data-cle={r.cle} data-remplace={e().remplace}>
                  <td>{r.libelle}</td>
                  <td>
                    <Controle r={r} />
                  </td>
                  <td>
                    <span class="chip" classList={{ ready: e().remplace }}>
                      {e().libelle}
                    </span>
                  </td>
                  <td class="row-actions">
                    <Show when={e().remplace}>
                      <button class="link small" aria-label={`Hériter : ${r.libelle} (${nom()})`} onClick={() => changer(r.cle, undefined)}>
                        Hériter
                      </button>
                    </Show>
                  </td>
                </tr>
              );
            }}
          </For>
        </tbody>
      </table>
    </section>
  );
}
