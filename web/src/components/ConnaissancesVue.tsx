// La carte Connaissances (docs/connaissances.md § 5) : chercher dans tout le
// projet, tenir sa mémoire. En bas, l'état de l'index.

import { type JSX, Match, Show, Switch, createEffect, createSignal, on, onCleanup, onMount, untrack } from "solid-js";

import { type EtatConnaissances, type Resultat, type VueConnaissances, citerResultat, garderVueConnaissances, vueConnaissancesGardee } from "../connaissances";
import { connaissancesApi } from "../connaissancesApi";
import { historiqueApi } from "../historique";
import { liaisonDe, ouvrirSource, raisonFermee } from "../liaisonCode";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import { Echec } from "./CodeDifference";
import { AvisCarte, creerAvis, retenirMolette, retenirTouche } from "./avisCarte";
import Conversation from "./connaissances/Conversation";
import Historique from "./connaissances/Historique";
import Memoire from "./connaissances/Memoire";
import Pied from "./connaissances/Pied";
import Recherche from "./connaissances/Recherche";
import "../code.css";
import "../fichier.css";
import "../connaissances.css";
import { tr } from "../langues/langue";

const ONGLETS = [
  { id: "chercher", nom: tr("Chercher") },
  { id: "memoire", nom: tr("Mémoire") },
  { id: "historique", nom: tr("ChatGPT et Claude") },
] as const;

/** L'attente avant de redemander où en est l'index. */
const RELIRE_MS = 2_000;

