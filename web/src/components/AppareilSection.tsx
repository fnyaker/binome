import { For, Show, createSignal } from "solid-js";

import { TAILLES_TEXTE, type TailleTexte, VUES, type Vue, appliquerTexte, ecrireAppareil, lireAppareil } from "../appareil";
import { activerNotifications, desactiverNotifications, notificationsActives, notificationsPossibles } from "../notifications";

/** Rubrique « Cet appareil » : ce qui diffère entre le téléphone et le PC,
 * gardé dans ce navigateur (docs/telephone.md). */
export default function AppareilSection() {
  const [appareil, setAppareil] = createSignal(lireAppareil());
  const [notifs, setNotifs] = createSignal(notificationsActives());
  const [refus, setRefus] = createSignal(false);
  return (
    <section class="appareil">
      <h3>Cet appareil</h3>
      <p class="muted small">Le téléphone et le PC ont chacun les leurs.</p>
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
      <label class="field">
        Me prévenir quand un agent a fini ou attend mon accord
        <input
          type="checkbox"
          aria-label="Me prévenir quand un agent a fini ou attend mon accord"
          disabled={!notificationsPossibles()}
          checked={notifs()}
          onChange={async (e) => {
            const boite = e.currentTarget;
            const allumer = boite.checked;
            if (allumer) setRefus((await activerNotifications()) !== "granted");
            else desactiverNotifications();
            setNotifs(notificationsActives());
            // Refusé : la case ne reste pas cochée.
            boite.checked = notifs();
          }}
        />
      </label>
      <Show when={refus()}>
        <p class="error small" role="alert">
          Le navigateur refuse les notifications : autorise-les pour cette page dans ses réglages.
        </p>
      </Show>
      <p class="muted small">
        {notificationsPossibles()
          ? "Une notification du système, si tu regardes ailleurs. Binome doit rester ouvert dans un onglet."
          : "Ce navigateur ne sait pas notifier. Sur iPhone, installe d'abord Binome sur l'écran d'accueil."}
      </p>
    </section>
  );
}
