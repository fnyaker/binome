// La bibliothèque des modèles de cartes et de canevas (docs/modeles.md § 5).

import { For, Show, createSignal } from "solid-js";

import { type ModeleInfo, api } from "../api";
import { errorText } from "../dossiers";
import { partager } from "../echange";
import { doigt } from "../ecran";
import { aToi, chercherModeles, iconeModele, parNiveau } from "../modeles";
import Icone from "./Icone";
import Modal from "./Modal";
import OuvrirPartage from "./OuvrirPartage";
import { tr } from "../langues/langue";

export default function Bibliotheque(props: {
  projet: string;
  modeles: ModeleInfo[];
  onPoser: (m: ModeleInfo) => Promise<void>;
  onChange: () => unknown;
  onClose: () => void;
}) {
  const [erreur, setErreur] = createSignal<string | null>(null);
  // Effacer un modèle ne se rattrape pas : le bouton demande une seconde fois.
  const [aEffacer, setAEffacer] = createSignal<ModeleInfo | null>(null);
  const [cherche, setCherche] = createSignal("");
  const trouves = () => parNiveau(chercherModeles(props.modeles, cherche()));
  const [ouvrir, setOuvrir] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    setOccupe(true);
    try {
      await f();
    } catch (e) {
      setErreur(errorText(e));
    }
    setOccupe(false);
  };
  const effacer = (m: ModeleInfo) => {
    if (aEffacer() !== m) return setAEffacer(m);
    void agir(async () => {
      await api.modeles.effacer(props.projet, m);
      await props.onChange();
    });
  };
  return (
    <Modal
      title={tr("Modèles")}
      wide
      onClose={props.onClose}
      pied={
        <button onClick={() => setOuvrir(true)}>
          <Icone nom="dossier" taille={16} />
          {tr("Ouvrir un fichier partagé…")}
        </button>
      }
    >
      <input
        type="search"
        class="bibliotheque-cherche"
        aria-label={tr("Chercher un modèle")}
        placeholder={tr("Chercher un modèle")}
        // Au doigt, le clavier couvrirait les modèles.
        autofocus={!doigt()}
        value={cherche()}
        onInput={(e) => setCherche(e.currentTarget.value)}
        onKeyDown={(e) => {
          const premier = trouves()[0]?.modeles[0];
          if (e.key !== "Enter" || !cherche().trim() || !premier || occupe()) return;
          e.preventDefault();
          void agir(() => props.onPoser(premier));
        }}
      />
      <Show when={erreur()}>
        <p class="error" role="alert">
          {erreur()}
        </p>
      </Show>
      <For each={trouves()} fallback={<p class="muted" role="status">{tr("Aucun modèle ne correspond.")}</p>}>
        {(g) => (
          <section class="bibliotheque">
            <h3 class="etiquette">{g.titre}</h3>
            <ul role="list">
              <For each={g.modeles}>
                {(m) => (
                  <li>
                    <span class="modele-icone">
                      <Icone nom={iconeModele(m)} taille={20} />
                    </span>
                    <div class="modele-texte">
                      <strong>{m.nom}</strong>
                      <p class="muted small">{m.description}</p>
                    </div>
                    <div class="modele-pied">
                      <span class="muted small mono">
                        {m.canevas ? tr("canevas · version {version}", { version: m.version }) : tr("carte · version {version}", { version: m.version })}
                      </span>
                      <Show when={aToi(m)}>
                        <button
                          class="icon"
                          aria-label={tr("Partager {nom}", { nom: m.nom })}
                          title={tr("Partager dans un fichier")}
                          disabled={occupe()}
                          onClick={() => agir(() => partager(m.nom, { projet: props.projet, modeles: [{ niveau: m.niveau, id: m.id }] }))}
                        >
                          <Icone nom="telecharger" taille={16} />
                        </button>
                        <button
                          class={aEffacer() === m ? "danger" : "discret"}
                          aria-label={`${aEffacer() === m ? tr("Effacer pour de bon") : tr("Effacer")} ${m.nom}`}
                          disabled={occupe()}
                          onClick={() => effacer(m)}
                          onBlur={() => setAEffacer(null)}
                        >
                          {aEffacer() === m ? tr("Effacer pour de bon") : tr("Effacer")}
                        </button>
                      </Show>
                      <button disabled={occupe()} aria-label={tr("Poser {nom}", { nom: m.nom })} onClick={() => agir(() => props.onPoser(m))}>{tr("Poser")}</button>
                    </div>
                  </li>
                )}
              </For>
            </ul>
          </section>
        )}
      </For>
      <Show when={ouvrir()}>
        <OuvrirPartage projet={props.projet} onGarde={props.onChange} onClose={() => setOuvrir(false)} />
      </Show>
    </Modal>
  );
}
