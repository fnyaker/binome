// Les liens du canevas ouvert (docs/reperes.md § 4) : un trait entre deux
// éléments qui échangent, le sujet écrit dessus, et une pastille vers les
// autres canevas. Les traits passent sous les cartes, leurs noms devant.

import { For, Show, createEffect, createMemo, createSignal, onCleanup } from "solid-js";

import { boiteDe } from "../cadres";
import type { Boite } from "../gestes";
import { type Fil, faireVivre, filsDuCanevas, milieuVisible, nommer, relations, tracer } from "../liens";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";
import { tr } from "../langues/langue";

/** Combien de temps un échange fait vivre son trait. */
const VIE_MS = 1000;
/** Au-delà, seuls les traits des éléments choisis gardent leur nom. */
const NOMS_MAX = 30;

/** Les traits où quelque chose vient de passer. */
function creerVivants(sync: ProjectSync) {
  const [vivants, setVivants] = createSignal<ReadonlySet<string>>(new Set<string>());
  const fins = new Map<string, ReturnType<typeof setTimeout>>();
  const finir = (cle: string) => {
    fins.delete(cle);
    setVivants((v) => new Set([...v].filter((c) => c !== cle)));
  };
  onCleanup(
    sync.surBus(({ evenement, cartes }) => {
      const cles = faireVivre(sync.state.elements, evenement, cartes);
      for (const cle of cles) {
        clearTimeout(fins.get(cle));
        fins.set(cle, setTimeout(() => finir(cle), VIE_MS));
      }
      if (cles.some((c) => !vivants().has(c))) setVivants((v) => new Set([...v, ...cles]));
    }),
  );
  onCleanup(() => fins.forEach(clearTimeout));
  return vivants;
}

export default function Liens(props: {
  sync: ProjectSync;
  canvasId: string;
  choisis: string[];
  tous: boolean;
  zoom: number;
  /** Ce que montre la vue. */
  vue: () => Boite;
  /** Le rang des traits : devant les cadres, derrière les cartes. */
  rang: number;
  /** Montre une carte d'un autre canevas. */
  onAller: (carte: string) => void;
  /** Combien de traits ne se dessinent pas, faute de place. */
  onEnTrop: (n: number) => void;
}) {
  const st = props.sync.state;
  const vivants = creerVivants(props.sync);
  const rel = createMemo(() => relations(st.elements));
  const montres = createMemo(() => filsDuCanevas(rel(), st.elements, props.canvasId, props.choisis, props.tous));
  createEffect(() => props.onEnTrop(montres().enTrop));
  const boite = (id: string) => st.elements[id] && boiteDe(st.elements[id]);
  const trait = (f: Fil) => {
    const [a, b] = [boite(f.a), boite(f.b)];
    return a && b ? tracer(a, b) : null;
  };
  const nommes = () => {
    const { fils } = montres();
    return fils.length <= NOMS_MAX ? fils : fils.filter((f) => f.choisi);
  };
  /** Ceux qui ont une pastille, dessous. */
  const partants = () => [...new Set(montres().ailleurs.map((a) => a.de))];
  return (
    <>
      <svg class="liens" aria-hidden="true" style={{ "--rang": props.rang }}>
        <For each={montres().fils}>
          {(f) => (
            <Show when={trait(f)}>
              {(t) => (
                <line
                  classList={{ choisi: f.choisi, vivant: vivants().has(f.cle) }}
                  x1={t().de.x}
                  y1={t().de.y}
                  x2={t().vers.x}
                  y2={t().vers.y}
                />
              )}
            </Show>
          )}
        </For>
      </svg>
      <For each={nommes()}>
        {(f) => {
          const place = () => {
            const t = trait(f);
            return t && milieuVisible(t, props.vue());
          };
          return (
            <Show when={place()}>
              {(p) => (
                <span
                  class="lien-nom mono"
                  classList={{ vivant: vivants().has(f.cle) }}
                  title={f.sujets.join(", ")}
                  style={{ transform: `translate(${p().x}px, ${p().y}px) scale(${1 / props.zoom}) translate(-50%, -50%)` }}
                >
                  {nommer(f.sujets)}
                </span>
              )}
            </Show>
          );
        }}
      </For>
      <For each={partants()}>
        {(de) => (
          <Show when={boite(de)}>
            {(b) => (
              <div
                class="liens-ailleurs"
                style={{ transform: `translate(${b().x}px, ${b().y + b().h}px) scale(${1 / props.zoom})` }}
                onPointerDown={(e) => e.stopPropagation()}
              >
                <For each={montres().ailleurs.filter((a) => a.de === de)}>
                  {(a) => (
                    <button title={tr("Échange {sujets}", { sujets: a.sujets.join(", ") })} onClick={() => props.onAller(a.vers)}>
                      <Icone nom="lien" taille={14} />
                      {st.canvases[a.canevas]?.name || tr("Sans nom")}
                      <span class="mono">{nommer(a.sujets)}</span>
                    </button>
                  )}
                </For>
              </div>
            )}
          </Show>
        )}
      </For>
    </>
  );
}
