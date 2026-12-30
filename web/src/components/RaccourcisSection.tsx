import { For, Show, createSignal } from "solid-js";

import { type Action, type Groupe as Lieu, touchesDe } from "../actions";
import type { Settings } from "../api";
import { GROUPES, NOM_GROUPE, REGLABLES, conflitDe, regler } from "../raccourcis";
import { combinaisons } from "../touches";
import { dite, refusDe } from "../touches-dites";
import { Confirmer } from "./Champs";
import Ligne, { Groupe, type Lien } from "./Ligne";
import { tr } from "../langues/langue";

/** Le nom des groupes pour la recherche des réglages (rubriques.ts). */
const CLES: Record<Lieu, string> = { Partout: tr("Raccourcis partout"), Canevas: tr("Raccourcis du canevas"), Fil: tr("Raccourcis du fil") };

/** Les raccourcis que l'humain change (docs/reperes.md § 1). L'arrêt d'urgence,
 * la voix et la capture se règlent dans leur rubrique ; un conflit avec eux se
 * voit ici aussi. */
export default function RaccourcisSection(props: { settings: Settings; save: (s: Settings) => Promise<unknown> }) {
  const [refus, setRefus] = createSignal<{ id: string; texte: string } | null>(null);
  const garder = (shortcuts: Settings["shortcuts"]) => {
    setRefus(null);
    void props.save({ ...props.settings, shortcuts });
  };
  const changer = (a: Action, c: string) => {
    const texte = refusDe(c);
    if (texte) return void setRefus({ id: a.id, texte });
    garder(regler(props.settings.shortcuts, a, c));
  };
  const change = (a: Action) => a.id in props.settings.shortcuts;
  const refusDeLigne = (a: Action) => (refus()?.id === a.id ? refus()!.texte : conflitDe(a, props.settings));

  const Touches = (p: { a: Action; lien: Lien }) => (
    <input
      {...p.lien}
      class="mono"
      readOnly
      value={dite(touchesDe(p.a, props.settings)!)}
      onBlur={() => setRefus(null)}
      onKeyDown={(e) => {
        // Pour sortir du champ et de la fenêtre.
        if (e.key === "Tab" || e.key === "Escape") return;
        e.preventDefault();
        const [c] = combinaisons(e);
        if (c) changer(p.a, c);
      }}
    />
  );

  return (
    <>
      <p class="groupe-aide">{tr("Choisis un champ, puis presse les nouvelles touches. Sur un Mac, Cmd vaut Ctrl.")}</p>
      <For each={GROUPES}>
        {(g) => (
          <Show when={REGLABLES.some((a) => a.groupe === g)}>
            <Groupe titre={NOM_GROUPE[g]} cle={CLES[g]}>
              <For each={REGLABLES.filter((a) => a.groupe === g)}>
                {(a) => (
                  <Ligne nom={a.nom} refus={refusDeLigne(a)}>
                    {(l) => (
                      <>
                        <Touches a={a} lien={l} />
                        <Show when={change(a)}>
                          <button
                            type="button"
                            class="petit discret"
                            aria-label={tr("Revenir à {touchesDe} pour « {nom} »", { touchesDe: dite(touchesDe(a, null)!), nom: a.nom })}
                            onClick={() => garder(regler(props.settings.shortcuts, a, null))}
                          >{tr("Revenir à {touchesDe}", { touchesDe: dite(touchesDe(a, null)!) })}</button>
                        </Show>
                      </>
                    )}
                  </Ligne>
                )}
              </For>
            </Groupe>
          </Show>
        )}
      </For>
      <Show when={REGLABLES.some(change)}>
        <p>
          <Confirmer nom={tr("Tout remettre comme à l'origine")} confirme={tr("Remettre tous les raccourcis d'origine")} onOui={() => garder({})} />
        </p>
      </Show>
    </>
  );
}
