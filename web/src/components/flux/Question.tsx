// Ce qu'un flux demande à l'humain (docs/flux.md § 5) : quelques champs à
// remplir, ou un accord. La même pièce sert dans la conversation, dans la carte
// Flux et dans la carte que l'étape pose sur le canevas.

import { type JSX, Show, createSignal } from "solid-js";

import { api } from "../../api";
import { carteApercu } from "../../apercu";
import { champsDe, questionDe } from "../../flux/modele";
import { type Question, questions } from "../../flux/recits";
import type { ProjectSync } from "../../sync";
import ActionsCarte, { type PropsActions } from "../ActionsCarte";
import Formulaire, { type Valeurs, completer } from "./Formulaire";
import "../../flux.css";

export default function QuestionFlux(props: {
  sync: ProjectSync;
  question: Question;
  /** Dans la conversation, les champs attendent qu'on veuille répondre. */
  repliee?: boolean;
  /** Mène à la carte Aperçu de cette recette. */
  onVoirApercu?: (carte: string) => void;
}) {
  const q = () => props.question;
  const champs = () => champsDe({ params: { champs: q().champs } });
  const [ouverte, setOuverte] = createSignal(!props.repliee);
  const [valeurs, setValeurs] = createSignal<Valeurs>({});
  const [refus, setRefus] = createSignal(false);
  const [envoi, setEnvoi] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const carte = () => (q().apercu ? carteApercu(props.sync.state.elements, q().apercu!) : null);
  const repondre = async (valeur: unknown) => {
    setEnvoi(true);
    setErreur(null);
    try {
      await api.flux.repondre(props.sync.projectId, q().execution, q().etape, valeur);
    } catch (e) {
      setErreur((e as Error).message);
    } finally {
      setEnvoi(false);
    }
  };
  const envoyer = (e: Event) => {
    e.preventDefault();
    void repondre(completer(champs(), valeurs()));
  };
  const refuser = (e: Event) => {
    e.preventDefault();
    void repondre({ accepte: false, commentaire: valeurs().commentaire ?? "" });
  };
  return (
    <div class="permission-card flux-question" role="group" aria-label={`Question du flux ${q().nom}`}>
      <span class="flux-question-tete">
        <strong>{q().titre}</strong>
        <span class="muted small">Flux « {q().nom} »</span>
      </span>
      <Show when={q().texte}>
        <p class="flux-question-texte">{q().texte}</p>
      </Show>
      <Show when={props.onVoirApercu && carte()}>
        {(c) => (
          <span class="flux-gestes">
            <button class="small" onClick={() => props.onVoirApercu!(c())}>
              Voir l'aperçu
            </button>
          </span>
        )}
      </Show>
      <Show
        when={q().genre === "saisie"}
        fallback={
          <Show
            when={refus()}
            fallback={
              <span class="flux-gestes">
                <button class="small primary" disabled={envoi()} onClick={() => repondre({ accepte: true })}>
                  Accepter
                </button>
                <button class="small" disabled={envoi()} onClick={() => setRefus(true)}>
                  Refuser
                </button>
              </span>
            }
          >
            <form class="flux-formulaire" onSubmit={refuser}>
              <Formulaire
                champs={[{ nom: "commentaire", type: "texte_long", facultatif: true, aide: "Ce qui ne va pas" }]}
                valeurs={valeurs()}
                onChange={(nom, v) => setValeurs({ [nom]: v })}
              />
              <span class="flux-gestes">
                <button type="submit" class="small primary" disabled={envoi()}>
                  Envoyer le refus
                </button>
                <button type="button" class="small" onClick={() => setRefus(false)}>
                  Revenir
                </button>
              </span>
            </form>
          </Show>
        }
      >
        <Show
          when={ouverte()}
          fallback={
            <button class="small primary" onClick={() => setOuverte(true)}>
              Répondre
            </button>
          }
        >
          <form class="flux-formulaire" onSubmit={envoyer}>
            <Formulaire champs={champs()} valeurs={valeurs()} onChange={(nom, v) => setValeurs({ ...valeurs(), [nom]: v })} />
            <button type="submit" class="small primary" disabled={envoi()}>
              Envoyer
            </button>
          </form>
        </Show>
      </Show>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
    </div>
  );
}

/** Ce que les cartes dessinées par l'interface reçoivent du canevas. */
export type PropsNative = PropsActions & { sync: ProjectSync; id: string; entete: (actions: JSX.Element) => JSX.Element };

/** La carte qu'une étape pose sur le canevas le temps d'une réponse. */
export function CarteQuestion(props: PropsNative) {
  const el = () => props.sync.state.elements[props.id];
  const q = () => {
    const d = questionDe(el() ?? {});
    return questions(props.sync.flux()).find((x) => x.execution === d?.execution && x.etape === d.etape);
  };
  return (
    <>
      {props.entete(<ActionsCarte onSupprimer={props.onSupprimer} repliees={props.repliees} />)}
      <div class="carte-corps flux">
        <div class="flux-defile">
          <Show when={q()} fallback={<p class="muted">Cette question n'attend plus de réponse.</p>}>
            {(x) => <QuestionFlux sync={props.sync} question={x()} />}
          </Show>
        </div>
      </div>
    </>
  );
}
