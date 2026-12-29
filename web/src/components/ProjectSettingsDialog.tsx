import { For, Match, Show, Switch, createEffect, createResource, createSignal, on, onCleanup } from "solid-js";

import { choixDeMachine, montrerMachine } from "../choixMachine";
import { donnerRole, roleDe } from "../roles";
import { EffortRange, ExtraFolder, Overrides, ProjectAgent, ProjectInfo, ProjectSettingsBody, ServeurMcp, api } from "../api";
import {
  agentSees,
  effectiveFolders,
  errorText,
  inherited,
  renameInSelections,
  setSelection,
  toggleFolder,
  workdirLabel,
} from "../dossiers";
import { overridesOf } from "../heritage";
import { outilsDesPlugins, pluginsApi, surPlugins } from "../plugins";
import { basculer, effectifs, herites, renommer } from "../serveursMcp";
import {
  addAgent,
  agentNameError,
  agentRole,
  enSerie,
  harnessPrefs,
  instancesParDefaut,
  lireInstances,
  sameIds,
  makeDefaultAgent,
  autresOptions,
  optionOf,
  withOption,
  removeAgent,
  replaceAgent,
  updateAgent,
  withEfforts,
} from "../settings";
import { contexteHerite, jetons } from "../contexte";
import { RUBRIQUES_PROJET } from "../rubriques";
import AccentField from "./AccentField";
import ChampContexte from "./ChampContexte";
import { Choix, Confirmer } from "./Champs";
import FolderPicker from "./FolderPicker";
import FoldersSection from "./FoldersSection";
import { ChoixOption, OptionSelect, suivi, suivreHarness } from "./HarnessSection";
import ExporterProjet from "./ExporterProjet";
import GarderProjet from "./GarderProjet";
import Icone from "./Icone";
import Ligne, { Champ, Groupe } from "./Ligne";
import Modal from "./Modal";
import PluginsSection from "./PluginsSection";
import ReglagesHerites from "./ReglagesHerites";
import Rubriques from "./Rubriques";
import SecretsSection from "./SecretsSection";
import ServeursMcpSection from "./ServeursMcpSection";
import { tr } from "../langues/langue";

/** Réglages du projet, une rubrique à la fois (rubriques.ts) : agents (le
 * premier est l'agent par défaut), comportement, dossiers, serveurs MCP,
 * plugins, secrets, apparence et archivage. */
