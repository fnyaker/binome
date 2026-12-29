import { type Accessor, Show, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount, untrack } from "solid-js";

import { type ProjectAgent, api } from "../api";
import type { ChatMessage } from "../chat";
import { errorText } from "../dossiers";
import { jouer, ouvrirHautParleur } from "../hautParleur";
import { type ALire, type EnLecture, Lecteur, aLire, aSuivre, ecrit, modeDe } from "../lecture";
import { microTenu } from "../micro";
import { REGLAGES_CHANGES } from "../securite";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";
import PropositionModele from "./PropositionModele";
import { tr } from "../langues/langue";

export interface Lecture {
  /** Le message qui se lit, et sa phrase. */
  enCours: Accessor<EnLecture | null>;
  /** Ce message a son bouton « Lire ». */
  permise: (m: ChatMessage) => boolean;
  lire: (m: ChatMessage) => void;
  arreter: () => void;
  avis: Accessor<string | null>;
  oublierAvis: () => void;
  /** Il manque une voix : la proposition d'en installer une. */
  manque: Accessor<boolean>;
  fermerManque: (installee: boolean) => void;
  /** La conversation vocale est ouverte et lit les réponses. */
  reponses: Accessor<boolean>;
  setReponses: (oui: boolean) => void;
  /** L'humain parle dans la conversation vocale. */
  setParole: (oui: boolean) => void;
}

/** Plus rien ne s'y écrira. */
const ecritJusquAuBout = (m: ChatMessage) => m.status !== "streaming";

/** La lecture à voix haute du projet ouvert (docs/lecture.md). */
export function creerLecture(p: { sync: ProjectSync; agents: () => ProjectAgent[] }): Lecture {
  const { sync } = p;
  const [status, { refetch }] = createResource(() => api.voix(sync.projectId).catch(() => undefined));
  const [enCours, setEnCours] = createSignal<EnLecture | null>(null);
  const [avis, setAvis] = createSignal<string | null>(null);
  const [manque, setManque] = createSignal(false);
  const [reponses, setReponses] = createSignal(false);
  const [parole, setParole] = createSignal(false);
  const parle = createMemo(() => parole() || microTenu() === "dictee");

  /** Les messages déjà mis en lecture ou tus : ils ne partent plus tout seuls. */
  const vus = new Set<string>();
  /** Le dernier message que l'humain a demandé au bouton. */
  let demande: ChatMessage | null = null;

  const mode = (agent: string) => {
    const projet = status.latest?.settings.speech ?? "off";
    return modeDe(projet, p.agents().find((a) => a.id === agent));
  };
  const seLitSeul = (agent: string) => {
    const m = mode(agent);
    return !parle() && (m === "auto" || (m === "button" && reponses()));
  };
  const enFile = (m: ChatMessage): ALire => ({
    id: m.id,
    agent: m.authorKind === "agent" ? m.authorId : null,
    auteur: m.authorName,
    phrases: aLire(m, ecritJusquAuBout(m)),
    fini: ecritJusquAuBout(m),
  });
  const toutVu = () => {
    for (const m of sync.chat().messages) vus.add(m.id);
  };

  const lecteur = new Lecteur({
    lire: (texte, agent, signal) => api.lireVoix({ projet: sync.projectId, agent, texte }, signal),
    jouer,
    change: setEnCours,
    echec: async (e) => {
      untrack(toutVu);
      const demandee = demande !== null;
      const st = await refetch();
      // Aucune voix : au bouton, de quoi en installer une.
      if (st?.voices.length === 0 && demandee) return setManque(true);
      setAvis(st?.voices.length === 0 ? tr("Aucune voix sur ce PC : appuie sur « Lire » à côté d'un message pour en installer une.") : errorText(e));
    },
  });

  const arreter = () => {
    lecteur.arreter();
    demande = null;
    untrack(toutVu);
  };
  const lire = (m: ChatMessage) => {
    setAvis(null);
    setManque(false);
    // Le clic autorise le son, même si la phrase met du temps à venir.
    ouvrirHautParleur().catch(() => {});
    arreter();
    const a = enFile(m);
    if (a.fini && a.phrases.length === 0) return setAvis(tr("Ce message n'a rien à lire."));
    demande = m;
    lecteur.lire(a);
  };

  // Ce qui était là à l'ouverture du projet ne se lit pas tout seul.
  createEffect(on(createMemo(() => sync.chat().loaded), (loaded) => loaded && untrack(toutVu)));

  // Ce qui s'écrit rejoint la lecture au fil de l'eau.
  createEffect(() => {
    const { messages, loaded } = sync.chat();
    if (!loaded || status.latest === undefined) return;
    const suivis = new Set(aSuivre(messages, sync.actor.id, seLitSeul));
    for (const m of messages) {
      if (lecteur.a(m.id)) {
        // L'agent arrêté se tait aussi.
        if (m.status === "cancelled" && demande?.id !== m.id) return arreter();
        lecteur.ajouter(enFile(m));
      } else if (suivis.has(m) && !vus.has(m.id)) {
        const a = enFile(m);
        if (a.phrases.length > 0) {
          vus.add(m.id);
          demande = null;
          setAvis(null);
          lecteur.ajouter(a);
        }
      }
      if (ecritJusquAuBout(m)) vus.add(m.id);
    }
  });
  createEffect(() => parle() && arreter());

  const surSaisie = (e: Event) => ecrit(e.target) && enCours() && arreter();
  const auto = () => reponses() || (status.latest && p.agents().some((a) => mode(a.id) === "auto"));
  /** Un geste ouvre le haut-parleur avant la première réponse. */
  const surGeste = () => void (auto() && ouvrirHautParleur().catch(() => {}));
  const relire = () => void refetch();
  onMount(() => {
    document.addEventListener("input", surSaisie, true);
    document.addEventListener("click", surGeste, true);
    document.addEventListener("keydown", surGeste, true);
    window.addEventListener(REGLAGES_CHANGES, relire);
  });
  onCleanup(() => {
    document.removeEventListener("input", surSaisie, true);
    document.removeEventListener("click", surGeste, true);
    document.removeEventListener("keydown", surGeste, true);
    window.removeEventListener(REGLAGES_CHANGES, relire);
    lecteur.arreter();
  });

  return {
    enCours,
    permise: (m) => m.text.trim() !== "" && mode(m.authorKind === "agent" ? m.authorId : "") !== "off",
    lire,
    arreter,
    avis,
    oublierAvis: () => setAvis(null),
    manque,
    fermerManque: (installee) => {
      setManque(false);
      if (installee && demande) lire(demande);
    },
    reponses,
    setReponses: (oui) => {
      setReponses(oui);
      if (!oui) arreter();
    },
    setParole,
  };
}

