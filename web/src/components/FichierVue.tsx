// La carte Fichier (docs/fichier.md) : un fichier du projet, montré comme il
// faut. Elle suit ses changements, garde ses versions, et propose les fichiers
// récents tant qu'elle n'en a pas.

import { type JSX, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";

import { brouillonsDe } from "../brouillons";
import { codeApi } from "../codeApi";
import { cheminFichier, titreFichier } from "../fichier";
import { fichierApi } from "../fichierApi";
import type { AgentNomme } from "../notifier";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import { AvisCarte, creerAvis, retenirMolette, retenirTouche } from "./avisCarte";
import Choisir from "./fichier/Choisir";
import Ouvert from "./fichier/Ouvert";
import "../code.css";
import "../fichier.css";
import { tr } from "../langues/langue";

/** En deçà, la source et le résultat ne tiennent plus côte à côte. */
const ETROITE_PX = 600;
/** L'humain vient de toucher la carte : on ne le déplace pas pendant ce temps. */
const MAINS_MS = 15_000;

export default function FichierVue(props: {
  sync: ProjectSync;
  id: string;
  agents: AgentNomme[];
  onReglages: () => void;
  /** Comme pour les autres cartes : voir CarteVue. */
  entete: (actions: JSX.Element) => JSX.Element;
  onSupprimer?: () => void;
  repliees?: boolean;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
}) {
  const { sync } = props;
  const code = codeApi(sync.projectId);
  const api = fichierApi(sync.projectId);
  const brouillons = brouillonsDe(sync.projectId);
  const avis = creerAvis();
  const el = () => sync.state.elements[props.id];
  const chemin = createMemo(() => el() && cheminFichier(el()));
  const [change, setChange] = createSignal(false);
  const choisir = (vers: string) => {
    setChange(false);
    if (vers === chemin()) return;
    const titre = titreFichier(el().text, chemin(), vers);
    sync.edit((d) => S.choisirFichier(d, props.id, vers, titre));
  };

  const [largeur, setLargeur] = createSignal(0);
  const etroit = () => largeur() > 0 && largeur() < ETROITE_PX;
  let corps!: HTMLDivElement;
  const mesure = new ResizeObserver(([e]) => setLargeur(e.contentRect.width));
  onMount(() => mesure.observe(corps));
  onCleanup(() => mesure.disconnect());
  let geste = 0;
  const toucher = () => (geste = Date.now());

  return (
    <>
      {props.entete(
        <ActionsCarte
          onReglages={props.onReglages}
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div
        class="carte-corps code fichier"
        classList={{ etroit: etroit() }}
        ref={(e) => {
          corps = e;
          e.addEventListener("keydown", (t) => (toucher(), retenirTouche(t)));
          e.addEventListener("wheel", (m) => (toucher(), retenirMolette(m)), { passive: true });
          e.addEventListener("pointerdown", toucher);
        }}
      >
        <Show when={brouillons.enDanger()}>
          <p class="code-avis attention" role="alert">
            <span>{tr("Ce navigateur n'a plus de place : enregistre tes textes avant de fermer la page.")}</span>
          </p>
        </Show>
        <AvisCarte a={avis} />
        <Show
          when={!change() && chemin()}
          keyed
          fallback={<Choisir sync={sync} code={code} api={api} onChoisir={choisir} onRetour={chemin() ? () => setChange(false) : undefined} />}
        >
          {(c) => (
            <Ouvert
              sync={sync}
              id={props.id}
              chemin={c}
              api={api}
              code={code}
              brouillons={brouillons}
              agents={props.agents}
              avis={avis}
              etroit={etroit}
              occupe={() => Date.now() - geste < MAINS_MS}
              onAutre={() => setChange(true)}
            />
          )}
        </Show>
      </div>
    </>
  );
}
