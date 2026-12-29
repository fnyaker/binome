// Ce que partagent « Nouveau projet » et « Ajouter au projet » : la liste des
// modèles et les cases de leurs options (docs/modeles-de-projet.md § 5).

import { For, Show, createUniqueId } from "solid-js";

import { type ModeleProjet, type OptionProjet, ranger } from "../projets";
import Icone from "./Icone";

import "../projets.css";
import { tr } from "../langues/langue";

/** Les modèles, un seul choisi ; `vierge` : partir de rien, en tête. */
export function ListeProjets(props: { modeles: ModeleProjet[]; choisi: string; vierge?: boolean; onChoisir: (id: string) => void }) {
  const nom = createUniqueId();
  const Un = (p: { id: string; titre: string; detail: string }) => (
    <label class="projet-modele">
      <input type="radio" name={nom} value={p.id} checked={props.choisi === p.id} onChange={() => props.onChoisir(p.id)} aria-describedby={`${nom}-${p.id}`} />
      <span class="projet-modele-nom">{p.titre}</span>
      <span class="projet-modele-detail" id={`${nom}-${p.id}`}>
        {p.detail}
      </span>
    </label>
  );
  return (
    <div class="projet-modeles" role="radiogroup" aria-label={tr("Modèle de projet")}>
      <Show when={props.vierge}>
        <Un id="" titre={tr("Projet vierge")} detail={tr("Un canevas vide.")} />
      </Show>
      <For each={ranger(props.modeles)}>
        {(g) => (
          <>
            <p class="etiquette">{g.titre}</p>
            <For each={g.modeles}>{(m) => <Un id={m.id} titre={m.nom} detail={m.description} />}</For>
          </>
        )}
      </For>
    </div>
  );
}

/** Les options d'un modèle, chacune avec ses sous-options. Une option que le
 * projet a déjà (`posees`) se voit, et ne se repose qu'en le demandant. */
export function CasesOptions(props: {
  options: OptionProjet[];
  choisies: string[];
  posees?: string[];
  onBasculer: (chemin: string) => void;
}) {
  const Une = (p: { chemin: string; option: OptionProjet }) => {
    const id = createUniqueId();
    const posee = () => !!props.posees?.includes(p.chemin);
    const Case = (c: { libelle: string; nom?: string }) => (
      <label class="projet-case">
        <input
          type="checkbox"
          aria-label={c.nom}
          aria-describedby={id}
          checked={props.choisies.includes(p.chemin)}
          onChange={() => props.onBasculer(p.chemin)}
        />
        {c.libelle}
      </label>
    );
    return (
      <>
        <Show when={posee()} fallback={<Case libelle={p.option.nom} />}>
          <p class="projet-case projet-posee">
            <Icone nom="coche" />
            {p.option.nom}
            <span class="chip">{tr("déjà dans le projet")}</span>
          </p>
        </Show>
        <div class="projet-option-detail" id={id}>
          <Show when={p.option.description}>
            <p>{p.option.description}</p>
          </Show>
          <For each={p.option.agents}>
            {(a) => (
              <p>
                <Icone nom="agent" taille={14} />
                {tr("Ajoute l'agent {a}", { a })}
              </p>
            )}
          </For>
          <For each={p.option.flux}>
            {(f) => (
              <p>
                <Icone nom="flux" taille={14} />
                {tr("Ajoute le flux {f}", { f })}
              </p>
            )}
          </For>
          <For each={p.option.reglages}>
            {(r) => (
              <p>
                <Icone nom="reglages" taille={14} />
                {r}
              </p>
            )}
          </For>
        </div>
        <Show when={posee()}>
          <div class="projet-encore">
            <Case libelle={tr("Poser de nouveau")} nom={tr("Poser de nouveau {nom}", { nom: p.option.nom })} />
          </div>
        </Show>
      </>
    );
  };
  return (
    <ul class="projet-options" role="list">
      <For each={props.options} fallback={<li class="muted">{tr("Ce modèle n'a pas d'option.")}</li>}>
        {(o) => (
          <li>
            <Une chemin={o.id} option={o} />
            <Show when={o.options.length > 0}>
              <div role="group" aria-label={tr("Sous-options de {nom}", { nom: o.nom })}>
                <ul role="list">
                  <For each={o.options}>
                    {(s) => (
                      <li>
                        <Une chemin={`${o.id}/${s.id}`} option={s} />
                      </li>
                    )}
                  </For>
                </ul>
              </div>
            </Show>
          </li>
        )}
      </For>
    </ul>
  );
}
