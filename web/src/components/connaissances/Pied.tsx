// Le bas de la carte Connaissances : ce que l'index contient, ce qu'il a
// écarté, et de quoi chercher aussi par le sens.

import { For, Show, createEffect, createResource, createSignal } from "solid-js";

import { api } from "../../api";
import { type EtatConnaissances, modeleSens, phraseEcart, phraseEtat, phraseSens, totalEcartes } from "../../connaissances";
import { formatSize } from "../../voix";
import MenuBouton, { GesteMenu } from "../MenuBouton";
import ModeleSens from "../ModeleSens";
import { tr } from "../../langues/langue";

export default function Pied(props: {
  etat: EtatConnaissances;
  seule: boolean;
  onRefaire: () => void;
  onRegler: (reglage: string) => void;
}) {
  const [ouvert, setOuvert] = createSignal<"ecartes" | "sens" | null>(null);
  const basculer = (v: "ecartes" | "sens") => setOuvert((o) => (o === v ? null : v));
  const ecartes = () => totalEcartes(props.etat);
  const manque = () => props.etat.sens === "absent" || props.etat.sens === "installation";
  // Ce Binome a-t-il un modèle à proposer ? Sinon, pas de bouton.
  const [modele] = createResource(manque, () => api.voix().then((v) => modeleSens(v.models), () => undefined));
  // Le volet se ferme quand il n'a plus rien à dire.
  createEffect(() => {
    if ((ouvert() === "sens" && !manque()) || (ouvert() === "ecartes" && ecartes() === 0)) setOuvert(null);
  });
  return (
    <footer class="conn-pied">
      <Show when={ouvert() === "ecartes"}>
        <div class="conn-volet" role="group" aria-label={tr("Ce qui n'est pas dans l'index")}>
          <ul role="list">
            <For each={props.etat.ecartes}>
              {(e) => <li>{phraseEcart(e)}</li>}
            </For>
          </ul>
          <button class="court" onClick={() => props.onRegler(tr("Dossiers et motifs écartés de la recherche"))}>{tr("Choisir ce qui est écarté")}</button>
        </div>
      </Show>
      <Show when={ouvert() === "sens"}>
        <div class="conn-volet" role="group" aria-label={tr("Recherche par le sens")}>
          <p>{tr("Un petit modèle trouve aussi un passage qui dit la même chose avec d'autres mots. Il se télécharge une fois ; rien ne quitte ensuite ce PC.")}</p>
          <ModeleSens />
        </div>
      </Show>
      <div class="code-pied">
        <span role="status" title={`${phraseEtat(props.etat)}, ${phraseSens(props.etat)}`}>
          {phraseEtat(props.etat)}
          <Show when={props.etat.passages > 0}> · {phraseSens(props.etat)}</Show>
        </span>
        <span class="code-pied-gestes">
          <Show when={ecartes() > 0}>
            <button class="court discret" aria-expanded={ouvert() === "ecartes"} onClick={() => basculer("ecartes")}>
              {ecartes().toLocaleString("fr-FR")} écarté{ecartes() > 1 ? "s" : ""}
            </button>
          </Show>
          <Show when={manque() && modele.latest}>
            {(m) => (
              <button
                class="court"
                aria-expanded={ouvert() === "sens"}
                title={tr("{name}, {formatSize}, licence {license}", { name: m().name, formatSize: formatSize(m().size), license: m().license })}
                onClick={() => basculer("sens")}
              >
                {props.etat.sens === "installation" ? tr("Installation…") : tr("Chercher aussi par le sens")}
              </button>
            )}
          </Show>
          <MenuBouton icone="points" libelle={tr("Options de la recherche")} taille={16}>
            {(fermer) => (
              <>
                <Show when={!props.seule}>
                  <GesteMenu fermer={fermer} nom={tr("Refaire l'index")} agir={props.onRefaire} />
                </Show>
                <GesteMenu fermer={fermer} nom={tr("Réglages de la recherche")} agir={() => props.onRegler(tr("Recherche dans le projet"))} />
              </>
            )}
          </MenuBouton>
        </span>
      </div>
    </footer>
  );
}
