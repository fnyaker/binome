// L'onglet « ChatGPT et Claude » : importer ses anciennes conversations, voir ce
// qui l'est déjà, et les relire (docs/historique.md).

import { For, Show, createEffect, createSignal, on, onMount } from "solid-js";

import { type Fiche, type HistoriqueApi, type Importe, PAR_PAGE, SERVICES, direBilan, direService, nomService } from "../../historique";
import { ilYA } from "../../quand";
import { Confirmer } from "../Champs";
import { ChoixFichier } from "../ChoixFichier";
import { Echec } from "../CodeDifference";
import Icone from "../Icone";
import type { creerAvis } from "../avisCarte";
import "../../echange.css";
import { tr, trn } from "../../langues/langue";

export default function Historique(props: {
  api: HistoriqueApi;
  avis: ReturnType<typeof creerAvis>;
  /** Le projet se lit seulement. */
  seule: boolean;
  enLigne: boolean;
  onLire: (f: Fiche) => void;
}) {
  const { avis } = props;
  const [services, setServices] = createSignal<Importe[] | null>(null);
  const [liste, setListe] = createSignal<Fiche[]>([]);
  const [encore, setEncore] = createSignal(false);
  const [panne, setPanne] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const [ouvert, setOuvert] = createSignal(false);
  const [echecs, setEchecs] = createSignal<string[]>([]);

  const relire = async () => {
    setPanne(null);
    try {
      const [s, l] = await Promise.all([props.api.services(), props.api.liste(0)]);
      setListe(l);
      setEncore(l.length === PAR_PAGE);
      setServices(s);
    } catch (e) {
      setPanne((e as Error).message);
    }
  };
  onMount(() => void relire());
  createEffect(on(() => props.enLigne, (ici) => ici && panne() && void relire(), { defer: true }));

  const suite = async () => {
    try {
      const l = await props.api.liste(liste().length);
      setListe((avant) => [...avant, ...l]);
      setEncore(l.length === PAR_PAGE);
    } catch (e) {
      avis.echouer(e);
    }
  };
  const importer = async (fichiers: File[]) => {
    setOccupe(true);
    setEchecs([]);
    const { bilan, echecs } = await props.api.importer(fichiers);
    setOccupe(false);
    setEchecs(echecs);
    const dit = direBilan(bilan);
    if (dit) avis.dire(dit);
    if (echecs.length === 0) setOuvert(false);
    await relire();
  };
  /** Un geste du moteur, puis ce qu'il en reste. */
  const faire = async (geste: Promise<void>, dit: string) => {
    try {
      await geste;
      avis.dire(dit);
    } catch (e) {
      avis.echouer(e);
    }
    await relire();
  };

  const Import = () => (
    <div class="histo-import">
      <p>{tr("Demande ton archive au service. Il t'envoie un lien par e-mail ; choisis ici le fichier reçu, sans le décompresser.")}</p>
      <ul role="list">
        <For each={SERVICES}>
          {(s) => (
            <li>
              <strong>{s.nom}</strong> <span>{s.chemin}</span>{" "}
              <a href={s.aide} target="_blank" rel="noopener noreferrer">{tr("Aide de {nom}", { nom: s.nom })}</a>
            </li>
          )}
        </For>
      </ul>
      <ChoixFichier accepte=".zip,.json" occupe={occupe()} enCours={tr("Import en cours…")} onFichiers={(f) => void importer(f)} />
      <Show when={echecs().length > 0}>
        <div class="error small" role="alert">
          <For each={echecs()}>{(e) => <p>{e}</p>}</For>
        </div>
      </Show>
      <p class="muted small">{tr("Tout reste dans ce projet. Les agents ne les lisent que si tu le permets ensuite.")}</p>
    </div>
  );

  return (
    <div class="conn-corps histo">
      <Show when={panne()}>{(p) => <Echec texte={p()} onReessayer={() => void relire()} />}</Show>
      <Show when={!panne() && !services()}>
        <p class="code-attente">{tr("Chargement…")}</p>
      </Show>
      <Show when={!panne() && services()}>
        {(s) => (
          <Show
            when={s().length > 0}
            fallback={
              <Show when={!props.seule} fallback={<p class="code-attente">{tr("Aucune conversation importée.")}</p>}>
                <div class="histo-vide">
                  <h4>{tr("Retrouve tes anciennes conversations")}</h4>
                  <Import />
                </div>
              </Show>
            }
          >
            <div class="histo-services">
              <ul role="list">
                <For each={s()}>
                  {(i) => (
                    <li>
                      <span class="histo-nom">
                        <strong>{nomService(i.service)}</strong>
                        <span class="muted small" title={tr("Importé {ilYA}", { ilYA: ilYA(i.importe, Date.now()) })}>
                          {direService(i)}
                        </span>
                      </span>
                      <label class="histo-agents">
                        <input
                          type="checkbox"
                          checked={i.agents}
                          disabled={props.seule}
                          onChange={(e) => {
                            const oui = e.currentTarget.checked;
                            const dit = oui ? tr("Les agents de ce projet peuvent les lire.") : tr("Les agents ne les lisent plus.");
                            void faire(props.api.ouvrirAuxAgents(i.service, oui), dit);
                          }}
                        />
                        {tr("Lisibles par les agents")}
                      </label>
                      <Show when={!props.seule}>
                        <Confirmer
                          nom={tr("Effacer")}
                          confirme={tr("Effacer pour de bon")}
                          titre={tr("Effacer les conversations de {nomService}", { nomService: nomService(i.service) })}
                          onOui={() => void faire(props.api.effacer(i.service), tr("C'est effacé. Les sauvegardes déjà faites les gardent encore."))}
                        />
                      </Show>
                    </li>
                  )}
                </For>
              </ul>
              <Show when={!props.seule}>
                <button class="court" aria-expanded={ouvert()} onClick={() => setOuvert((o) => !o)}>
                  <Icone nom="plus" taille={14} />
                  {tr("Importer une archive")}
                </button>
              </Show>
            </div>
            <Show when={ouvert() && !props.seule}>
              <Import />
            </Show>
            <ul class="conn-liste" role="list" aria-label={tr("Conversations importées")}>
              <For each={liste()}>
                {(f) => (
                  <li class="conn-resultat">
                    <button class="conn-ouvrir" onClick={() => props.onLire(f)}>
                      <Icone nom="fil" taille={16} />
                      <span class="conn-titre">{f.titre || tr("Sans titre")}</span>
                      <span class="conn-place">
                        {[nomService(f.service), f.modifie && ilYA(f.modifie, Date.now()), trn(f.messages, "{n} message", "{n} messages")].filter(Boolean).join(" · ")}
                      </span>
                    </button>
                  </li>
                )}
              </For>
              <Show when={encore()}>
                <li class="histo-suite">
                  <button class="court" onClick={() => void suite()}>{tr("Afficher plus")}</button>
                </li>
              </Show>
            </ul>
          </Show>
        )}
      </Show>
    </div>
  );
}
