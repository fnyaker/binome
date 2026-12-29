import { For, Match, Show, Switch, createResource, createSignal } from "solid-js";

import { CardNetwork, type ProjectOptions, Settings, api, localActor, setLocalName } from "../api";
import { MODES_RESEAU_CARTES } from "../cartes/droits";
import { errorText } from "../dossiers";
import { AIDE_COMMANDES, AIDE_DEMANDEES, AIDE_FAMILLES } from "../permissions";
import { APPLIS_GRAPHIQUES, DEPARTS_TESTS, DOSSIERS_DE_TRAVAIL, MODES_APPROBATION, MODES_OPTIONS } from "../heritage";
import { MODES_NAVIGATEUR, MODES_RESEAU } from "../reseau";
import { moi, relireMoi } from "../moi";
import { rubriquesApplication } from "../rubriques";
import { APPROVAL_KINDS, REGLAGES_CHANGES, permissionLabel } from "../securite";
import {
  CONTAINER_CHOICES,
  THEME_CHOICES,
  applyTheme,
  containerStatus,
  creerRelecture,
  enSerie,
  withBusRate,
  withContainers,
  withDropFolder,
  withObservationDelay,
  withRelayLimit,
  withSubagentLimit,
} from "../settings";
import { definirAccents } from "../theme/accent";
import AccentField from "./AccentField";
import AccesSection from "./AccesSection";
import MachinesSection from "./MachinesSection";
import AppareilSection from "./AppareilSection";
import CapturesSection from "./CapturesSection";
import ApprentissageSection from "./ApprentissageSection";
import ConnaissancesSection from "./ConnaissancesSection";
import ChampSecours, { AIDE_SECOURS } from "./ChampSecours";
import ChampBudget, { AIDE_BUDGET } from "./ChampBudget";
import ChampConsigne, { AIDE_CONSIGNE } from "./ChampConsigne";
import { AIDE_RACCOURCI, Choix, Familles, Motifs, Nombre, Raccourci } from "./Champs";
import DiagnosticSection from "./DiagnosticSection";
import { AIDE_DIAGNOSTICS, AIDE_TERMINAL_PC } from "../terminal";
import ChampLangue from "./ChampLangue";
import ChampIdentite, { AIDE_IDENTITE } from "./ChampIdentite";
import JournalTechnique from "./JournalTechnique";
import EntretienSection from "./EntretienSection";
import CratesRust, { AIDE_CRATES } from "./CratesRust";
import FluxSection from "./FluxSection";
import FoldersSection from "./FoldersSection";
import HarnessSection, { suivreHarness } from "./HarnessSection";
import Ligne, { Groupe } from "./Ligne";
import LimitField from "./LimitField";
import Modal from "./Modal";
import { DomainesField, ListesReseau } from "./Reseau";
import Rubriques from "./Rubriques";
import PluginsSection from "./PluginsSection";
import RaccourcisSection from "./RaccourcisSection";
import SauvegardesSection from "./SauvegardesSection";
import RolesSection from "./RolesSection";
import ModelesImageSection from "./ModelesImageSection";
import SecretsSection from "./SecretsSection";
import ServeursMcpSection from "./ServeursMcpSection";
import ServicesSection from "./ServicesSection";
import VoixSection from "./VoixSection";

const THEMES = THEME_CHOICES.map((c) => ({ valeur: c.value, libelle: c.label }));
/** Les demandes qui peuvent aussi se refuser d'office. */
const DEMANDES_A_PART = [
  { cle: "projectOptions", nom: permissionLabel("projectOptions") },
  { cle: "projectMethods", nom: permissionLabel("projectMethod") },
  { cle: "sharedMethods", nom: permissionLabel("sharedMethod") },
] as const;
const CONTENEURS = CONTAINER_CHOICES.map((c) => ({ valeur: c.value, libelle: c.label }));

