// Le Markdown à l'écran (markdown.ts) : dans le fil et dans les documents.

import { For, Index, type JSX, Match, Show, Switch, createMemo } from "solid-js";
import { Dynamic } from "solid-js/web";

import { type Block, type ElementListe, type Inline, type Lignes, insecables, parseMarkdown } from "../markdown";
import BoutonCopier from "./BoutonCopier";
import { tr } from "../langues/langue";

interface Commun {
  /** Comment montrer le texte simple (le fil y surligne les mentions). */
  texte?: (t: string) => JSX.Element;
  /** Ouvre un fichier cité ; absent : son nom reste du texte. */
  onOuvrir?: (chemin: string, lignes?: Lignes) => void;
}

function Inlines(props: Commun & { nodes: Inline[] }) {
  const Suite = (p: { nodes: Inline[] }) => <Inlines nodes={p.nodes} texte={props.texte} onOuvrir={props.onOuvrir} />;
  return (
    <For each={props.nodes}>
      {(n) => {
        switch (n.t) {
          case "text":
            return <>{props.texte ? props.texte(insecables(n.text)) : insecables(n.text)}</>;
          case "code":
            return <code>{n.text}</code>;
          case "a":
            return (
              <a href={n.href} target="_blank" rel="noopener noreferrer">
                <Suite nodes={n.children} />
              </a>
            );
          case "fichier":
            return (
              <Show when={props.onOuvrir} fallback={<Suite nodes={n.children} />}>
                <button
                  class="lien-fichier"
                  title={tr("Ouvrir {chemin} dans la carte Code", { chemin: n.chemin })}
                  onClick={() => props.onOuvrir!(n.chemin, n.lignes)}
                >
                  <Suite nodes={n.children} />
                </button>
              </Show>
            );
          // Seulement dans un document (fichier/DocumentMd.tsx).
          case "img":
          case "br":
            return null;
          default:
            return (
              <Dynamic component={{ b: "strong", i: "em", s: "s" }[n.t]}>
                <Suite nodes={n.children} />
              </Dynamic>
            );
        }
      }}
    </For>
  );
}

// Par place : pendant que la réponse s'écrit, seul ce qui change est refait, et
// ce qui est sélectionné le reste.
function Blocs(props: Commun & { blocs: Block[] }) {
  const Ligne = (p: { nodes: Inline[] }) => <Inlines nodes={p.nodes} texte={props.texte} onOuvrir={props.onOuvrir} />;
  const Dedans = (p: { blocs: Block[] }) => <Blocs blocs={p.blocs} texte={props.texte} onOuvrir={props.onOuvrir} />;
  const Elements = (p: { items: ElementListe[] }) => (
    <Index each={p.items}>
      {(it) => (
        <li classList={{ case: it().coche !== undefined }}>
          <Show when={it().coche !== undefined}>
            <input type="checkbox" checked={it().coche} disabled aria-label={it().coche ? tr("Fait") : tr("À faire")} />
          </Show>
          <div>
            <Dedans blocs={it().blocs} />
          </div>
        </li>
      )}
    </Index>
  );
  return (
    <Index each={props.blocs}>
      {(b) => {
        const de = <T extends Block["t"]>(t: T) => {
          const x = b();
          return x.t === t && (x as Extract<Block, { t: T }>);
        };
        return (
          <Switch>
            <Match when={de("p")}>{(p) => <p><Ligne nodes={p().inline} /></p>}</Match>
            <Match when={de("h")}>
              {/* Sous les titres de l'écran : # devient h3. */}
              {(h) => (
                <Dynamic component={`h${Math.min(6, h().niveau + 2)}`} class={`titre-${Math.min(4, h().niveau)}`}>
                  <Ligne nodes={h().inline} />
                </Dynamic>
              )}
            </Match>
            <Match when={de("hr")}><hr /></Match>
            <Match when={de("quote")}>{(q) => <blockquote><Dedans blocs={q().blocs} /></blockquote>}</Match>
            <Match when={de("code")}>
              {(c) => (
                <div class="bloc-code">
                  <pre tabindex="0"><code>{c().text}</code></pre>
                  <BoutonCopier texte={() => c().text} libelle={tr("Copier le code")} />
                </div>
              )}
            </Match>
            <Match when={de("ul")}>{(l) => <ul><Elements items={l().items} /></ul>}</Match>
            <Match when={de("ol")}>{(l) => <ol start={l().debut}><Elements items={l().items} /></ol>}</Match>
            <Match when={de("table")}>
              {(tab) => (
                <div class="table-large" tabindex="0" role="region" aria-label={tr("Tableau")}>
                  <table>
                    <thead>
                      <tr>
                        <Index each={tab().entete}>
                          {(c, i) => <th scope="col" style={{ "text-align": tab().alignements[i] }}><Ligne nodes={c()} /></th>}
                        </Index>
                      </tr>
                    </thead>
                    <tbody>
                      <Index each={tab().lignes}>
                        {(l) => (
                          <tr>
                            <Index each={l()}>
                              {(c, i) => <td style={{ "text-align": tab().alignements[i] }}><Ligne nodes={c()} /></td>}
                            </Index>
                          </tr>
                        )}
                      </Index>
                    </tbody>
                  </table>
                </div>
              )}
            </Match>
          </Switch>
        );
      }}
    </Index>
  );
}

export default function Markdown(props: Commun & { text: string }) {
  const blocs = createMemo(() => parseMarkdown(props.text));
  return (
    <div class="md">
      <Blocs blocs={blocs()} texte={props.texte} onOuvrir={props.onOuvrir} />
    </div>
  );
}
