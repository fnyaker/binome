// Une ligne qui se déplie sur un texte brut : un fichier d'une méthode, ou une
// de ses versions d'avant.

import { type JSX, Show, createSignal } from "solid-js";

import Icone from "../Icone";
import { tr } from "../../langues/langue";

export default function Depliant(props: {
  titre: string;
  mono?: boolean;
  lire: () => Promise<{ texte: string }>;
  /** Un bouton, au bout de la ligne. */
  children?: JSX.Element;
}) {
  const [ouvert, setOuvert] = createSignal(false);
  const [lu, setLu] = createSignal<{ texte?: string; refus?: string } | null>(null);
  const basculer = async () => {
    if (setOuvert((o) => !o) && lu()?.texte === undefined) {
      setLu(null);
      try {
        setLu({ texte: (await props.lire()).texte });
      } catch (e) {
        setLu({ refus: (e as Error).message });
      }
    }
  };
  return (
    <li>
      <div class="meth-depliant">
        <button class="code-ligne" aria-expanded={ouvert()} onClick={() => void basculer()}>
          <span class="code-chevron" classList={{ ouvert: ouvert() }}>
            <Icone nom="chevron" taille={12} />
          </span>
          <span class="code-nom" classList={{ mono: props.mono }}>
            {props.titre}
          </span>
        </button>
        {props.children}
      </div>
      <Show when={ouvert()}>
        <Show when={lu()} fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
          {(l) => (
            <Show
              when={l().refus === undefined}
              fallback={
                <p class="meth-aide" role="alert">
                  {l().refus}
                </p>
              }
            >
              <pre class="meth-brut" tabindex="0" aria-label={tr("Texte de {titre}", { titre: props.titre })}>
                {l().texte}
              </pre>
            </Show>
          )}
        </Show>
      </Show>
    </li>
  );
}