/** Réglages de l'application, une rubrique à la fois (rubriques.ts). Tout
 * s'enregistre au changement ; un refus du moteur remet la valeur d'avant et
 * s'affiche. */
export default function SettingsDialog(props: {
  /** Le réglage ou la rubrique à montrer en ouvrant. */
  montrer?: string;
  onClose: () => void;
}) {
  const [settings, { mutate, refetch: reload }] = createResource(api.settings);
  const [harnesses, { refetch }] = createResource(api.harnesses);
  const [catalogue] = createResource(api.networkLists);
  // Lire une ressource en échec relance son erreur : elle s'affiche à sa place.
  const discovery = () => (harnesses.error ? undefined : harnesses());
  suivreHarness(discovery, refetch);
  const [me, setMe] = createSignal(localActor().name);
  const [enCours, setEnCours] = createSignal(0);
  const [erreur, setErreur] = createSignal<string | null>(null);
  // Un droit donné depuis l'ouverture de la page compte aussi.
  void relireMoi();

  // Un enregistrement à la fois : le moteur reçoit les changements dans l'ordre.
  const enregistrer = enSerie(api.saveSettings);
  const relecture = creerRelecture();
  const poser = (s: Settings) => {
    mutate(s);
    applyTheme(s.theme);
    definirAccents({ app: s.accent });
  };
  /** Enregistre ; rend le refus du moteur, ou `null`. Dans les deux cas,
   * l'écran reprend ce que le moteur a gardé (chemins normalisés compris). */
  const tenter = async (next: Settings): Promise<string | null> => {
    poser(next);
    setEnCours((n) => n + 1);
    let refus: string | null = null;
    try {
      await relecture.pendant(() => enregistrer(next));
      // Le bouton d'arrêt d'urgence suit le raccourci choisi.
      window.dispatchEvent(new CustomEvent(REGLAGES_CHANGES, { detail: next }));
      void refetch();
    } catch (e) {
      refus = errorText(e);
    }
    setEnCours((n) => n - 1);
    return refus;
  };
  const save = async (next: Settings) => {
    const refus = await tenter(next);
    setErreur(refus);
    if (refus !== null) await reprendre();
  };
  const reprendre = () => relecture.relire(api.settings, poser).catch(() => void reload());
  const saveVerifie = async (next: Settings): Promise<string | null> => {
    const refus = await tenter(next);
    setErreur(null);
    await reprendre();
    return refus;
  };

  /** Le dernier réglage que le moteur a refusé, montré sur sa ligne. */
  const [refus, setRefus] = createSignal<{ nom: string; texte: string } | null>(null);
  const refusDe = (nom: string) => (refus()?.nom === nom ? refus()!.texte : null);
  const regler = async (nom: string, next: Settings) => {
    const texte = await saveVerifie(next);
    setRefus(texte === null ? null : { nom, texte });
  };

  /** Les harness détectés et cochés. */
  const actifs = () => (discovery()?.harnesses ?? []).filter((h) => settings()?.harnesses[h.id]?.enabled ?? true);

  const general = (s: () => Settings) => (
    <Groupe>
      <Ligne nom="Ton nom">
        {(l) => (
          <input
            {...l}
            value={me()}
            onChange={(e) => {
              setLocalName(e.currentTarget.value);
              setMe(localActor().name);
            }}
          />
        )}
      </Ligne>
      <ChampLangue onChange={(language) => tenter({ ...s(), language })} />
      <Ligne nom="Thème">
        {(l) => <Choix {...l} valeur={s().theme} options={THEMES} onChange={(v) => save({ ...s(), theme: v as Settings["theme"] })} />}
      </Ligne>
      <AccentField label="Accent" inherit="Citron vert" value={s().accent} onChange={(accent) => save({ ...s(), accent })} />
    </Groupe>
  );

  const couts = (s: () => Settings) => (
    <Groupe>
      <Ligne nom="Budget" aide={`Ce que tous tes projets réunis peuvent dépenser. ${AIDE_BUDGET}`} large sansChamp>
        {() => <ChampBudget label="Budget de l'application" valeur={s().budget} onChange={(b) => save({ ...s(), budget: b ?? { period: "month" } })} />}
      </Ligne>
      <Ligne nom="Prévenir à partir de ($, 0 : jamais)" aide="Une seule fois, dans le fil, quand la dépense totale y arrive.">
        {(l) => <Nombre {...l} min={0} max={1_000_000} pas={0.01} valeur={s().costAlert / 100} onChange={(n) => save({ ...s(), costAlert: Math.round(n * 100) })} />}
      </Ligne>
      <Ligne
        nom="Mode économie à partir de (% de l'abonnement, 0 : jamais)"
        aide="Au-delà, les agents te répondent toujours, mais ce qu'ils se demandent entre eux attend le renouvellement."
      >
        {(l) => <Nombre {...l} min={0} max={100} valeur={s().economyAt} onChange={(economyAt) => save({ ...s(), economyAt })} />}
      </Ligne>
      <Ligne nom="Reprendre seul au renouvellement de l'abonnement" aide="Sinon, c'est toi qui dis de reprendre.">
        {(l) => <input {...l} type="checkbox" checked={s().economyResume} onChange={(e) => save({ ...s(), economyResume: e.currentTarget.checked })} />}
      </Ligne>
    </Groupe>
  );

  const agents = (s: () => Settings) => (
    <>
      <HarnessSection settings={s()} save={save} discovery={discovery()} relire={refetch} />
      <Show when={harnesses.error}>
        <p class="error small" role="alert">
          {errorText(harnesses.error)}
        </p>
      </Show>
      <Groupe titre="Travail des agents">
        <Ligne nom="Consigne des agents" aide={AIDE_CONSIGNE} large>
          {(l) => (
            <ChampConsigne {...l} valeur={s().agentGuidance} onChange={(agentGuidance) => save({ ...s(), agentGuidance })} />
          )}
        </Ligne>
        <Ligne
          nom="Dossier de travail des agents"
          aide="Dans sa copie, un agent ne gêne ni les autres ni toi : son travail revient dans le projet quand tu l'acceptes, depuis la carte Code."
        >
          {(l) => (
            <Choix
              {...l}
              valeur={s().workspace}
              options={DOSSIERS_DE_TRAVAIL}
              onChange={(v) => save({ ...s(), workspace: v as Settings["workspace"] })}
            />
          )}
        </Ligne>
        <Ligne
          nom="Fichier réservé : se libère après (minutes sans nouvelles de l'agent, 0 : jamais)"
          aide="Un agent réserve ce qu'il change ; les autres le savent, et le fil te dit si l'un d'eux y écrit quand même."
        >
          {(l) => (
            <Nombre {...l} min={0} max={10_080} valeur={s().reserveMinutes} onChange={(reserveMinutes) => save({ ...s(), reserveMinutes })} />
          )}
        </Ligne>
        <Ligne nom="Relances d'un harness qui plante" aide="Ensuite, le modèle de secours s'il y en a un ; sinon l'agent s'arrête et te prévient.">
          {(l) => (
            <Nombre {...l} min={0} max={5} valeur={s().harnessRestarts} onChange={(harnessRestarts) => save({ ...s(), harnessRestarts })} />
          )}
        </Ligne>
        <Ligne nom="Modèles de secours" aide={AIDE_SECOURS} large sansChamp>
          {() => (
            <ChampSecours
              label="Modèles de secours"
              harness={actifs()}
              valeur={s().modelFallback}
              onChange={(modelFallback) => save({ ...s(), modelFallback })}
            />
          )}
        </Ligne>
        <Ligne nom="Retour au premier modèle (minutes, 0 : à la demande)">
          {(l) => (
            <Nombre
              {...l}
              min={0}
              max={10_080}
              valeur={s().fallbackReturn}
              onChange={(fallbackReturn) => save({ ...s(), fallbackReturn })}
            />
          )}
        </Ligne>
        <Ligne nom="Échanges entre agents avant pause">
          {(l) => <Nombre {...l} min={1} valeur={s().relayLimit} onChange={(n) => save(withRelayLimit(s(), n))} />}
        </Ligne>
        <Ligne nom="Sous-agents par agent">
          {(l) => <Nombre {...l} min={0} valeur={s().subagentLimit} onChange={(n) => save(withSubagentLimit(s(), n))} />}
        </Ligne>
        <Ligne nom="Délai des observations (ms)" aide="Calme attendu avant de prévenir l'agent.">
          {(l) => (
            <Nombre
              {...l}
              min={100}
              max={3_600_000}
              pas={100}
              valeur={s().observationDelay}
              onChange={(n) => save(withObservationDelay(s(), n))}
            />
          )}
        </Ligne>
      </Groupe>
      <Groupe titre="Versions montrées">
        <Ligne
          nom="Montrer une version avant tous les tests"
          aide="L'agent te montre l'application dès que l'essentiel marche. Rien n'est fini avant ton avis et des tests réussis."
        >
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().previewFirst}
              onChange={(e) => save({ ...s(), previewFirst: e.currentTarget.checked })}
            />
          )}
        </Ligne>
        <Ligne
          nom="Tests complets d'une version montrée"
          aide="La recette « tester » du projet, en arrière-plan, sur une copie du code. Elle s'arrête si tu rejettes la version."
        >
          {(l) => (
            <Choix
              {...l}
              valeur={s().previewTests}
              options={DEPARTS_TESTS}
              onChange={(v) => save({ ...s(), previewTests: v as Settings["previewTests"] })}
            />
          )}
        </Ligne>
        <Ligne nom="Versions montrées en attente de ton avis" aide="Au-delà, l'agent attend ta réponse avant de montrer autre chose.">
          {(l) => (
            <Nombre {...l} min={1} max={10} valeur={s().previewPending} onChange={(n) => save({ ...s(), previewPending: n })} />
          )}
        </Ligne>
        <Ligne
          nom="Te demander avant de retirer ou changer un test"
          aide="Une version dont des tests ont disparu n'est prête qu'une fois acceptée dans la carte Aperçu."
        >
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().testsGuard}
              onChange={(e) => save({ ...s(), testsGuard: e.currentTarget.checked })}
            />
          )}
        </Ligne>
        <Ligne
          nom="Minutes données à éprouver les tests d'une bonne version"
          aide="Binome glisse de petits défauts dans une copie du code changé, et signale ceux qu'aucun test ne voit. De lui-même en conteneur seulement ; 0 : seulement quand tu le demandes."
        >
          {(l) => (
            <Nombre {...l} min={0} max={120} valeur={s().defectMinutes} onChange={(n) => save({ ...s(), defectMinutes: n })} />
          )}
        </Ligne>
      </Groupe>
    </>
  );

  const securite = (s: () => Settings) => (
    <section class="securite">
      <Groupe titre="Droits des agents" aide="Pour tous les projets ; chaque projet et chaque agent peut les remplacer.">
        <Ligne nom="Outils de Binome" aide={AIDE_FAMILLES} large sansChamp>
          {() => <Familles label="Outils de Binome" retirees={s().toolsOff} onChange={(toolsOff) => save({ ...s(), toolsOff })} />}
        </Ligne>
        <Ligne nom="Commandes interdites" aide={AIDE_COMMANDES}>
          {(l) => <Motifs {...l} exemple="docker *" valeur={s().commandBlock} onChange={(commandBlock) => save({ ...s(), commandBlock })} />}
        </Ligne>
        <Ligne nom="Commandes toujours demandées" aide={AIDE_DEMANDEES}>
          {(l) => <Motifs {...l} exemple="git push" valeur={s().commandAsk} onChange={(commandAsk) => save({ ...s(), commandAsk })} />}
        </Ligne>
      </Groupe>
      <Groupe
        titre="Approbations"
        aide="Un accord donné « la première fois » est retenu par projet : il s'oublie dans les réglages du projet, «&nbsp;Comportement&nbsp;»."
      >
        <For each={APPROVAL_KINDS}>
          {(k) => (
            <Ligne nom={k.label} cle={`Approbation : ${k.label}`}>
              {(l) => (
                <Choix
                  {...l}
                  label={`Approbation : ${k.label}`}
                  valeur={s().approvals[k.kind] ?? "ask"}
                  options={MODES_APPROBATION}
                  onChange={(v) => save({ ...s(), approvals: { ...s().approvals, [k.kind]: v as "ask" } })}
                />
              )}
            </Ligne>
          )}
        </For>
        <For each={DEMANDES_A_PART}>
          {(d) => (
            <Ligne nom={d.nom} cle={`Approbation : ${d.nom}`}>
              {(l) => (
                <Choix
                  {...l}
                  label={`Approbation : ${d.nom}`}
                  valeur={s()[d.cle]}
                  options={MODES_OPTIONS}
                  onChange={(v) => save({ ...s(), [d.cle]: v as ProjectOptions })}
                />
              )}
            </Ligne>
          )}
        </For>
      </Groupe>
      <Groupe titre="Isolation des agents">
        <Ligne
          nom="Conteneurs"
          aide={<Show when={discovery()}>{(d) => <span class="container-status">{containerStatus(d().containerRuntimes)}</span>}</Show>}
        >
          {(l) => (
            <Choix
              {...l}
              valeur={s().containers}
              options={CONTENEURS}
              onChange={(v) => save(withContainers(s(), v as Settings["containers"]))}
            />
          )}
        </Ligne>
        <Ligne nom="Processeurs par conteneur">
          {(l) => (
            <LimitField
              {...l}
              label="Processeurs par conteneur"
              value={s().cpus}
              min={1}
              auto="Automatique (moitié des cœurs)"
              onChange={(cpus) => save({ ...s(), cpus })}
            />
          )}
        </Ligne>
        <Ligne nom="Mémoire par conteneur (Mo)">
          {(l) => (
            <LimitField
              {...l}
              label="Mémoire par conteneur"
              value={s().memory}
              min={64}
              auto="Automatique (4 Go)"
              onChange={(memory) => save({ ...s(), memory })}
            />
          )}
        </Ligne>
        <Ligne
          nom="Cœurs offerts aux conteneurs"
          aide="Pour tous les projets ensemble. Quand tout est pris, un agent ou une recette attend, et dit pourquoi."
        >
          {(l) => (
            <LimitField
              {...l}
              label="Cœurs offerts aux conteneurs"
              value={s().machineCores}
              min={1}
              auto="Automatique (le double des cœurs)"
              onChange={(machineCores) => save({ ...s(), machineCores })}
            />
          )}
        </Ligne>
        <Ligne nom="Mémoire offerte aux conteneurs (Mo)" aide="Pour tous les projets ensemble.">
          {(l) => (
            <LimitField
              {...l}
              label="Mémoire offerte aux conteneurs"
              value={s().machineMemory}
              min={1024}
              auto="Automatique (toute la mémoire)"
              onChange={(machineMemory) => save({ ...s(), machineMemory })}
            />
          )}
        </Ligne>
        <Ligne
          nom="Applications à fenêtre"
          aide="Une recette « ecran ». Sur ton bureau, elle voit ce que ton bureau laisse voir à ses fenêtres, micro compris."
        >
          {(l) => (
            <Choix
              {...l}
              valeur={s().graphicApps}
              options={APPLIS_GRAPHIQUES}
              onChange={(v) => save({ ...s(), graphicApps: v as Settings["graphicApps"] })}
            />
          )}
        </Ligne>
        <Ligne
          nom="Podman dans les conteneurs"
          aide="Un agent y lance ses propres conteneurs, sans droit de plus sur le PC. Il faut Podman, et une image plus lourde."
        >
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().nestedPodman}
              onChange={(e) => save({ ...s(), nestedPodman: e.currentTarget.checked })}
            />
          )}
        </Ligne>
        <Ligne
          nom="Un conteneur par projet"
          aide="À l'essai. Les agents, les recettes et les services d'un projet tournent ensemble dans un conteneur à lui. Il faut Podman 5 ou Docker 26, sans administrateur."
        >
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().projectContainer}
              onChange={(e) => save({ ...s(), projectContainer: e.currentTarget.checked })}
            />
          )}
        </Ligne>
        <Ligne
          nom="Barrière renforcée"
          aide="À l'essai, pour du code dont tu te méfies. Une faille de Linux ne suffit plus pour sortir d'un conteneur, mais lire et écrire beaucoup de petits fichiers est bien plus lent. Il faut Podman et gVisor : lance « sudo binome barriere » sur le serveur."
        >
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().strongBarrier}
              onChange={(e) => save({ ...s(), strongBarrier: e.currentTarget.checked })}
            />
          )}
        </Ligne>
      </Groupe>
      <Groupe titre="Arrêt d'urgence">
        <Ligne nom="Raccourci de l'arrêt d'urgence" aide={AIDE_RACCOURCI}>
          {(l) => <Raccourci {...l} valeur={s().emergencyShortcut} onChange={(emergencyShortcut) => save({ ...s(), emergencyShortcut })} />}
        </Ligne>
      </Groupe>
    </section>
  );

  const reseau = (s: () => Settings) => (
    <section class="reseau">
      <Groupe>
        <Ligne nom="Réseau des conteneurs" aide="Binome et les modèles locaux restent toujours joignables.">
          {(l) => (
            <Choix
              {...l}
              valeur={s().network}
              options={MODES_RESEAU}
              onChange={(v) => save({ ...s(), network: v as Settings["network"] })}
            />
          )}
        </Ligne>
        <Ligne nom="Listes cochées" large sansChamp>
          {() => (
            <ListesReseau
              label="Listes cochées"
              catalogue={catalogue.error ? undefined : catalogue()}
              value={s().networkLists}
              onChange={(networkLists) => save({ ...s(), networkLists })}
            />
          )}
        </Ligne>
        <Ligne nom="Domaines autorisés" aide="Un par ligne." refus={refusDe("autorisés")}>
          {(l) => (
            <DomainesField
              {...l}
              label="Domaines autorisés"
              value={s().networkAllow}
              onChange={(networkAllow) => regler("autorisés", { ...s(), networkAllow })}
            />
          )}
        </Ligne>
        <Ligne nom="Domaines bloqués" aide="Un par ligne." refus={refusDe("bloqués")}>
          {(l) => (
            <DomainesField
              {...l}
              label="Domaines bloqués"
              value={s().networkBlock}
              onChange={(networkBlock) => regler("bloqués", { ...s(), networkBlock })}
            />
          )}
        </Ligne>
        <Ligne nom="Navigateur des agents">
          {(l) => (
            <Choix
              {...l}
              valeur={s().browser}
              options={MODES_NAVIGATEUR}
              onChange={(v) => save({ ...s(), browser: v as Settings["browser"] })}
            />
          )}
        </Ligne>
      </Groupe>
    </section>
  );

  const cartes = (s: () => Settings) => (
    <Groupe>
      <Ligne nom="Réseau des cartes">
        {(l) => (
          <Choix
            {...l}
            valeur={s().cardNetwork}
            options={MODES_RESEAU_CARTES}
            onChange={(v) => save({ ...s(), cardNetwork: v as CardNetwork })}
          />
        )}
      </Ligne>
      <Ligne nom="Historique du code des cartes">
        {(l) => (
          <input
            {...l}
            type="checkbox"
            checked={s().cardHistory}
            onChange={(e) => save({ ...s(), cardHistory: e.currentTarget.checked })}
          />
        )}
      </Ligne>
      <Ligne
        nom="Versions des fichiers : place gardée (Mo)"
        aide="Ce que la carte Code sait remettre, dans chaque projet. Les plus anciennes partent d'abord ; 0 : ne rien garder."
      >
        {(l) => (
          <Nombre
            {...l}
            label="Versions des fichiers : place gardée (Mo)"
            min={0}
            valeur={s().codeHistory}
            onChange={(n) => save({ ...s(), codeHistory: n })}
          />
        )}
      </Ligne>
      <Ligne nom="Événements par seconde et par carte">
        {(l) => (
          <Nombre
            {...l}
            label="Bus des cartes : événements par seconde et par carte"
            min={1}
            max={1000}
            valeur={s().busRate}
            onChange={(n) => save(withBusRate(s(), n))}
          />
        )}
      </Ligne>
      <Ligne nom="Crates permises" aide={AIDE_CRATES} large sansChamp refus={refusDe("rustCrates")}>
        {() => <CratesRust label="Crates permises" valeur={s().rustCrates} onChange={(rustCrates) => regler("rustCrates", { ...s(), rustCrates })} />}
      </Ligne>
      <Ligne nom="Compilations Rust : place gardée (Mio)" aide="Par projet. Au-delà, la compilation suivante repart de zéro.">
        {(l) => (
          <Nombre {...l} min={256} max={51_200} valeur={s().rustCacheMb} onChange={(rustCacheMb) => save({ ...s(), rustCacheMb })} />
        )}
      </Ligne>
    </Groupe>
  );

  const code = (s: () => Settings) => (
    <>
      <Groupe titre="Git">
        <Ligne nom="Auteur des commits" aide={AIDE_IDENTITE} large sansChamp refus={refusDe("auteur")}>
          {() => (
            <ChampIdentite
              label="Auteur des commits"
              valeur={s().gitIdentity ?? { name: "", email: "" }}
              onChange={(i) => regler("auteur", { ...s(), gitIdentity: i ?? { name: "", email: "" } })}
            />
          )}
        </Ligne>
      </Groupe>
      <Groupe titre="Diagnostics">
        <Ligne nom="Diagnostics du code" aide={AIDE_DIAGNOSTICS}>
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().codeDiagnostics}
              onChange={(e) => save({ ...s(), codeDiagnostics: e.currentTarget.checked })}
            />
          )}
        </Ligne>
      </Groupe>
      <Groupe titre="Terminal">
        <Ligne nom="Terminal sur le PC, hors conteneur" aide={AIDE_TERMINAL_PC}>
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().terminalPc}
              onChange={(e) => save({ ...s(), terminalPc: e.currentTarget.checked })}
            />
          )}
        </Ligne>
      </Groupe>
    </>
  );

  const dossiers = (s: () => Settings) => (
    <>
      <FoldersSection
        folders={s().extraFolders ?? []}
        onPc={s().containers === "off"}
        onChange={(extraFolders) => saveVerifie({ ...s(), extraFolders })}
      />
      <Groupe titre="Fichiers déposés">
        <Ligne nom="Dossier des fichiers déposés" aide="Dans le dossier de travail du projet." refus={refusDe("dépôt")}>
          {(l) => (
            <input
              {...l}
              class="mono"
              value={s().dropFolder}
              onChange={(e) => {
                const next = withDropFolder(s(), e.currentTarget.value);
                e.currentTarget.value = next.dropFolder;
                if (next !== s()) void regler("dépôt", next);
              }}
            />
          )}
        </Ligne>
      </Groupe>
      <SauvegardesSection settings={s()} save={saveVerifie} />
    </>
  );

  return (
    <Modal title="Réglages" onClose={props.onClose} rubriques>
      <Show
        when={!settings.error}
        fallback={
          <div class="reglages-panne">
            <div class="erreur" role="alert">
              <span>Lecture des réglages impossible</span>
              <p>{errorText(settings.error)}</p>
              <button onClick={() => reload()}>Réessayer</button>
            </div>
          </div>
        }
      >
        <Show when={settings()} fallback={<p class="reglages-attente muted">Chargement…</p>}>
          {(s) => (
            <Rubriques
              nom="Rubriques des réglages"
              rubriques={rubriquesApplication(moi().proprietaire)}
              depart={props.montrer}
              etat={enCours() > 0 ? "Enregistrement…" : "Enregistré automatiquement."}
              erreur={erreur()}
            >
              {(id, montrer) => (
                <Switch>
                  <Match when={id === "general"}>{general(s)}</Match>
                  <Match when={id === "agents"}>{agents(s)}</Match>
                  <Match when={id === "roles"}>
                    <RolesSection roles={s().roles} harness={actifs()} onChange={(roles) => save({ ...s(), roles })} onRelire={reprendre} />
                  </Match>
                  <Match when={id === "couts"}>{couts(s)}</Match>
                  <Match when={id === "securite"}>{securite(s)}</Match>
                  <Match when={id === "reseau"}>{reseau(s)}</Match>
                  <Match when={id === "secrets"}>
                    <SecretsSection />
                  </Match>
                  <Match when={id === "mcp"}>
                    <ServeursMcpSection
                      serveurs={s().mcpServers ?? []}
                      onChange={(mcpServers) => saveVerifie({ ...s(), mcpServers })}
                    />
                  </Match>
                  <Match when={id === "services"}>
                    <ServicesSection onChange={reprendre} />
                  </Match>
                  <Match when={id === "plugins"}>
                    <PluginsSection onRoles={reprendre} />
                  </Match>
                  <Match when={id === "cartes"}>{cartes(s)}</Match>
                  <Match when={id === "code"}>{code(s)}</Match>
                  <Match when={id === "connaissances"}>
                    <ConnaissancesSection settings={s()} save={saveVerifie} />
                  </Match>
                  <Match when={id === "apprentissage"}>
                    <ApprentissageSection settings={s()} save={saveVerifie} />
                  </Match>
                  <Match when={id === "dossiers"}>{dossiers(s)}</Match>
                  <Match when={id === "voix"}>
                    <VoixSection settings={s()} save={saveVerifie} />
                  </Match>
                  <Match when={id === "images"}>
                    <ModelesImageSection modeles={s().imageModels ?? []} onChange={(imageModels) => saveVerifie({ ...s(), imageModels })} />
                    <CapturesSection settings={s()} save={save} />
                  </Match>
                  <Match when={id === "flux"}>
                    <FluxSection settings={s()} save={save} />
                  </Match>
                  <Match when={id === "raccourcis"}>
                    <RaccourcisSection settings={s()} save={save} />
                  </Match>
                  <Match when={id === "entretien"}>
                    <EntretienSection settings={s()} save={save} />
                  </Match>
                  <Match when={id === "diagnostic"}>
                    <DiagnosticSection />
                    <JournalTechnique settings={s()} save={save} />
                  </Match>
                  <Match when={id === "machines"}>
                    <MachinesSection ouvrirAcces={() => montrer("Accès depuis un téléphone")} />
                  </Match>
                  <Match when={id === "appareils"}>
                    <AppareilSection />
                    <Show when={moi().proprietaire}>
                      <AccesSection />
                    </Show>
                  </Match>
                </Switch>
              )}
            </Rubriques>
          )}
        </Show>
      </Show>
    </Modal>
  );
}