/** Le bouton d'un message : le lire, ou se taire. */
export function BoutonLire(props: { l: Lecture; m: ChatMessage }) {
  const lu = () => props.l.enCours()?.id === props.m.id;
  const dit = () => (lu() ? tr("Arrêter la lecture") : tr("Lire le message"));
  return (
    <Show when={props.l.permise(props.m)}>
      <button
        class="icon lire"
        classList={{ pret: !lu() }}
        aria-label={dit()}
        title={dit()}
        onClick={() => (lu() ? props.l.arreter() : props.l.lire(props.m))}
      >
        <Icone nom={lu() ? "stop" : "lecture"} taille={14} />
      </button>
    </Show>
  );
}

/** Ce qui se lit, et de quoi se taire ; sinon ce qui a empêché de lire. La
 * phrase n'est pas annoncée au lecteur d'écran : elle se lit déjà. */
export function BarreLecture(props: { l: Lecture; projectId: string }) {
  const l = props.l;
  let barre: HTMLDivElement | undefined;
  createEffect(on(l.manque, (m) => m && queueMicrotask(() => barre?.querySelector("button")?.focus()), { defer: true }));
  return (
    <div class="lecture-place" ref={barre}>
      <Show when={l.enCours()}>
        {(e) => (
          <div class="lecture-barre" role="group" aria-label={tr("Lecture à voix haute")}>
            <Icone nom="voix" taille={16} />
            <span class="lecture-texte">
              <strong>{e().auteur}</strong> <span class="muted">{e().phrase ?? "…"}</span>
            </span>
            <button class="ghost small" aria-label={tr("Arrêter la lecture")} onClick={l.arreter}>{tr("Arrêter")}</button>
          </div>
        )}
      </Show>
      <Show when={!l.enCours() && l.avis()}>
        <div class="lecture-barre">
          <p class="lecture-avis error small" role="alert">
            {l.avis()}
          </p>
          <button class="icon" aria-label={tr("Fermer l'avis")} title={tr("Fermer")} onClick={l.oublierAvis}>
            <Icone nom="fermer" taille={16} />
          </button>
        </div>
      </Show>
      <Show when={l.manque()}>
        <PropositionModele
          projectId={props.projectId}
          but="lire"
          onFermer={() => l.fermerManque(false)}
          onPret={() => l.fermerManque(true)}
        />
      </Show>
    </div>
  );
}
