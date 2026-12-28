// « Ouvrir avec » (docs/plugins.md § 6) : la carte Fichier ou Image montre, la
// carte d'un plugin modifie. Un plugin éteint s'allume ; un plugin proposé se
// télécharge et s'installe d'abord, chaque fois après un oui de l'humain.

import { For, Show, createResource, createSignal, onCleanup } from "solid-js";

import { direTaille } from "../../echange";
import { liaisonDe } from "../../liaisonCode";
import { type Avec, type Examen, direOuvrir, idModele, pluginsApi, signalerPlugins, surPlugins } from "../../plugins";
import { retours } from "../../retours";
import FichePlugin from "../FichePlugin";
import Icone from "../Icone";
import MenuBouton, { GesteMenu } from "../MenuBouton";
import type { ContexteFichier } from "./contexte";
import { tr } from "../../langues/langue";

/** `permis` : le fichier est là, et le projet se modifie. `effacer` : l'avis
 * d'un essai d'avant ne vaut plus. */
export function creerOuvrirAvec(f: ContexteFichier, permis: () => boolean, effacer: () => void) {
  const projet = f.sync.projectId;
  const [liste, { refetch }] = createResource(
    () => !f.seule() && f.chemin,
    // Sans réponse, rien à proposer : la carte montre son fichier quand même.
    (chemin) => pluginsApi.ouvrir(projet, chemin).catch(() => [] as Avec[]),
  );
  onCleanup(surPlugins(() => void refetch()));
  const possibles = () => (permis() ? (liste.latest ?? []) : []);

  const [aTelecharger, setATelecharger] = createSignal<Avec | null>(null);
  const [telecharge, setTelecharge] = createSignal(false);
  const [examen, setExamen] = createSignal<{ avec: Avec; examen: Examen } | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  let coupure: AbortController | undefined;
  onCleanup(() => coupure?.abort());

  const poser = (a: Avec) => liaisonDe(f.sync).avecPlugin({ modele: idModele(a), parametre: a.parametre }, f.chemin, f.id);
  const choisir = async (a: Avec) => {
    effacer();
    if (a.etat === "a-telecharger") return void setATelecharger(a);
    setOccupe(true);
    try {
      if (a.etat === "eteint") {
        await pluginsApi.regler(projet, a.plugin, { allume: true });
        signalerPlugins();
      }
      await poser(a);
    } catch (e) {
      f.echouer(e);
    }
    setOccupe(false);
  };
  const arreter = () => {
    coupure?.abort();
    setTelecharge(false);
    setATelecharger(null);
  };
  const telecharger = async (a: Avec) => {
    const { signal } = (coupure = new AbortController());
    setTelecharge(true);
    try {
      const e = await pluginsApi.proposer(a.plugin, signal);
      if (signal.aborted) return;
      setExamen({ avec: a, examen: e });
    } catch (e) {
      if (signal.aborted) return;
      f.echouer(e);
    }
    setTelecharge(false);
    setATelecharger(null);
  };

  const pris = () => occupe() || aTelecharger() !== null;
  /** Dans les gestes du fichier : nommé s'il est seul, un menu sinon. */
  const Bouton = () => (
    <Show when={possibles().length > 1} fallback={<For each={possibles()}>{(a) => <Seul a={a} />}</For>}>
      <MenuBouton icone="plugin" libelle={tr("Ouvrir avec")} taille={16}>
        {(fermer) => (
          <>
            <span class="etiquette">{tr("Ouvrir avec")}</span>
            <For each={possibles()}>{(a) => <GesteMenu fermer={fermer} nom={direOuvrir(a)} agir={() => pris() || void choisir(a)} />}</For>
          </>
        )}
      </MenuBouton>
    </Show>
  );
  const Seul = (p: { a: Avec }) => (
    <button class="court fichier-avec" title={tr("Ouvrir avec {direOuvrir}", { direOuvrir: direOuvrir(p.a) })} disabled={pris()} onClick={() => void choisir(p.a)}>
      <Icone nom="plugin" taille={14} />
      <span>{tr("Ouvrir avec {titre}", { titre: p.a.titre })}</span>
    </button>
  );

  /** Au-dessus du fichier : ce qu'il faut télécharger, puis où on en est. */
  const Avis = () => (
    <>
      <Show when={aTelecharger()}>
        {(a) => (
          <div class="code-avis fichier-avec-avis" role="status">
            <span>
              {telecharge()
                ? a().poids
                  ? tr("« {titre} » se télécharge ({taille}). Cela peut durer plusieurs minutes.", { titre: a().titre, taille: direTaille(a().poids!) })
                  : tr("« {titre} » se télécharge. Cela peut durer plusieurs minutes.", { titre: a().titre })
                : a().poids
                  ? tr("« {titre} » n'est pas sur ce PC : {taille} à télécharger. Tu verras sa fiche avant qu'il s'installe.", { titre: a().titre, taille: direTaille(a().poids!) })
                  : tr("« {titre} » n'est pas sur ce PC : il faut le télécharger. Tu verras sa fiche avant qu'il s'installe.", { titre: a().titre })}
            </span>
            <span class="code-avis-gestes">
              <Show when={!telecharge()}>
                <button class="court primary" onClick={() => void telecharger(a())}>{tr("Télécharger le plugin")}</button>
              </Show>
              <button class="court" onClick={arreter}>
                {telecharge() ? tr("Arrêter") : tr("Annuler")}
              </button>
            </span>
            <Show when={telecharge()}>
              <progress aria-label={tr("Téléchargement de {titre}", { titre: a().titre })} />
            </Show>
          </div>
        )}
      </Show>
      <Show when={examen()} keyed>
        {(x) => {
          let installe = false;
          return (
            <FichePlugin
              plugins={[{ fiche: x.examen.plugin, deja: x.examen.deja }]}
              projet={{ id: projet }}
              onInstalle={() => (installe = true)}
              onClose={() => {
                setExamen(null);
                // Une fois la fiche sortie de l'historique du téléphone : la carte y prend sa place.
                if (installe) retours.apres(() => void poser(x.avec));
              }}
            />
          );
        }}
      </Show>
    </>
  );
  return { Bouton, Avis };
}
