// La différence d'un fichier, bloc par bloc (docs/code.md § 3) : chaque bloc se
// garde ou se rejette, et des lignes choisies se citent ou se commentent.

import { For, Index, type JSX, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";

import { empreinteBloc, langueDe, versEditeur } from "../code";
import { blocs, compterLignes, lignes, mots, rangees } from "../differences";
import type { Plage } from "../liaisonCode";
import type { Avis } from "../revus";
import Icone from "./Icone";
import { type Jeton, colorer } from "./editeurCode";
import { tr, trn } from "../langues/langue";

/** Lignes inchangées montrées autour d'un bloc. */
const CONTEXTE = 3;
/** Rangées dessinées d'un coup ; le reste se demande. */
const PAGE = 1000;



export default function CodeDiff(props: {
  chemin: string;
  avant: string;
  apres: string;
  /** D'où vient la différence : ce qui distingue un bloc revu d'un autre. */
  origine: string;
  /** Ce que l'humain a décidé de chaque bloc ; absent : il n'y a rien à décider. */
  avis?: (empreinte: string) => Avis | undefined;
  /** Garder, rejeter, ou revenir sur sa décision (`null`). */
  onAvis?: (bloc: number, empreinte: string, avis: Avis | null, empreintes: string[]) => void;
  occupe?: boolean;
  choix: Plage | null;
  onChoix: (p: Plage | null) => void;
  /** Ce qui se montre sous une ligne : ses numéros d'avant et d'après. */
  sous?: (a: number | null, b: number | null) => JSX.Element;
}) {
  const avant = createMemo(() => lignes(versEditeur(props.avant)));
  const apres = createMemo(() => lignes(versEditeur(props.apres)));
  const liste = createMemo(() => blocs(avant(), apres()));
  const [deplies, setDeplies] = createSignal<ReadonlySet<number>>(new Set());
  const [pages, setPages] = createSignal(1);
  createEffect(on([avant, apres], () => (setDeplies(new Set<number>()), setPages(1)), { defer: true }));

  // Les couleurs arrivent un peu après le texte.
  const [couleurs, setCouleurs] = createSignal<{ avant: Jeton[][] | null; apres: Jeton[][] | null } | null>(null);
  createEffect(
    on([avant, apres], ([a, b]) => {
      let perime = false;
      onCleanup(() => (perime = true));
      setCouleurs(null);
      const langue = langueDe(props.chemin);
      Promise.all([colorer(a.join("\n"), langue), colorer(b.join("\n"), langue)]).then(
        ([x, y]) => perime || setCouleurs({ avant: x, apres: y }),
        () => {},
      );
    }),
  );

  const empreintes = createMemo(() =>
    liste().map((b) => empreinteBloc(props.origine, props.chemin, avant().slice(b.a0, b.a1), apres().slice(b.b0, b.b1))),
  );
  const avisDe = (bloc: number) => props.avis?.(empreintes()[bloc]);
  /** Un bloc décidé se réduit à son titre. */
  const toutes = createMemo(() =>
    rangees(avant(), apres(), liste(), CONTEXTE, deplies()).filter((r) => !("bloc" in r) || r.t === "bloc" || !avisDe(r.bloc)),
  );
  const vues = () => toutes().slice(0, pages() * PAGE);
  /** Les mots changés, quand un bloc remplace autant de lignes qu'il en retire. */
  const precisions = createMemo(() => {
    const m = new Map<string, [number, number]>();
    for (const b of liste()) {
      if (b.a1 - b.a0 !== b.b1 - b.b0) continue;
      for (let i = 0; i < b.a1 - b.a0; i++) {
        const p = mots(avant()[b.a0 + i], apres()[b.b0 + i]);
        if (!p) continue;
        m.set(`a${b.a0 + i}`, p.avant);
        m.set(`b${b.b0 + i}`, p.apres);
      }
    }
    return m;
  });
  const revus = () => (props.avis ? empreintes().filter((e) => props.avis!(e)).length : 0);

  // Choisir des lignes : un appui sur un numéro, puis Maj ou un glissement.
  let ancre: number | null = null;
  const prendre = (n: number, etendre: boolean) => {
    if (!etendre || ancre === null) ancre = n;
    props.onChoix({ de: Math.min(ancre, n), a: Math.max(ancre, n) });
  };
  let tenu = false;
  const lacher = () => (tenu = false);
  window.addEventListener("pointerup", lacher);
  onCleanup(() => window.removeEventListener("pointerup", lacher));
  const choisie = (n: number | null) => n !== null && !!props.choix && n >= props.choix.de && n <= props.choix.a;

  let cadre!: HTMLDivElement;
  const [ici, setIci] = createSignal(-1);
  const allerBloc = (pas: number) => {
    const n = Math.max(0, Math.min(liste().length - 1, ici() + pas));
    setIci(n);
    cadre.querySelector(`[data-bloc="${n}"]`)?.scrollIntoView({ block: "center" });
  };

  return (
    <div class="code-diff">
      <Show
        when={liste().length > 0}
        fallback={
          <p class="code-attente">
            {props.avant === props.apres ? tr("Rien n'a changé dans ce fichier.") : tr("Seules les fins de ligne ont changé.")}
          </p>
        }
      >
        <div class="diff-resume small">
          <span>
            {trn(liste().length, "{n} bloc", "{n} blocs")}
            <Show when={revus() > 0}> · {trn(revus(), "{n} revu", "{n} revus")}</Show>
          </span>
          <Bilan {...compterLignes(liste())} />
          <span class="diff-sauts">
            <button class="icon" aria-label={tr("Bloc précédent")} title={tr("Bloc précédent")} disabled={ici() <= 0} onClick={() => allerBloc(-1)}>
              <span class="vers-haut">
                <Icone nom="chevron" taille={14} />
              </span>
            </button>
            <button
              class="icon"
              aria-label={tr("Bloc suivant")}
              title={tr("Bloc suivant")}
              disabled={ici() >= liste().length - 1}
              onClick={() => allerBloc(1)}
            >
              <span class="vers-bas">
                <Icone nom="chevron" taille={14} />
              </span>
            </button>
          </span>
        </div>
        <div class="diff-lignes" ref={cadre} tabindex="0" role="region" aria-label={tr("Différence de {chemin}", { chemin: props.chemin })}>
          <For each={vues()}>
            {(r) => {
              if (r.t === "pli") {
                return (
                  <button class="diff-pli small" onClick={() => setDeplies((d) => new Set([...d, r.de]))}>{trn(r.a - r.de, "{n} ligne inchangée", "{n} lignes inchangées")}</button>
                );
              }
              if (r.t === "bloc") {
                const b = liste()[r.bloc];
                const bloc = r.bloc + 1;
                return (
                  <div class="diff-bloc small" data-bloc={r.bloc} data-avis={avisDe(r.bloc)}>
                    <span class="diff-ou mono">
                      {b.b1 > b.b0 ? tr("Ligne {ligne}", { ligne: b.b0 + 1 }) : tr("Après la ligne {ligne}", { ligne: b.b0 })}
                    </span>
                    <Show when={props.onAvis}>
                      {(decider) => (
                        <Show
                          when={avisDe(r.bloc)}
                          fallback={
                            <span class="diff-gestes">
                              <button
                                class="court"
                                aria-label={tr("Garder le bloc {bloc}", { bloc })}
                                disabled={props.occupe}
                                onClick={() => decider()(r.bloc, empreintes()[r.bloc], "garde", empreintes())}
                              >
                                <Icone nom="coche" taille={14} />
                                {tr("Garder")}
                              </button>
                              <button
                                class="court"
                                aria-label={tr("Rejeter le bloc {bloc}", { bloc })}
                                title={tr("Remet ce qu'il y avait avant")}
                                disabled={props.occupe}
                                onClick={() => decider()(r.bloc, empreintes()[r.bloc], "rejete", empreintes())}
                              >
                                <Icone nom="annuler" taille={14} />
                                {tr("Rejeter")}
                              </button>
                            </span>
                          }
                        >
                          {(a) => (
                            <>
                              <span class="diff-decision">{a() === "garde" ? tr("Gardé") : tr("Rejeté")}</span>
                              <Bilan {...compterLignes([b])} />
                              <span class="diff-gestes">
                                <button
                                  class="court discret"
                                  aria-label={a() === "garde" ? tr("Revoir le bloc {bloc}", { bloc }) : tr("Remettre le bloc {bloc}", { bloc })}
                                  disabled={props.occupe}
                                  onClick={() => decider()(r.bloc, empreintes()[r.bloc], null, empreintes())}
                                >
                                  {a() === "garde" ? tr("Revoir||un bloc gardé") : tr("Remettre")}
                                </button>
                              </span>
                            </>
                          )}
                        </Show>
                      )}
                    </Show>
                  </div>
                );
              }
              const cle = r.t === "moins" ? `a${r.a - 1}` : `b${r.b - 1}`;
              const jetons = () => {
                const c = couleurs();
                return (r.t === "moins" ? c?.avant?.[r.a - 1] : c?.apres?.[r.b - 1]) ?? [[r.texte, ""] as Jeton];
              };
              return (
                <>
                <div class={`diff-ligne ${r.t}`} classList={{ choisie: choisie(r.b) }}>
                  <span class="diff-num" aria-hidden="true">
                    {r.a}
                  </span>
                  <span
                    class="diff-num"
                    classList={{ choisissable: r.b !== null }}
                    title={r.b === null ? undefined : tr("Choisir cette ligne, pour la citer ou la commenter")}
                    data-ligne={r.b}
                    onPointerDown={(e) => {
                      if (r.b === null || e.button !== 0) return;
                      e.preventDefault();
                      // Au doigt, la capture garderait le glissement sur ce numéro.
                      (e.target as Element).releasePointerCapture?.(e.pointerId);
                      tenu = true;
                      prendre(r.b, e.shiftKey);
                    }}
                    onPointerEnter={() => tenu && r.b !== null && prendre(r.b, true)}
                  >
                    {r.b}
                  </span>
                  <span class="diff-signe" aria-label={{ egal: undefined, moins: tr("Retirée"), plus: tr("Ajoutée") }[r.t]}>
                    {{ egal: "", moins: "−", plus: "+" }[r.t]}
                  </span>
                  <span class="diff-texte">
                    <Index each={souligner(jetons(), precisions().get(cle))}>
                      {(j) => <span class={j()[1]}>{j()[0]}</span>}
                    </Index>
                  </span>
                </div>
                {props.sous?.(r.a, r.b)}
                </>
              );
            }}
          </For>
          <Show when={toutes().length > vues().length}>
            <button class="diff-pli small" onClick={() => setPages((p) => p + 1)}>
              {trn(toutes().length - vues().length, "Montrer la suite ({n} ligne)", "Montrer la suite ({n} lignes)")}
            </button>
          </Show>
        </div>
      </Show>
    </div>
  );
}

/** « +12 −4 » : le signe porte le sens, la couleur le double. */
export function Bilan(props: { plus: number; moins: number }) {
  return (
    <span class="code-bilan mono">
      <Show when={props.plus > 0}>
        <span class="ajout">+{props.plus}</span>
      </Show>
      <Show when={props.moins > 0}>
        <span class="retrait">−{props.moins}</span>
      </Show>
    </span>
  );
}

/** Coupe les morceaux colorés d'une ligne aux bords de ce qui y a changé. */
function souligner(jetons: Jeton[], change: [number, number] | undefined): Jeton[] {
  if (!change || change[0] === change[1]) return jetons;
  const out: Jeton[] = [];
  let p = 0;
  for (const [t, c] of jetons) {
    const bornes = [0, change[0] - p, change[1] - p, t.length].map((x) => Math.max(0, Math.min(t.length, x)));
    for (let i = 0; i < 3; i++) {
      // pas-un-texte : classe CSS
      if (bornes[i] < bornes[i + 1]) out.push([t.slice(bornes[i], bornes[i + 1]), i === 1 ? `${c} change` : c]);
    }
    p += t.length;
  }
  return out;
}