export default function ProjectSettingsDialog(props: {
  project: ProjectInfo;
  onSaved: (p: ProjectInfo) => void;
  /** Le réglage ou la rubrique à montrer en ouvrant. */
  montrer?: string;
  onClose: () => void;
}) {
  const [lecture] = createResource(api.settings);
  const [harnesses, { refetch }] = createResource(api.harnesses);
  // Lire une ressource en échec relance son erreur.
  const settings = () => (lecture.error ? undefined : lecture());
  const discovery = () => (harnesses.error ? undefined : harnesses());
  suivreHarness(discovery, refetch);
  const [catalogue] = createResource(api.networkLists);
  const [voix] = createResource(() => api.voix());
  const modeles = () =>
    ((voix.error ? undefined : voix())?.models ?? []).filter((m) => m.usage === "transcription").map((m) => ({ valeur: m.id, libelle: m.name }));
  const [agents, setAgents] = createSignal<ProjectAgent[]>(props.project.agents);
  const [overrides, setOverrides] = createSignal<Overrides>(overridesOf(props.project));
  const [archived, setArchived] = createSignal(!!props.project.archived);
  const [accent, setAccent] = createSignal<string | null>(props.project.accent ?? null);
  const [folders, setFolders] = createSignal<ExtraFolder[]>(props.project.extraFolders ?? []);
  const [serveurs, setServeurs] = createSignal<ServeurMcp[]>(props.project.mcpServers ?? []);
  const [workdir, setWorkdir] = createSignal<string | null>(props.project.workdir ?? null);
  const [pickingWorkdir, setPickingWorkdir] = createSignal(false);
  const [workdirError, setWorkdirError] = createSignal<string | null>(null);
  const [adding, setAdding] = createSignal("");
  // Erreur de nom par identifiant d'agent.
  const [errors, setErrors] = createSignal<Record<string, string>>({});

  // Les enregistrements partent un par un : deux changements rapprochés
  // (renommer puis choisir un modèle) arrivent au moteur dans l'ordre.
  const enregistrer = enSerie((body: ProjectSettingsBody) => api.projectSettings(props.project.id, body));
  const [enCours, setEnCours] = createSignal(0);
  // Liste mise à jour de l'extérieur (un flux ajoute ou retire un agent).
  // Seul un changement de la liste des ids est repris : la réponse de notre
  // propre enregistrement ne doit pas recréer les lignes (et la saisie en cours).
  // Elle attend le dernier : la réponse d'un enregistrement d'avant ne connaît
  // pas encore l'agent qu'on vient d'ajouter.
  createEffect(
    on(
      () => [props.project.agents, enCours()] as const,
      ([list, n]) => {
        if (n === 0 && !sameIds(list, agents())) setAgents(list);
      },
      { defer: true },
    ),
  );
  // Relus après chaque enregistrement (secrets compris) et à l'ouverture.
  const [risques, { refetch: revoirRisques }] = createResource(() => api.risques(props.project.id));
  const risqueDe = (id: string) => (risques.error ? undefined : risques.latest)?.find((r) => r.agentId === id);
  const [erreur, setErreur] = createSignal<string | null>(null);
  // Chaque enregistrement envoie tout l'état, avec ce qui change.
  const tenter = async (
    list: ProjectAgent[],
    change: Partial<{
      overrides: Overrides;
      accent: string | null;
      dossiers: ExtraFolder[];
      serveurs: ServeurMcp[];
      travail: string | null;
      archive: boolean;
    }> = {},
  ) => {
    const avant = {
      list: agents(),
      overrides: overrides(),
      accent: accent(),
      dossiers: folders(),
      serveurs: serveurs(),
      travail: workdir(),
      archive: archived(),
    };
    const o = change.overrides ?? overrides();
    const couleur = "accent" in change ? change.accent! : accent();
    const dossiers = change.dossiers ?? folders();
    const mcp = change.serveurs ?? serveurs();
    const travail = "travail" in change ? change.travail! : workdir();
    const archive = change.archive ?? archived();
    setAgents(list);
    setOverrides(o);
    setAccent(couleur);
    setFolders(dossiers);
    setServeurs(mcp);
    setWorkdir(travail);
    setArchived(archive);
    setEnCours((n) => n + 1);
    try {
      const info = await enregistrer({
        ...o,
        agents: list,
        accent: couleur,
        extraFolders: dossiers,
        mcpServers: mcp,
        workdir: travail,
        archived: archive,
      });
      setErreur(null);
      props.onSaved(info);
      void revoirRisques();
      return info;
    } catch (e) {
      // Un refus du moteur remet l'état d'avant.
      setAgents(avant.list);
      setOverrides(avant.overrides);
      setAccent(avant.accent);
      setFolders(avant.dossiers);
      setServeurs(avant.serveurs);
      setWorkdir(avant.travail);
      setArchived(avant.archive);
      throw e;
    } finally {
      setEnCours((n) => n - 1);
    }
  };
  /** Enregistre ; un refus s'affiche en haut de la rubrique. */
  const save = async (...args: Parameters<typeof tenter>): Promise<void> => {
    try {
      await tenter(...args);
    } catch (e) {
      setErreur(errorText(e));
    }
  };
  /** Un réglage de « Comportement » : son refus s'affiche sur sa ligne. */
  const saveHerite = async (list: ProjectAgent[], o = overrides()): Promise<string | null> => {
    try {
      await tenter(list, { overrides: o });
      return null;
    } catch (e) {
      return errorText(e);
    }
  };
  // Les dossiers sont vérifiés par le moteur : un refus rend le message, une
  // réussite reprend les chemins normalisés.
  const saveFolders = async (dossiers: ExtraFolder[], list = agents(), travail = workdir()): Promise<string | null> => {
    try {
      const info = await tenter(list, { dossiers, travail });
      // Un changement plus récent est en route : sa réponse suivra.
      if (enCours() > 0) return null;
      setFolders(info.extraFolders ?? []);
      setWorkdir(info.workdir ?? null);
      return null;
    } catch (e) {
      return errorText(e);
    }
  };
  // De même pour les serveurs MCP ; les sélections suivent un renommage.
  const saveServeurs = async (liste: ServeurMcp[], renomme?: { de: string; vers: string }): Promise<string | null> => {
    try {
      const info = await tenter(renomme ? renommer(agents(), renomme.de, renomme.vers) : agents(), { serveurs: liste });
      if (enCours() === 0) setServeurs(info.mcpServers ?? []);
      return null;
    } catch (e) {
      return errorText(e);
    }
  };
  const appServeurs = () => settings()?.mcpServers ?? [];
  const [siens, { refetch: relirePlugins }] = createResource(() => pluginsApi.duProjet(props.project.id));
  onCleanup(surPlugins(() => void relirePlugins()));
  /** Ceux des plugins ; un serveur de l'humain du même nom les remplace. */
  const outils = () => herites(outilsDesPlugins((siens.error ? undefined : siens.latest) ?? []), effectifs(appServeurs(), serveurs()));
  const chooseWorkdir = async (path: string | null) => {
    setPickingWorkdir(false);
    setWorkdirError(await saveFolders(folders(), agents(), path));
  };
  const appFolders = () => settings()?.extraFolders ?? [];
  const visible = () => effectiveFolders(appFolders(), folders());
  const rename = (id: string, name: string) => {
    const error = agentNameError(agents(), id, name);
    setErrors({ ...errors(), [id]: error ?? "" });
    if (!error) save(updateAgent(agents(), id, { name: name.trim() }));
  };
  const harnessOf = (id: string) => discovery()?.harnesses.find((h) => h.id === id);
  // Harness détectés et actifs ; le même peut être choisi plusieurs fois.
  const available = () =>
    (discovery()?.harnesses ?? []).filter((h) => settings() && (settings()!.harnesses[h.id]?.enabled ?? true));

  const roles = () => settings()?.roles ?? [];
  const choixRoles = () => [{ valeur: "", libelle: tr("Sans rôle") }, ...roles().map((r) => ({ valeur: r.id, libelle: r.name }))];
  const [roleAjout, setRoleAjout] = createSignal("");

  const fiche = (id: string) => {
    const pa = suivi(agents, id);
    const h = () => harnessOf(pa().harness);
    const change = (patch: Partial<ProjectAgent>) => save(updateAgent(agents(), id, patch));
    // Ce dont l'agent hérite : son modèle (ou celui du harness), puis le projet.
    const herite = () =>
      settings() &&
      contexteHerite(
        settings()!,
        overrides(),
        null,
        pa().harness,
        pa().model ?? (h() && optionOf(h()!, "model")?.currentValue) ?? null,
      );
    return (
      <article class="fiche" data-agent={id}>
        <header class="fiche-tete">
          <input
            class="fiche-nom"
            aria-label={tr("Nom de l'agent {name}", { name: pa().name })}
            aria-invalid={!!errors()[id]}
            value={pa().name}
            onChange={(e) => rename(id, e.currentTarget.value)}
          />
          <span class="small muted fiche-version" classList={{ error: !!discovery() && !h() }}>
            {h()?.name ?? pa().harness}
            {discovery() && !h() ? tr(" : absent de ce PC") : ""}
          </span>
          <Show when={!pa().spawnedBy} fallback={<span class="chip">{agentRole(agents(), pa())}</span>}>
            <Show
              when={agents()[0]?.id !== id}
              fallback={<span class="chip ready">{tr("par défaut")}</span>}
            >
              <button class="petit discret" onClick={() => save(makeDefaultAgent(agents(), id))}>{tr("Mettre par défaut")}</button>
            </Show>
          </Show>
          <Confirmer
            nom={tr("Retirer")}
            titre={tr("Retirer {name}", { name: pa().name })}
            confirme={tr("Retirer du projet")}
            onOui={() => save(removeAgent(agents(), id))}
          />
        </header>
        <Show when={errors()[id]}>
          <p class="error fiche-panne" role="alert">
            <small>{errors()[id]}</small>
          </p>
        </Show>
        <Show when={risqueDe(id)}>
          {(r) => (
            <div class="fiche-risque small" role="note" aria-label={tr("Risque pour {name}", { name: pa().name })}>
              <p>
                <strong>{tr("Une page piégée pourrait lui faire envoyer tes données dehors.")}</strong> {r().constat}
              </p>
              <p>{tr("Pour l'éviter, dans « Comportement » de cet agent : {gestes}. Ou ne lui donne plus ces dossiers ni ces secrets.", { gestes: r().gestes.join(" ; ") })}</p>
            </div>
          )}
        </Show>
        <div class="fiche-champs">
          <Champ nom={tr("Rôle")}>
            {(l) => (
              <Choix
                {...l}
                label={tr("Rôle de {name}", { name: pa().name })}
                valeur={roleDe(roles(), pa().role)?.id ?? ""}
                options={choixRoles()}
                onChange={(r) => change(donnerRole(roleDe(roles(), r)))}
              />
            )}
          </Champ>
          <Champ nom={tr("Modèle||IA")}>
            {(l) => (
              <OptionSelect
                {...l}
                label={tr("Modèle de {name}", { name: pa().name })}
                harness={h()}
                categorie="model"
                value={pa().model}
                onChange={(model) => change({ model })}
              />
            )}
          </Champ>
          <Champ nom={tr("Effort")}>
            {(l) => (
              <OptionSelect
                {...l}
                label={tr("Effort de {name}", { name: pa().name })}
                harness={h()}
                categorie="thought_level"
                value={pa().effort}
                onChange={(effort) => change({ effort })}
              />
            )}
          </Champ>
          <For each={autresOptions(h())}>
            {(o) => (
              <Champ nom={o.name}>
                {(l) => (
                  <ChoixOption
                    {...l}
                    label={tr("{name} de {name2}", { name: o.name, name2: pa().name })}
                    option={o}
                    value={pa().options?.[o.id] ?? null}
                    onChange={(v) => change({ options: withOption(pa().options, o.id, v) })}
                  />
                )}
              </Champ>
            )}
          </For>
          <Show when={settings() && montrerMachine(discovery()?.machines, pa().machine)}>
            <Champ nom={tr("Machine")}>
              {(l) => (
                <Choix
                  {...l}
                  label={tr("Machine de {name}", { name: pa().name })}
                  valeur={pa().machine ?? ""}
                  options={choixDeMachine(discovery()?.machines, harnessPrefs(settings()!, pa().harness))}
                  onChange={(m) => change({ machine: m || null })}
                />
              )}
            </Champ>
          </Show>
          <Champ nom={tr("Contexte max (jetons)")}>
            {(l) => (
              <ChampContexte
                {...l}
                label={tr("Contexte max de {name}", { name: pa().name })}
                cle="contextMax"
                value={pa().contextMax}
                placeholder={herite()?.max != null ? jetons(herite()!.max!) : tr("Annoncé par le harness")}
                onChange={(contextMax) => change({ contextMax })}
              />
            )}
          </Champ>
          <Champ nom={tr("Compacter à (%, 0 : jamais)")}>
            {(l) => (
              <ChampContexte
                {...l}
                label={tr("Compacter {name} à", { name: pa().name })}
                cle="compactAt"
                value={pa().compactAt}
                placeholder={herite() ? `${herite()!.compactAt} %` : ""}
                onChange={(compactAt) => change({ compactAt })}
              />
            )}
          </Champ>
          <Champ nom={tr("Dossiers partagés")}>
            {(l) => (
              <Choix
                {...l}
                label={tr("Dossiers de {name}", { name: pa().name })}
                valeur={pa().folders == null ? "tous" : "selection"}
                options={[
                  { valeur: "tous", libelle: tr("Tous") },
                  { valeur: "selection", libelle: tr("Sélection") },
                ]}
                onChange={(v) => save(setSelection(agents(), id, v === "tous" ? null : visible().map((f) => f.name)))}
              />
            )}
          </Champ>
          <Show when={!pa().spawnedBy}>
            <Champ nom={tr("Travaux en parallèle")}>
              {(l) => (
                <input
                  {...l}
                  type="number"
                  min="1"
                  max="1000"
                  step="1"
                  aria-label={tr("Travaux en parallèle de {name}", { name: pa().name })}
                  aria-describedby={`aide-fils-${id}`}
                  placeholder={tr("{instancesParDefaut} (par défaut)", { instancesParDefaut: instancesParDefaut(pa()) })}
                  value={pa().maxInstances ?? ""}
                  onChange={(e) => {
                    const n = lireInstances(e.currentTarget.value);
                    // Ramenée à la valeur d'avant, la saisie ne se corrigerait pas seule.
                    e.currentTarget.value = String(n ?? "");
                    void change({ maxInstances: n });
                  }}
                />
              )}
            </Champ>
            <Show when={h() && optionOf(h()!, "thought_level")}>
              {(o) => {
                const borne = (cle: "min" | "max", nom: string, label: string, aucune: string) => (
                  <Champ nom={nom}>
                    {(l) => (
                      <Choix
                        {...l}
                        aria-describedby={`aide-efforts-${id}`}
                        label={label}
                        valeur={pa().efforts?.[cle] ?? ""}
                        options={[{ valeur: "", libelle: aucune }, ...o().values.map((v) => ({ valeur: v.value, libelle: v.name }))]}
                        onChange={(v) => regler({ [cle]: v || null })}
                      />
                    )}
                  </Champ>
                );
                const regler = (plage: Partial<EffortRange>) =>
                  change({ efforts: withEfforts(pa().efforts, plage, o().values.map((v) => v.value)) });
                return (
                  <>
                    {borne("min", tr("Effort permis, de"), tr("Effort permis de {name}, de", { name: pa().name }), tr("sans minimum"))}
                    {borne("max", tr("Effort permis, à"), tr("Effort permis de {name}, à", { name: pa().name }), tr("sans maximum"))}
                    <label class="fiche-case">
                      <input
                        type="checkbox"
                        aria-label={tr("Imposer la plage d'effort de {name}", { name: pa().name })}
                        aria-describedby={`aide-efforts-${id}`}
                        // Sans borne, il n'y a rien à imposer.
                        disabled={!pa().efforts}
                        checked={!!pa().efforts?.strict}
                        onChange={(e) => regler({ strict: e.currentTarget.checked })}
                      />
                      {tr("Imposer cette plage")}
                    </label>
                  </>
                );
              }}
            </Show>
            <p id={`aide-fils-${id}`} class="ligne-aide champ-large">{tr("Travaux en parallèle : dans combien de fils il travaille à la fois. Au-delà, un fil attend son tour.")}</p>
            <Show when={h() && optionOf(h()!, "thought_level")}>
              <p id={`aide-efforts-${id}`} class="ligne-aide champ-large">{tr("Effort permis : ce qu'un agent peut demander en lui confiant un fil. Imposée, la plage fait refuser le reste ; sinon, elle est conseillée.")}</p>
            </Show>
          </Show>
        </div>
        <Show when={pa().folders != null}>
          <div class="element-cases" role="group" aria-label={tr("Dossiers vus par {name}", { name: pa().name })}>
            <span class="ligne-aide">{tr("Voit")}</span>
            <For each={visible()} fallback={<span class="muted small">{tr("aucun dossier : il n'y en a pas à partager.")}</span>}>
              {(f) => (
                <label>
                  <input
                    type="checkbox"
                    aria-label={tr("{name} voit {name2}", { name: pa().name, name2: f.name })}
                    checked={agentSees(pa(), f.name)}
                    onChange={() => save(toggleFolder(agents(), id, f.name))}
                  />
                  {f.name}
                </label>
              )}
            </For>
          </div>
        </Show>
      </article>
    );
  };

  const rubriqueAgents = () => (
    <Groupe nu cle={tr("Agents du projet")}>
      <For each={agents().map((a) => a.id)} fallback={<p class="liste-vide">{tr("Aucun agent : ajoute-en un.")}</p>}>
        {fiche}
      </For>
      <form
        class="ajout-agent"
        onSubmit={(e) => {
          e.preventDefault();
          if (adding() && settings()) save(addAgent(agents(), adding(), settings()!, undefined, roleDe(roles(), roleAjout())));
        }}
      >
        <Choix
          label={tr("Harness de l'agent")}
          valeur={adding()}
          options={[{ valeur: "", libelle: tr("Choisir un harness…") }, ...available().map((h) => ({ valeur: h.id, libelle: h.name }))]}
          onChange={setAdding}
        />
        <Choix label={tr("Rôle du nouvel agent")} valeur={roleAjout()} options={choixRoles()} onChange={setRoleAjout} />
        <button type="submit" disabled={!adding()}>
          <Icone nom="plus" taille={16} />
          {tr("Ajouter un agent")}
        </button>
      </form>
    </Groupe>
  );

  const rubriqueDossiers = () => (
    <>
      <Groupe titre={tr("Dossier de travail")} aide={tr("Les agents y lisent et y écrivent ; dans un conteneur, il est monté sur /projet.")}>
        <div class="dossier-travail">
          <span class="mono small workdir">{workdirLabel(workdir())}</span>
          <Show when={!pickingWorkdir()}>
            <div class="element-actions">
              <Show when={workdir()}>
                <button class="petit discret" onClick={() => chooseWorkdir(null)}>{tr("Revenir à espace-agents")}</button>
              </Show>
              <button class="petit" onClick={() => setPickingWorkdir(true)}>{tr("Choisir un dossier de travail")}</button>
            </div>
          </Show>
        </div>
        <Show when={pickingWorkdir()}>
          <FolderPicker
            title={tr("Choisir le dossier de travail")}
            onPick={(path) => chooseWorkdir(path)}
            onCancel={() => setPickingWorkdir(false)}
          />
        </Show>
        <Show when={workdirError()}>
          <p class="error small acces-note" role="alert">
            {workdirError()}
          </p>
        </Show>
      </Groupe>
      <FoldersSection
        folders={folders()}
        inherited={inherited(appFolders(), folders())}
        onPc={(overrides().containers ?? settings()?.containers) === "off"}
        onChange={(list, renamed) =>
          saveFolders(list, renamed ? renameInSelections(agents(), renamed.from, renamed.to) : agents())
        }
      />
    </>
  );

  return (
    <Modal title={tr("Réglages du projet")} onClose={props.onClose} rubriques>
      <Rubriques
        nom={tr("Rubriques des réglages du projet")}
        rubriques={RUBRIQUES_PROJET}
        depart={props.montrer}
        etat={enCours() > 0 ? tr("Enregistrement…") : tr("Enregistré automatiquement.")}
        erreur={erreur()}
      >
        {(id) => (
          <Switch>
            <Match when={id === "agents"}>{rubriqueAgents()}</Match>
            <Match when={id === "comportement"}>
              <Show when={settings()} fallback={<p class="liste-vide">{lecture.error ? errorText(lecture.error) : tr("Chargement…")}</p>}>
                {(s) => (
                  <ReglagesHerites
                    settings={s()}
                    projet={overrides()}
                    agents={agents()}
                    catalogue={catalogue.error ? undefined : catalogue()}
                    onProjet={(o) => saveHerite(agents(), o)}
                    onAgent={(a) => saveHerite(replaceAgent(agents(), a))}
                    modeles={modeles()}
                    voix={(voix.error ? undefined : voix())?.voices}
                    serveurs={discovery()?.localServers}
                    harness={available()}
                    projetId={props.project.id}
                  />
                )}
              </Show>
            </Match>
            <Match when={id === "dossiers"}>{rubriqueDossiers()}</Match>
            <Match when={id === "mcp"}>
              <ServeursMcpSection
                serveurs={serveurs()}
                projet={{
                  id: props.project.id,
                  agents: agents(),
                  herites: herites(appServeurs(), serveurs()),
                  plugins: outils(),
                  onAgent: (id, s) => save(basculer(agents(), id, [...outils(), ...effectifs(appServeurs(), serveurs())], s)),
                }}
                onChange={saveServeurs}
              />
            </Match>
            <Match when={id === "plugins"}>
              <PluginsSection projet={{ id: props.project.id, nom: props.project.name }} />
            </Match>
            <Match when={id === "secrets"}>
              <SecretsSection projet={{ id: props.project.id, agents: agents() }} onChange={() => void revoirRisques()} />
            </Match>
            <Match when={id === "modele"}>
              <ExporterProjet projet={props.project} />
              <GarderProjet projet={props.project} />
            </Match>
            <Match when={id === "apparence"}>
              <Groupe titre={tr("Apparence")}>
                <AccentField
                  label={tr("Accent du projet")}
                  inherit={tr("Celui de l'application")}
                  value={accent()}
                  onChange={(c) => save(agents(), { accent: c })}
                />
              </Groupe>
              <Groupe titre={tr("Archivage")}>
                <Ligne
                  nom={tr("Archiver le projet")}
                  aide={tr("Les agents s'arrêtent, ne se réveillent plus et n'écrivent plus. Tout reste consultable.")}
                >
                  {(l) => (
                    <input
                      {...l}
                      type="checkbox"
                      checked={archived()}
                      onChange={(e) => save(agents(), { archive: e.currentTarget.checked })}
                    />
                  )}
                </Ligne>
              </Groupe>
            </Match>
          </Switch>
        )}
      </Rubriques>
    </Modal>
  );
}
