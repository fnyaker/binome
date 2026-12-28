import { createSignal } from "solid-js";

import { ABSENCES, type Absence, MOLETTES, type ModeMolette, TAILLES_TEXTE, type TailleTexte, VUES, type Vue, appliquerTexte, ecrireAppareil, lireAppareil } from "../appareil";
import { activerNotifications, desactiverNotifications, notificationsActives, notificationsPossibles } from "../notifications";
import { Choix } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Groupe « Cet appareil » : ce qui diffère entre le téléphone et le PC,
 * gardé dans ce navigateur (docs/telephone.md). */
export default function AppareilSection() {
  const [appareil, setAppareil] = createSignal(lireAppareil());
  const [notifs, setNotifs] = createSignal(notificationsActives());
  const [refus, setRefus] = createSignal(false);
  const aideNotif = () => {
    if (!notificationsPossibles()) return tr("Ce navigateur ne sait pas notifier ici. Sur iPhone, installe d'abord Binome sur l'écran d'accueil.");
    return refus() ? tr("Refusées par le navigateur : autorise-les pour cette page dans ses réglages.") : tr("Si tu regardes ailleurs. Binome doit rester ouvert dans un onglet.");
  };
  return (
    <section class="appareil">
      <Groupe titre={tr("Cet appareil")} aide={tr("Gardé dans ce navigateur : le téléphone et le PC ont chacun les leurs.")}>
        <Ligne nom={tr("Taille du texte")}>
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
        <Ligne nom={tr("Vue ouverte au départ, sur téléphone")}>
          {(l) => (
            <Choix {...l} valeur={appareil().vue} options={VUES} onChange={(v) => setAppareil(ecrireAppareil({ vue: v as Vue }))} />
          )}
        </Ligne>
        <Ligne
          nom={tr("Défilement sur le canevas")}
          aide={tr("Deux doigts sur le touchpad déplacent, la molette zoome, pincer zoome. Si Binome confond les deux, choisis.")}
        >
          {(l) => (
            <Choix
              {...l}
              valeur={appareil().molette}
              options={MOLETTES}
              onChange={(v) => setAppareil(ecrireAppareil({ molette: v as ModeMolette }))}
            />
          )}
        </Ligne>
        <Ligne
          nom={tr("Me prévenir quand les agents ont fini ou m'attendent")}
          aide={
            <span role={refus() ? "alert" : undefined} classList={{ error: refus() }}>
              {aideNotif()}
            </span>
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
        <Ligne nom={tr("Résumé à mon retour")} aide={tr("Ce qui a changé, ce qui t'attend et ce qui a échoué pendant ton absence.")}>
          {(l) => (
            <Choix {...l} valeur={appareil().absence} options={ABSENCES} onChange={(v) => setAppareil(ecrireAppareil({ absence: v as Absence }))} />
          )}
        </Ligne>
      </Groupe>
    </section>
  );
}
