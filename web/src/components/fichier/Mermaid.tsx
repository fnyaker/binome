// Un diagramme Mermaid dessiné : seul dans sa carte (à regarder de près), ou
// au milieu d'un document. Le dernier bon dessin reste tant que le nouveau a
// une erreur.

import { Show, createEffect, createSignal, on, onCleanup } from "solid-js";

import { nomDe } from "../../code";
import type { ContexteFichier } from "./contexte";
import { dessiner } from "./dessinMermaid";
import { Loupe } from "./Image";
import { Rien } from "./Outils";
import { tr } from "../../langues/langue";

/** Le calme attendu avant de redessiner ce qui se tape. */
const CALME_MS = 250;

export function creerDessin(texte: () => string) {
  const [adresse, setAdresse] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [theme, setTheme] = createSignal(0);
  let tour = 0;
  let courante: string | undefined;
  const refaire = async (t: string) => {
    const n = ++tour;
    if (!t.trim()) return setAdresse(null), setErreur(null);
    try {
      const svg = await dessiner(t);
      if (n !== tour) return;
      const ancienne = courante;
      setAdresse((courante = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }))));
      setErreur(null);
      if (ancienne) setTimeout(() => URL.revokeObjectURL(ancienne), 1000);
    } catch (e) {
      if (n === tour) setErreur((e as Error).message);
    }
  };
  createEffect(
    on([texte, theme], ([t]) => {
      const attente = setTimeout(() => void refaire(t), courante ? CALME_MS : 0);
      onCleanup(() => clearTimeout(attente));
    }),
  );
  // Ses couleurs viennent du thème : un autre thème, un autre dessin.
  const surTheme = new MutationObserver(() => setTheme((n) => n + 1));
  surTheme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-accent"] });
  const systeme = matchMedia("(prefers-color-scheme: dark)");
  const change = () => setTheme((n) => n + 1);
  systeme.addEventListener("change", change);
  onCleanup(() => {
    tour = -1;
    surTheme.disconnect();
    systeme.removeEventListener("change", change);
    if (courante) URL.revokeObjectURL(courante);
  });
  return { adresse, erreur };
}

/** Le diagramme d'un fichier `.mmd`. */
export default function VueMermaid(props: { f: ContexteFichier; texte: string }) {
  const d = creerDessin(() => props.texte);
  return (
    <>
      <Show when={d.erreur()}>{(e) => <ErreurDessin texte={e()} />}</Show>
      <Show
        when={d.adresse()}
        fallback={
          <Show when={!props.texte.trim()} fallback={<Show when={!d.erreur()}><p class="code-attente">{tr("Dessin…")}</p></Show>}>
            <Rien icone="flux" titre={tr("Ce diagramme est vide.")}>
              <p>{tr("Écris-le dans « Source » : par exemple « flowchart LR », puis « A --> B ».")}</p>
            </Rien>
          </Show>
        }
      >
        {(src) => <Loupe f={props.f} src={src()} alt={nomDe(props.f.chemin)} uni />}
      </Show>
    </>
  );
}

const ErreurDessin = (props: { texte: string }) => (
  <pre class="fichier-faute" role="alert">
    {props.texte}
  </pre>
);

/** Un bloc « mermaid » dans un document. */
export function DessinDansDocument(props: { texte: string }) {
  const d = creerDessin(() => props.texte);
  return (
    <figure class="md-dessin">
      <Show when={d.adresse()} fallback={<Show when={!d.erreur()}><p class="code-attente">{tr("Dessin…")}</p></Show>}>
        {(src) => <img src={src()} alt={tr("Diagramme")} />}
      </Show>
      <Show when={d.erreur()}>{(e) => <ErreurDessin texte={e()} />}</Show>
    </figure>
  );
}
