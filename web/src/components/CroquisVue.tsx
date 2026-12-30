// La carte Croquis (docs/reperes.md § 6) : dessiner à la main, à plusieurs, et
// l'envoyer à un agent. Chaque trait est une valeur de l'état de la carte.

import { type JSX, Show, createEffect, createMemo, createSignal, mapArray, on, onCleanup } from "solid-js";

import { MAX_TRAITS, type Style, type Trait, cleTrait, estCroquis, fondDe, idTrait, lireTrait, ranger, valeurDe } from "../croquis";
import { fichierApi } from "../fichierApi";
import type { AgentNomme } from "../notifier";
import * as S from "../schema";
import { touchesVues } from "../raccourcis";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import Icone from "./Icone";
import MenuBouton, { GesteMenu } from "./MenuBouton";
import { AvisCarte, creerAvis, retenirTouche } from "./avisCarte";
import { Envoyer } from "./croquis/Envoyer";
import { Feuille } from "./croquis/Feuille";
import { Outils } from "./croquis/Outils";
import type { Croquis, Outil } from "./croquis/contexte";
import { creerMesure, imageDe } from "./croquis/image";
import { Bouton } from "./fichier/Outils";
import "../code.css";
import "../fichier.css";
import "../croquis.css";
import { tr, trn } from "../langues/langue";

/** L'image de fond en adresse lisible ; elle se relit quand elle change. */
function creerFond(sync: ProjectSync, id: string, chemin: () => string, echouer: (e: Error) => void) {
  const api = fichierApi(sync.projectId);
  const [adresse, setAdresse] = createSignal<string | null>(null);
  let tour = 0;
  const poser = (url: string | null) => {
    const ancienne = adresse();
    setAdresse(url);
    if (ancienne) URL.revokeObjectURL(ancienne);
  };
  const lire = async () => {
    const n = ++tour;
    if (!chemin()) return poser(null);
    try {
      const b = await api.octets(chemin());
      if (n === tour) poser(URL.createObjectURL(b));
    } catch (e) {
      if (n === tour) (poser(null), echouer(new Error(tr("Image de fond : {raison}", { raison: (e as Error).message }))));
    }
  };
  createEffect(on(chemin, () => void lire()));
  onCleanup(sync.surFichiers((l) => l.some((c) => c.carte === id) && void lire()));
  onCleanup(() => {
    tour = -1;
    poser(null);
  });
  return adresse;
}

