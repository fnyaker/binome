import { Show, createSignal } from "solid-js";

import { TAILLES_TEXTE, type TailleTexte, VUES, type Vue, appliquerTexte, ecrireAppareil, lireAppareil } from "../appareil";
import { activerNotifications, desactiverNotifications, notificationsActives, notificationsPossibles } from "../notifications";
import { Choix } from "./Champs";
import Ligne, { Groupe } from "./Ligne";

/** Groupe « Cet appareil » : ce qui diffère entre le téléphone et le PC,
 * gardé dans ce navigateur (docs/telephone.md). */
export default function AppareilSection() {
  const [appareil, setAppareil] = createSignal(lireAppareil());
  const [notifs, setNotifs] = createSignal(notificationsActives());
  const [refus, setRefus] = createSignal(false);
  const aideNotif = () => {
    if (!notificationsPossibles()) return "Ce navigateur n'en propose pas ici.";
    return refus() ? "Refusées par le navigateur : autorise-les pour cette page dans ses réglages." : undefined;
  };
  return (
    <section class="appareil">
      <Groupe titre="Cet appareil" aide="Gardé dans ce navigateur : le téléphone et le PC ont chacun les leurs.">
        <Ligne nom="Taille du texte">
          {(l) => (
            <Choix
              {...l}
              valeur={appareil().texte}
              options={TAILLES_TEXTE}
              onChange={(v) => {
                const texte = v as TailleTexte;
                setAppareil(ecrireAppareil({ texte }));
                appliquerTexte(texte);
              }}
            />
          )}
        </Ligne>
        <Ligne nom="Vue ouverte au départ, sur téléphone">
          {(l) => (
            <Choix {...l} valeur={appareil().vue} options={VUES} onChange={(v) => setAppareil(ecrireAppareil({ vue: v as Vue }))} />
          )}
        </Ligne>
        <Ligne
          nom="Notification quand une approbation ou un avis attend"
          aide={
            <Show when={aideNotif()}>
              <span role={refus() ? "alert" : undefined} classList={{ error: refus() }}>
                {aideNotif()}
              </span>
            </Show>
          }
        >
          {(l) => (
            <input
              {...l}
              type="checkbox"
              disabled={!notificationsPossibles()}
              checked={notifs()}
              onChange={async (e) => {
                const case_ = e.currentTarget;
                if (case_.checked) setRefus((await activerNotifications()) !== "granted");
                else {
                  desactiverNotifications();
                  setRefus(false);
                }
                setNotifs(notificationsActives());
                case_.checked = notifs();
              }}
            />
          )}
        </Ligne>
      </Groupe>
    </section>
  );
}
