import { For, createSignal } from "solid-js";

import { TAILLES_TEXTE, type TailleTexte, VUES, type Vue, appliquerTexte, ecrireAppareil, lireAppareil } from "../appareil";

/** Rubrique « Cet appareil » : ce qui diffère entre le téléphone et le PC,
 * gardé dans ce navigateur (docs/telephone.md). */
export default function AppareilSection() {
  const [appareil, setAppareil] = createSignal(lireAppareil());
  return (
    <section class="appareil">
      <h3>Cet appareil</h3>
      <p class="muted small">Ces réglages restent dans ce navigateur : le téléphone et le PC ont chacun les leurs.</p>
      <label class="field">
        Taille du texte
        <select
          value={appareil().texte}
          onChange={(e) => {
            const texte = e.currentTarget.value as TailleTexte;
            setAppareil(ecrireAppareil({ texte }));
            appliquerTexte(texte);
          }}
        >
          <For each={TAILLES_TEXTE}>{(t) => <option value={t.valeur}>{t.libelle}</option>}</For>
        </select>
      </label>
      <label class="field">
        Vue ouverte au départ, sur téléphone
        <select value={appareil().vue} onChange={(e) => setAppareil(ecrireAppareil({ vue: e.currentTarget.value as Vue }))}>
          <For each={VUES}>{(v) => <option value={v.valeur}>{v.libelle}</option>}</For>
        </select>
      </label>
    </section>
  );
}
