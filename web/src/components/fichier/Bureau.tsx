// Un document de bureau (docs/fichier.md § 5) : converti en PDF par le moteur,
// puis lu comme un PDF. Pendant qu'il se reconvertit, l'ancien reste à l'écran.

import { type JSX, Match, Show, Switch, createEffect, createSignal, on, onCleanup } from "solid-js";

import type { EtatDocument } from "../../fichier";
import { Attente } from "./Image";
import type { ContexteFichier } from "./contexte";
import { Rien, Telecharger } from "./Outils";
import VuePdf from "./Pdf";
import { tr } from "../../langues/langue";

const EN_COURS: Partial<Record<EtatDocument["etat"], string>> = {
  preparation: tr("Préparation de l'affichage des documents…"),
  conversion: tr("Conversion du document…"),
};

export default function VueBureau(props: { f: ContexteFichier }) {
  const { f } = props;
  const [etat, setEtat] = createSignal<EtatDocument | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [pdf, setPdf] = createSignal<string | null>(null);
  let tour = 0;
  const demander = async (insister = false) => {
    const n = ++tour;
    const empreinte = f.infos().empreinte;
    setErreur(null);
    try {
      const e = await (insister ? f.api.preparerDocument : f.api.document)(f.chemin, f.source());
      if (n !== tour) return;
      setEtat(e);
      if (e.etat === "pret") setPdf(f.api.adressePdf(f.chemin, f.source(), empreinte));
    } catch (e) {
      if (n === tour) setErreur((e as Error).message);
    }
  };
  createEffect(on(() => f.infos().empreinte, () => void demander()));
  // Le message ne dit pas de quel contenu il parle : on redemande.
  onCleanup(f.sync.surDocument((m) => m.chemin === f.chemin && void demander()));
  // De retour après une coupure : une annonce a pu se perdre.
  onCleanup(f.sync.surCode((e) => e.fichiers === null && void demander()));
  onCleanup(() => (tour = -1));

  const Reessayer = () => (
    <Show when={!f.seule()}>
      <button class="court" onClick={() => void demander(true)}>{tr("Réessayer")}</button>
    </Show>
  );
  const Avis = (p: { children: JSX.Element }) => (
    <div class="code-avis" role="status">
      {p.children}
    </div>
  );
  const enCours = () => EN_COURS[etat()?.etat ?? "pret"];
  return (
    <Show
      when={pdf()}
      fallback={
        <Switch fallback={<Attente erreur={erreur()} onReessayer={() => void demander()} />}>
          <Match when={!erreur() && etat()?.etat === "a-preparer"}>
            <Rien icone="document" titre={tr("Voir les documents de bureau")}>
              <p>{tr("Binome les convertit avec LibreOffice, dans un conteneur sans réseau. Il faut le télécharger une fois\u00a0:\u00a0environ 1\u00a0Go, quelques minutes.")}</p>
              <Show when={!f.seule()}>
                <button class="court primary" onClick={() => void demander(true)}>{tr("Préparer l'affichage des documents")}</button>
              </Show>
              <Telecharger f={f} />
            </Rien>
          </Match>
          <Match when={!erreur() && enCours()}>
            {(mot) => (
              <Rien icone="document" titre={mot()}>
                <Show when={etat()?.etat === "preparation"}>
                  <p>{tr("Environ 1 Go à télécharger, une seule fois. Tu peux continuer pendant ce temps.")}</p>
                </Show>
                <progress class="fichier-attente" aria-label={mot()} />
                <Telecharger f={f} />
              </Rien>
            )}
          </Match>
          <Match when={!erreur() && etat()?.etat === "erreur"}>
            <Rien icone="document" titre={tr("Ce document ne s'affiche pas.")}>
              <p class="error">{etat()!.raison}</p>
              <Reessayer />
              <Telecharger f={f} />
            </Rien>
          </Match>
        </Switch>
      }
    >
      {(adresse) => (
        <>
          <Show when={erreur() ?? (etat()?.etat === "erreur" ? etat()!.raison : null)}>
            {(e) => (
              <Avis>
                <span>{tr("La nouvelle version ne s'affiche pas : {e}", { e: e() })}</span>
                <Reessayer />
              </Avis>
            )}
          </Show>
          <Show when={!erreur() && enCours()}>
            <Avis>
              <span>{tr("Le document a changé : sa nouvelle version arrive.")}</span>
            </Avis>
          </Show>
          <VuePdf f={f} adresse={adresse()} />
        </>
      )}
    </Show>
  );
}
