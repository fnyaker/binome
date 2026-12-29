// La liste des méthodes : le filtre, ce qui est à relire en tête, puis chaque
// source ; en bas, comment elles se retrouvent (docs/methodes.md § 6).

import { For, Show, createMemo, createSignal } from "solid-js";

import { liaisonDe } from "../../liaisonCode";
import { type EtatMethodes, type Methode, NEUVE, SOURCES, cleDe, groupes, marques, phraseSens, phraseUsage, phraseVersion } from "../../methodes";
import type { ProjectSync } from "../../sync";
import Icone from "../Icone";
import ModeleSens from "../ModeleSens";
import { Rien } from "../fichier/Outils";
import { tr, trn } from "../../langues/langue";

export function Marques(props: { m: Methode }) {
  return <For each={marques(props.m)}>{(x) => <span class="meth-marque" data-ton={x.ton}>{x.texte}</span>}</For>;
}

export default function Liste(props: {
  sync: ProjectSync;
  etat: EtatMethodes;
  q: string;
  onQ: (q: string) => void;
  onOuvrir: (cle: string) => void;
  onRemettre: (m: Pick<Methode, "source" | "nom">, version: string) => void;
}) {
  const [retirees, setRetirees] = createSignal(false);
  const [installer, setInstaller] = createSignal(false);
  const seule = () => props.sync.readOnly();
  const vus = createMemo(() => groupes(props.etat.methodes, props.q));
  const Nouvelle = () => (
    <Show when={!seule()}>
      <button class="court" onClick={() => props.onOuvrir(NEUVE)}>
        <Icone nom="plus" taille={14} />
        {tr("Nouvelle méthode")}
      </button>
    </Show>
  );
  return (
    <>
      <Show when={!props.etat.actif}>
        <p class="code-avis attention">
          <span>{tr("Les agents de ce projet ne reçoivent pas les méthodes.")}</span>
          <button class="court" onClick={() => liaisonDe(props.sync).regler("Méthodes données aux agents")}>{tr("Ouvrir le réglage")}</button>
        </p>
      </Show>
      <Show
        when={props.etat.methodes.length > 0}
        fallback={
          <Rien icone="journal" titre={tr("Aucune méthode pour l'instant.")}>
            <p>{tr("Une méthode dit comment s'y prendre pour un genre de tâche, par exemple « corriger un bug ». L'agent la reçoit quand elle sert.")}</p>
            <Nouvelle />
          </Rien>
        }
      >
        <div class="meth-tete">
          <p>{tr("Comment s'y prendre, tâche par tâche. L'agent reçoit celle qui sert, au moment où elle sert.")}</p>
          <Nouvelle />
        </div>
        <div class="code-recherche">
          <label class="code-champ">
            <Icone nom="recherche" taille={14} />
            <input
              type="search"
              aria-label={tr("Filtrer les méthodes")}
              placeholder={tr("Filtrer")}
              value={props.q}
              onInput={(e) => props.onQ(e.currentTarget.value)}
            />
          </label>
        </div>
        <Show
          when={vus().length > 0}
          fallback={
            <Rien icone="recherche">
              <p>{tr("Aucune méthode pour « {q} ».", { q: props.q.trim() })}</p>
              <button class="court" onClick={() => props.onQ("")}>{tr("Tout montrer")}</button>
            </Rien>
          }
        >
          <div class="meth-liste">
            {/* Par nom : une liste relue garde ses lignes, et le focus. */}
            <For each={vus().map((g) => g.titre)}>
              {(titre) => {
                const methodes = () => vus().find((g) => g.titre === titre)?.methodes ?? [];
                return (
                  <section aria-label={titre}>
                    <h4 class="etiquette">{titre}</h4>
                    <ul role="list">
                      <For each={methodes().map(cleDe)}>
                        {(cle) => {
                          let connue = methodes().find((m) => cleDe(m) === cle)!;
                          const m = () => (connue = methodes().find((x) => cleDe(x) === cle) ?? connue);
                          return (
                            <li>
                              <button class="meth-ligne" data-methode={cle} onClick={() => props.onOuvrir(cle)}>
                                <span class="meth-ligne-tete">
                                  <strong>{m().nom}</strong>
                                  <Marques m={m()} />
                                </span>
                                <span class="meth-dit">{m().probleme ?? m().description}</span>
                                <Show when={!m().probleme}>
                                  <span class="meth-usage">{phraseUsage(m(), Date.now())}</span>
                                </Show>
                              </button>
                            </li>
                          );
                        }}
                      </For>
                    </ul>
                  </section>
                );
              }}
            </For>
          </div>
        </Show>
      </Show>
      <Show when={!seule() && props.etat.retirees.length > 0}>
        <section class="meth-retirees" aria-label={tr("Retirées")}>
          <button class="code-ligne" aria-expanded={retirees()} onClick={() => setRetirees((o) => !o)}>
            <span class="code-chevron" classList={{ ouvert: retirees() }}>
              <Icone nom="chevron" taille={12} />
            </span>
            {tr("Retirées")}
            <span class="code-mention">{props.etat.retirees.length}</span>
          </button>
          <Show when={retirees()}>
            <ul role="list">
              <For each={props.etat.retirees}>
                {(r) => (
                  <li>
                    <span>
                      <strong>{r.nom}</strong> {SOURCES.find((s) => s.source === r.source)!.une.toLowerCase()} · {phraseVersion(r.version, Date.now())}
                    </span>
                    <button class="court" aria-label={tr("Remettre {nom}", { nom: r.nom })} onClick={() => props.onRemettre(r, r.version.id)}>{tr("Remettre")}</button>
                  </li>
                )}
              </For>
            </ul>
          </Show>
        </section>
      </Show>
      <Show when={installer()}>
        <div class="meth-volet" role="group" aria-label={tr("Modèle de sens")}>
          <p>{tr("Avec lui, l'agent trouve aussi une méthode qui dit la même chose avec d'autres mots. Il se télécharge une fois, puis travaille sur ce PC.")}</p>
          <ModeleSens />
        </div>
      </Show>
      <footer class="code-pied meth-pied">
        <span>
          {trn(props.etat.methodes.length, "{n} méthode", "{n} méthodes")} · {phraseSens(props.etat.sens)}
        </span>
        <Show when={installer() || (props.etat.sens === "absent" && !seule())}>
          <button class="court" aria-expanded={installer()} onClick={() => setInstaller((o) => !o)}>
            {installer() ? tr("Replier") : tr("Retrouver aussi par le sens")}
          </button>
        </Show>
      </footer>
    </>
  );
}
