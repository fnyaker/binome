import { Show, createSignal, onMount } from "solid-js";

import { ABSENCES, type Absence, MOLETTES, type ModeMolette, TAILLES_TEXTE, type TailleTexte, VUES, type Vue, appliquerTexte, ecrireAppareil, lireAppareil } from "../appareil";
import { errorText } from "../dossiers";
import { activerNotifications, notificationsActives, notificationsPossibles, sonnerieAllumee } from "../notifications";
import { allumerSonnerie, entretenirSonnerie, essayerSonnerie, eteindreSonnerie, sonneriePossible, toutEteindre } from "../sonnerie";
import { Choix } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Groupe « Cet appareil » : ce qui diffère entre le téléphone et le PC,
 * gardé dans ce navigateur (docs/telephone.md). */
export default function AppareilSection() {
  const [appareil, setAppareil] = createSignal(lireAppareil());
  const [notifs, setNotifs] = createSignal(notificationsActives());
  const [refus, setRefus] = createSignal(false);
  const [sonne, setSonne] = createSignal(sonnerieAllumee());
  const [occupe, setOccupe] = createSignal(false);
  /** Le dernier mot du service ou du moteur ; `rate` : une erreur. */
  const [mot, setMot] = createSignal<{ texte: string; rate: boolean } | null>(null);
  const relire = () => (setNotifs(notificationsActives()), setSonne(sonnerieAllumee()));
  const agir = async (f: () => Promise<string | null>) => {
    setOccupe(true);
    setMot(null);
    try {
      const texte = await f();
      if (texte) setMot({ texte, rate: false });
    } catch (e) {
      setMot({ texte: errorText(e), rate: true });
    }
    relire();
    setOccupe(false);
  };
  onMount(() => {
    if (!sonne()) return;
    entretenirSonnerie().then(
      (erreur) => erreur && setMot({ texte: tr("Le dernier envoi a échoué. {erreur}", { erreur }), rate: true }),
      (e) => setMot({ texte: errorText(e), rate: true }),
    );
  });
  const allumer = async () => {
    const accepte = await allumerSonnerie();
    setRefus(!accepte);
    return null;
  };
  const eteindre = async () => {
    await eteindreSonnerie();
    return null;
  };
  const essayer = async () => {
    await essayerSonnerie();
    return tr("Envoyée : elle arrive dans quelques secondes.");
  };
  const SANS_NOTIF = tr("Ce navigateur ne sait pas notifier ici. Sur iPhone, installe d'abord Binome sur l'écran d'accueil.");
  const aideNotif = () => {
    if (!notificationsPossibles()) return SANS_NOTIF;
    return refus() ? tr("Refusées par le navigateur : autorise-les pour cette page dans ses réglages.") : tr("Si tu regardes ailleurs, tant que Binome est ouvert dans un onglet.");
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
                  const fini = toutEteindre();
                  setRefus(false);
                  setMot(null);
                  await fini;
                }
                relire();
                case_.checked = notifs();
              }}
            />
          )}
        </Ligne>
        <Ligne
          nom={tr("Même quand Binome est fermé")}
          aide={
            <>
              {sonneriePossible()
                ? tr("Toucher la notification ouvre ce qui t'attend. Elle est chiffrée, et passe par Google, Apple, Mozilla ou Microsoft, selon ton navigateur.")
                : SANS_NOTIF}
              <Show when={mot()}>
                {(m) => (
                  <span class="sonnerie-mot" role={m().rate ? "alert" : "status"} classList={{ error: m().rate }}>
                    {m().texte}
                  </span>
                )}
              </Show>
            </>
          }
        >
          {(l) => (
            <span class="sonnerie">
              <Show when={sonne()}>
                <button class="petit" disabled={occupe()} onClick={() => void agir(essayer)}>{tr("Essayer")}</button>
              </Show>
              <input
                {...l}
                type="checkbox"
                disabled={!sonneriePossible() || occupe()}
                checked={sonne()}
                onChange={async (e) => {
                  const case_ = e.currentTarget;
                  await agir(case_.checked ? allumer : eteindre);
                  case_.checked = sonne();
                }}
              />
            </span>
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