export default function CroquisVue(props: {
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
  const { sync, id } = props;
  const avis = creerAvis();
  const el = () => sync.state.elements[id];
  const etat = () => (el()?.etat ?? {}) as Record<string, unknown>;
  const cles = createMemo(() => Object.keys(etat()).filter((c) => idTrait(c) !== null));
  // Un trait de plus ne fait pas relire les autres.
  const lus = mapArray(cles, (cle) => createMemo(() => lireTrait(idTrait(cle)!, etat()[cle])));
  const traits = createMemo(() => ranger(lus().flatMap((t) => t() ?? [])));

  const [outil, setOutil] = createSignal<Outil>("stylo");
  const [style, setStyle] = createSignal<Style>({ couleur: "encre", epais: false });
  const [idChoisi, setChoisi] = createSignal<string | null>(null);
  const [annonce, setAnnonce] = createSignal("");
  const [envoi, setEnvoi] = createSignal(false);
  let carte!: HTMLDivElement;
  const fond = creerFond(sync, id, () => (el() ? fondDe(el()) : ""), avis.echouer);

  const ecrire = (valeurs: [string, Trait | null][], message: string, suite?: string) =>
    sync.edit((d) => {
      for (const [t, v] of valeurs) S.ecrireEtatCarte(d, id, cleTrait(t), v && valeurDe(v));
    }, message, suite);
  const c: Croquis = {
    traits,
    seule: sync.readOnly,
    outil,
    setOutil,
    style,
    setStyle: (plus) => {
      setStyle((s) => ({ ...s, ...plus }));
      const t = c.choisi();
      if (t) c.changer({ ...t, ...plus }, tr("forme modifiée"));
    },
    choisi: createMemo(() => traits().find((t) => t.id === idChoisi()) ?? null),
    choisir: setChoisi,
    mesurer: creerMesure(() => (carte ? getComputedStyle(carte).fontFamily : "sans-serif")),
    ajouter: (f, s = style()) => {
      if (traits().length >= MAX_TRAITS) {
        avis.echouer(new Error(tr("Cette feuille porte ses {max} traits : efface-en, ou prends un autre croquis.", { max: MAX_TRAITS })));
        return null;
      }
      const t = crypto.randomUUID().slice(0, 13);
      const ordre = (traits().at(-1)?.ordre ?? 0) + 1;
      ecrire([[t, { ...f, ...s, id: t, ordre, auteur: sync.actor.id }]], tr("croquis"));
      return t;
    },
    changer: (t, message, suite) => {
      // Un autre a pu l'effacer pendant le geste.
      if (traits().some((x) => x.id === t.id)) ecrire([[t.id, t]], message, suite);
    },
    effacer: (ids) => {
      ecrire(ids.map((t) => [t, null]), trn(ids.length, "trait effacé", "traits effacés"));
      setAnnonce(trn(ids.length, "Forme effacée.", "{n} formes effacées."));
    },
    annoncer: setAnnonce,
    fond,
  };
  const toutEffacer = () => {
    const avant = traits();
    c.effacer(avant.map((t) => t.id));
    avis.dire(trn(avant.length, "{n} forme : tout est effacé.", "{n} formes : tout est effacé."), {
      libelle: tr("Annuler||un geste"),
      agir: () => ecrire(avant.map((t) => [t.id, t]), tr("croquis remis")),
    });
  };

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
      <div class="carte-corps code croquis" classList={{ "avec-fond": !!fond() }} ref={(e) => ((carte = e), e.addEventListener("keydown", retenirTouche))}>
        <Show when={estCroquis(el() ?? {})}>
          <Show when={!sync.readOnly()}>
            <div class="croquis-barre">
              <Outils c={c} />
              <span class="croquis-groupe">
                <Bouton nom="annuler" libelle={tr("Annuler||un geste")} touche={touchesVues("annuler")} disabled={!sync.undo.canUndo()} onClick={() => sync.undo.undo()} />
                <Bouton nom="retablir" libelle={tr("Rétablir")} touche={touchesVues("retablir")} disabled={!sync.undo.canRedo()} onClick={() => sync.undo.redo()} />
                <MenuBouton icone="points" libelle={tr("Options du croquis")} taille={16}>
                  {(fermer) => (
                    <>
                      <GesteMenu nom={tr("Image de fond…")} fermer={fermer} agir={props.onReglages} />
                      <Show when={traits().length > 0}>
                        <GesteMenu nom={tr("Tout effacer")} danger fermer={fermer} agir={toutEffacer} />
                      </Show>
                    </>
                  )}
                </MenuBouton>
              </span>
              <Show when={props.agents.length > 0}>
                <button
                  class="court croquis-envoyer"
                  aria-label={tr("Envoyer à l'agent")}
                  title={tr("Envoyer à l'agent, avec l'image et les textes")}
                  aria-expanded={envoi()}
                  disabled={traits().length === 0 && !fond()}
                  onClick={() => setEnvoi(!envoi())}
                >
                  <Icone nom="envoyer" taille={14} />
                  {tr("Envoyer")}
                </button>
              </Show>
            </div>
          </Show>
          <Show when={envoi() && props.agents.length > 0 && !sync.readOnly()}>
            <Envoyer
              sync={sync}
              id={id}
              titre={el().text.trim() || tr("Croquis")}
              agents={props.agents}
              image={(max) => imageDe(carte.querySelector<HTMLElement>(".croquis-papier")!, traits(), fond(), "croquis.png", max)}
              onFermer={() => setEnvoi(false)}
              onEnvoye={(a) => {
                setEnvoi(false);
                avis.dire(tr("Envoyé à {nom}, dans le fil.", { nom: a.name }));
              }}
              onEchec={avis.echouer}
            />
          </Show>
          <AvisCarte a={avis} />
          <Feuille c={c} titre={el().text.trim()} />
          <span class="croquis-annonce" role="status">
            {annonce()}
          </span>
        </Show>
      </div>
    </>
  );
}
