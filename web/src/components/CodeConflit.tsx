// Deux versions d'un même fichier (docs/code.md § 3) : ce qui va de soi est
// déjà réuni ; pour chaque passage changé des deux côtés, l'humain choisit.

import { For, Show, createMemo, createSignal } from "solid-js";

import { type Choix, type Fusion, clesConflits, resoudre } from "../differences";
import { tr, trn } from "../langues/langue";

const GESTES: { id: Choix; nom: string }[] = [
  { id: "mien", nom: tr("Ma version") },
  { id: "disque", nom: tr("Celle du disque") },
  { id: "deux", nom: tr("Les deux") },
];

/** Lignes montrées avant et après un passage. */
const AUTOUR = 3;

export default function CodeConflit(props: {
  fusion: Fusion;
  occupe: boolean;
  onPlusTard: () => void;
  onEnregistrer: (texte: string) => void;
}) {
  // Un disque relu à l'identique ne redessine rien.
  const fusion = createMemo(() => props.fusion, undefined, { equals: (a, b) => JSON.stringify(a) === JSON.stringify(b) });
  // Un choix vaut pour ce passage : il se retrouve si le disque change et revient.
  const [choisis, choisir] = createSignal<Record<string, Choix>>({});
  const cles = createMemo(() => clesConflits(fusion()));
  const choix = createMemo(() => cles().map((c): Choix | undefined => choisis()[c]));
  const conflits = createMemo(() =>
    fusion().morceaux.flatMap((m, i, l) => {
      if (m.t !== "conflit") return [];
      const [av, ap] = [l[i - 1], l[i + 1]];
      return [
        {
          ...m,
          avant: av?.t === "commun" ? av.lignes.slice(-AUTOUR) : [],
          apres: ap?.t === "commun" ? ap.lignes.slice(0, AUTOUR) : [],
        },
      ];
    }),
  );
  const reste = () => conflits().filter((c) => !choix()[c.rang]).length;
  return (
    <div class="code-conflit">
      <div class="code-conflit-tete">
        <p>
          <strong>{tr("Toi et le disque avez changé les mêmes lignes.")}</strong>{" "}
          <span class="muted">{tr("Choisis ce qui reste ; rien n'est écrit avant.")}</span>
        </p>
      </div>
      <div class="code-conflit-liste">
        <For each={conflits()}>
          {(c) => (
            <section class="conflit" aria-label={tr("Passage {rang} sur {total}", { rang: c.rang + 1, total: fusion().conflits })}>
              <pre class="conflit-autour">{c.avant.join("\n")}</pre>
              <Cote nom={tr("Ma version")} lignes={c.mien} ecarte={choix()[c.rang] === "disque"} classe="mien" />
              <Cote nom={tr("Sur le disque")} lignes={c.disque} ecarte={choix()[c.rang] === "mien"} classe="disque" />
              <div class="segments" role="group" aria-label={tr("Garder, passage {rang}", { rang: c.rang + 1 })}>
                <For each={GESTES}>
                  {(g) => (
                    <button
                      class="court"
                      aria-pressed={choix()[c.rang] === g.id}
                      onClick={() => choisir((l) => ({ ...l, [cles()[c.rang]]: g.id }))}
                    >
                      {g.nom}
                    </button>
                  )}
                </For>
              </div>
              <pre class="conflit-autour">{c.apres.join("\n")}</pre>
            </section>
          )}
        </For>
      </div>
      <footer class="code-pied small">
        <span>{reste() > 0 ? trn(reste(), "Encore {n} passage à choisir.", "Encore {n} passages à choisir.") : tr("Tout est choisi.")}</span>
        <span class="code-pied-gestes">
          <button class="court" onClick={() => props.onPlusTard()}>{tr("Plus tard")}</button>
          <button
            class="court primary"
            disabled={reste() > 0 || props.occupe}
            onClick={() => props.onEnregistrer(resoudre(fusion(), choix())!)}
          >{tr("Enregistrer")}</button>
        </span>
      </footer>
    </div>
  );
}

function Cote(props: { nom: string; lignes: string[]; ecarte: boolean; classe: string }) {
  return (
    <div class={`conflit-cote ${props.classe}`} classList={{ ecarte: props.ecarte }}>
      <span class="etiquette">{props.nom}</span>
      <Show when={props.lignes.length > 0} fallback={<p class="muted small">{tr("Rien : ces lignes sont retirées.")}</p>}>
        <pre>{props.lignes.join("\n")}</pre>
      </Show>
    </div>
  );
}
