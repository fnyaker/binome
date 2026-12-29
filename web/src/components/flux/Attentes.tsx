// Ce que les flux attendent de l'humain, dans la conversation (et au pouce, sur
// téléphone) : une question à remplir, un flux d'agent à relire.

import { For } from "solid-js";

import { listerFlux } from "../../flux/modele";
import { questions } from "../../flux/recits";
import type { ProjectSync } from "../../sync";
import QuestionFlux from "./Question";
import { fragments, tr } from "../../langues/langue";

export default function AttentesFlux(props: { sync: ProjectSync; onVoir: (flux: string) => void; onVoirApercu: (carte: string) => void }) {
  const cles = () => questions(props.sync.flux()).map((q) => `${q.execution} ${q.etape} ${q.debut}`);
  return (
    <>
      <For each={cles()}>
        {(cle) => {
          // La saisie en cours reste quand une autre question arrive.
          const q = questions(props.sync.flux()).find((x) => `${x.execution} ${x.etape} ${x.debut}` === cle)!;
          return <QuestionFlux sync={props.sync} question={q} repliee onVoirApercu={props.onVoirApercu} />;
        }}
      </For>
      <For each={listerFlux(props.sync.state).filter((f) => f.aValider).map((f) => f.id)}>
        {(id) => {
          const f = () => listerFlux(props.sync.state).find((x) => x.id === id);
          return (
            <div class="permission-card avis-card" role="group" aria-label={tr("Flux à relire")}>
              <span>
                <For each={fragments(tr("<b>{auteur}</b> a écrit le flux « {flux} ». Il ne tournera qu'une fois relu.", { auteur: f()?.auteurNom || tr("Un agent"), flux: f()?.nom }))}>{(x) => (x.balise ? <strong>{x.texte}</strong> : x.texte)}</For>
              </span>
              <button class="small primary" onClick={() => props.onVoir(id)}>{tr("Relire||vérifier")}</button>
            </div>
          );
        }}
      </For>
    </>
  );
}