export default function ConnaissancesVue(props: {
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
  const api = connaissancesApi(sync.projectId);
  const histo = historiqueApi(sync.projectId);
  const liaison = liaisonDe(sync);
  const avis = creerAvis();
  const [vue, setVue] = createSignal<VueConnaissances>(vueConnaissancesGardee(sync.projectId, props.id));
  const changer = (plus: Partial<VueConnaissances>) => {
    setVue((v) => ({ ...v, ...plus }));
    garderVueConnaissances(sync.projectId, props.id, vue());
  };

  // ---- L'état de l'index, tel que le moteur l'annonce --------------------------

  const [etat, setEtat] = createSignal<EtatConnaissances | null>(null);
  const [panne, setPanne] = createSignal<string | null>(null);
  const lireEtat = async () => {
    setPanne(null);
    try {
      setEtat(await api.etat());
    } catch (e) {
      setPanne((e as Error).message);
    }
  };
  // Relu aussi au retour d'une coupure : ce qui a changé n'a pas été annoncé.
  createEffect(on(sync.status, (s) => s === "online" && void lireEtat()));
  onCleanup(
    sync.surConnaissances((m) => {
      setPanne(null);
      setEtat(m.etat);
    }),
  );
  // Un travail fini aussitôt ne s'annonce pas : tant qu'il en reste, on redemande.
  createEffect(() => {
    if (!etat()?.reste || sync.status() !== "online") return;
    const t = setTimeout(() => void lireEtat(), RELIRE_MS);
    onCleanup(() => clearTimeout(t));
  });
  const refaire = async () => {
    try {
      setEtat(await api.refaire());
    } catch (e) {
      avis.echouer(e);
    }
  };

  // ---- Aller à la source -------------------------------------------------------

  const [noteVisee, setNoteVisee] = createSignal<{ n: number; id: string } | null>(null);
  const viserNote = (id: string) => {
    changer({ onglet: "memoire" });
    setNoteVisee((v) => ({ n: (v?.n ?? 0) + 1, id }));
  };
  /** La conversation importée qu'on relit, et l'onglet où revenir. */
  const [lue, setLue] = createSignal<{ id: string; message: number; depuis: VueConnaissances["onglet"] } | null>(null);
  const relire = (id: string, message: number) => {
    setLue({ id, message, depuis: vue().onglet });
    changer({ onglet: "historique" });
  };
  const choisir = (onglet: VueConnaissances["onglet"]) => {
    setLue(null);
    changer({ onglet });
  };
  const ouvrir = (r: Resultat) => {
    const raison = raisonFermee(sync, r);
    if (raison) return avis.dire(raison);
    avis.effacer();
    if (r.type === "memoire") viserNote(r.cible!);
    else if (r.type === "conversation") relire(r.cible!, r.page ?? 1);
    else ouvrirSource(sync, r);
  };
  // La palette demande une note à cette carte.
  createEffect(() => {
    const voulue = liaison.noteVoulue();
    if (voulue?.carte !== props.id) return;
    untrack(() => {
      liaison.montrerNote(null);
      viserNote(voulue.id);
    });
  });

  createEffect(() => {
    const voulue = liaison.conversationVoulue();
    if (voulue?.carte !== props.id) return;
    untrack(() => {
      liaison.montrerConversation(null);
      relire(voulue.id, voulue.message);
    });
  });

  const aViser = () => liaison.aChercher() === props.id;
  createEffect(() => aViser() && untrack(() => changer({ onglet: "chercher" })));
  // Quitter la mémoire oublie la note visée : y revenir ne la remontre pas.
  createEffect(() => vue().onglet !== "memoire" && setNoteVisee(null));

  let onglets!: HTMLDivElement;
  /** Les flèches passent d'un onglet à l'autre, focus compris. */
  const touche = (e: KeyboardEvent) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    const pas = e.key === "ArrowRight" ? 1 : ONGLETS.length - 1;
    choisir(ONGLETS[(ONGLETS.findIndex((o) => o.id === vue().onglet) + pas) % ONGLETS.length].id);
    onglets.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
  };
  let corps!: HTMLDivElement;
  onMount(() => {
    corps.addEventListener("keydown", retenirTouche);
    corps.addEventListener("wheel", retenirMolette, { passive: true });
  });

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
      <div class="carte-corps code connaissances" ref={corps}>
        <div class="code-haut">
          <div
            class="code-onglets"
            role="tablist"
            aria-label={tr("Connaissances")}
            ref={(e) => {
              onglets = e;
              e.addEventListener("keydown", touche);
            }}
          >
            {ONGLETS.map((o) => (
              <button
                role="tab"
                aria-selected={vue().onglet === o.id}
                tabindex={vue().onglet === o.id ? 0 : -1}
                onClick={() => choisir(o.id)}
              >
                {o.nom}
              </button>
            ))}
          </div>
        </div>
        <AvisCarte a={avis} />
        <Switch fallback={<p class="code-attente conn-corps">{tr("Chargement…")}</p>}>
          <Match when={vue().onglet === "memoire"}>
            <Memoire sync={sync} avis={avis} viser={noteVisee()} />
          </Match>
          <Match when={vue().onglet === "historique"}>
            <Show when={lue()} fallback={<Historique api={histo} avis={avis} seule={sync.readOnly()} enLigne={sync.status() === "online"} onLire={(f) => relire(String(f.id), 1)} />}>
              {(l) => <Conversation api={histo} viser={l()} onRetour={() => choisir(l().depuis)} />}
            </Show>
          </Match>
          <Match when={panne()}>{(p) => <div class="conn-corps"><Echec texte={p()} onReessayer={() => void lireEtat()} /></div>}</Match>
          <Match when={etat()}>
            {(e) => (
              <Recherche
                sync={sync}
                api={api}
                etat={e()}
                vue={vue()}
                onVue={changer}
                aViser={aViser()}
                onVise={() => liaison.chercherDans(null)}
                onOuvrir={ouvrir}
                onCiter={props.agents.length > 0 ? (r) => liaison.citer(citerResultat(r)) : undefined}
                onAllumer={() => liaison.regler("Recherche dans le projet")}
              />
            )}
          </Match>
        </Switch>
        <Show when={vue().onglet === "chercher" && !panne() && etat()?.actif && etat()}>
          {(e) => <Pied etat={e()} seule={sync.readOnly()} onRefaire={() => void refaire()} onRegler={liaison.regler} />}
        </Show>
      </div>
    </>
  );
}
