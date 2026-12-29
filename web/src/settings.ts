// Réglages : règles pures partagées par les écrans de réglages et de projet.

import type {
  EffortRange,
  Role,
  ConfigOption,
  ContainerPref,
  ContainerRuntime,
  Harness,
  HarnessPrefs,
  ProjectAgent,
  Settings,
  Theme,
} from "./api";
import { lireBorne } from "./nombre";
import { donnerRole } from "./roles";
import { tr } from "./langues/langue";

/** Phrase à taper pour supprimer un projet. Miroir de
 * `binome_store::settings::delete_phrase`. */
export function deletePhrase(name: string): string {
  // Stryker disable next-line Regex: avec ou sans « + », le premier mot non vide est le même.
  const word = name.split(/[^\p{L}\p{N}]+/u).find((w) => w !== "") ?? "projet";
  return `supprimer ${word.toLowerCase()}`;
}

export function confirmsDelete(name: string, typed: string): boolean {
  return typed.trim().split(/\s+/).join(" ").toLowerCase() === deletePhrase(name);
}

export function harnessPrefs(s: Settings, id: string): HarnessPrefs {
  const saved: Partial<HarnessPrefs> | undefined = s.harnesses[id];
  return { enabled: true, model: null, effort: null, ...saved };
}

/** Nouveaux réglages avec les préférences du harness `id` modifiées. Un
 * harness désactivé cesse d'être le harness par défaut. */
export function withHarnessPrefs(s: Settings, id: string, patch: Partial<HarnessPrefs>): Settings {
  const prefs = { ...harnessPrefs(s, id), ...patch };
  return {
    ...s,
    harnesses: { ...s.harnesses, [id]: prefs },
    defaultHarness: !prefs.enabled && s.defaultHarness === id ? null : s.defaultHarness,
  };
}

/** Pourquoi un harness ne propose pas de choix (modèle, effort) à cet instant. */
export function absenceOption(h: Harness | undefined): string {
  if (!h) return tr("Absent de ce PC");
  return { detected: tr("Non connecté"), connecting: tr("Connexion…"), ready: tr("Aucun choix proposé"), failed: tr("Injoignable") }[h.status.state];
}

/** Nouveaux réglages avec le garde-fou `relayLimit` (entier ≥ 1) ; une valeur
 * invalide (saisie vide) laisse les réglages tels quels. */
export function withRelayLimit(s: Settings, value: number): Settings {
  if (!Number.isFinite(value)) return s;
  return { ...s, relayLimit: Math.max(1, Math.floor(value)) };
}

/** Choix par défaut : Podman, sinon Docker. Miroir de
 * `binome_store::settings::ContainerPref`. */
export const DEFAULT_CONTAINERS: ContainerPref = "auto";

export const CONTAINER_CHOICES: { value: ContainerPref; label: string }[] = [
  { value: "auto", label: tr("Automatique (Podman, sinon Docker)") },
  { value: "podman", label: tr("Podman") },
  { value: "docker", label: tr("Docker") },
  { value: "off", label: tr("Sur le PC, sans conteneur") },
];

/** Nouveaux réglages avec le moteur de conteneurs choisi. */
export function withContainers(s: Settings, containers: ContainerPref): Settings {
  return { ...s, containers };
}

/** Les moteurs de conteneurs détectés, en une phrase. */
export function containerStatus(runtimes: ContainerRuntime[]): string {
  if (runtimes.length === 0) return tr("Aucun moteur de conteneurs détecté");
  const name = { podman: tr("Podman"), docker: tr("Docker") };
  return runtimes.map((r) => tr("{moteur} détecté : {chemin}", { moteur: name[r.kind], chemin: r.path })).join(" ; ");
}

/** Nouveaux réglages avec le délai des observations, en ms entières entre
 * 100 et 3 600 000 (une heure) ; une valeur non finie (saisie vide) laisse les
 * réglages tels quels. Miroir de `binome_store::heritage`. */
export function withObservationDelay(s: Settings, value: number): Settings {
  if (!Number.isFinite(value)) return s;
  return { ...s, observationDelay: Math.min(3_600_000, Math.max(100, Math.floor(value))) };
}

/** Nouveaux réglages avec le débit du bus des cartes, en événements entiers
 * par seconde entre 1 et 1000 ; une valeur non finie laisse les réglages tels
 * quels. Miroir de `binome_store::heritage`. */
export function withBusRate(s: Settings, value: number): Settings {
  if (!Number.isFinite(value)) return s;
  return { ...s, busRate: Math.min(1000, Math.max(1, Math.floor(value))) };
}

/** Le dossier des fichiers déposés ou collés (relatif au dossier de travail) ;
 * vide, rien ne change. Le moteur refuse « .. », un chemin absolu ou caché. */
export function withDropFolder(s: Settings, value: string): Settings {
  const dossier = value.trim();
  return dossier ? { ...s, dropFolder: dossier } : s;
}

/** Option de session d'un harness prêt, par catégorie (`model`, `thought_level`). */
export function optionOf(h: Harness, category: string): ConfigOption | undefined {
  if (h.status.state !== "ready") return undefined;
  return h.status.handshake.options.find((o) => o.category === category);
}

/** Les options d'un harness prêt autres que son modèle et son effort : mode de
 * travail, vitesse… Le mode plan se demande avec un message, pas ici. */
export function autresOptions(h: Harness | undefined): ConfigOption[] {
  if (h?.status.state !== "ready") return [];
  const modes = ["mode", "collaboration_mode"];
  return h.status.handshake.options
    .filter((o) => !["model", "thought_level"].includes(o.category!))
    .map((o) => (modes.includes(o.category!) ? { ...o, values: o.values.filter((v) => v.value !== "plan") } : o))
    .filter((o) => o.values.length > 1);
}

/** Ces options avec celle-ci changée ; `null` : celle du harness. */
export function withOption(options: Record<string, string> | undefined, id: string, valeur: string | null): Record<string, string> {
  const { [id]: _, ...autres } = options ?? {};
  return valeur === null ? autres : { ...autres, [id]: valeur };
}

/** Nom de l'agent par défaut. Miroir de `binome_store::settings::DEFAULT_AGENT_NAME`. */
export const DEFAULT_AGENT_NAME = tr("Assistant");

const key = (name: string) => name.trim().toLowerCase();

/** « Assistant », sinon « Assistant 2 », « Assistant 3 »… */
export function nextAgentName(list: ProjectAgent[], base = DEFAULT_AGENT_NAME): string {
  const taken = new Set(list.map((a) => key(a.name)));
  let name = base;
  for (let n = 2; taken.has(key(name)); n++) name = `${base} ${n}`;
  return name;
}

/** Ajoute un agent fourni par `harness`, avec les préférences de ce harness.
 * Avec un rôle, il en prend le nom.
 * Un même harness peut fournir plusieurs agents. */
export function addAgent(
  list: ProjectAgent[],
  harness: string,
  s: Settings,
  newId: () => string = () => crypto.randomUUID(),
  role?: Role,
): ProjectAgent[] {
  const { model, effort } = harnessPrefs(s, harness);
  const agent = { id: newId(), name: nextAgentName(list, role?.name.trim()), harness, model, effort };
  // Le harness choisi l'emporte ; le modèle conseillé ne vaut que pour le sien.
  return [...list, role ? { ...agent, ...(role.advised?.harness === harness ? donnerRole(role) : { role: role.id }) } : agent];
}

/** Erreur si l'agent `id` ne peut pas s'appeler `name`. Miroir de
 * `binome_store::settings::validate_agents`. */
export function agentNameError(list: ProjectAgent[], id: string, name: string): string | null {
  const k = key(name);
  if (k === "") return tr("un agent doit avoir un nom");
  if (list.some((a) => a.id !== id && key(a.name) === k)) return tr("deux agents s'appellent « {nom} »", { nom: k });
  return null;
}

export function removeAgent(list: ProjectAgent[], id: string): ProjectAgent[] {
  return list.filter((a) => a.id !== id);
}

export function updateAgent(
  list: ProjectAgent[],
  id: string,
  patch: Partial<Omit<ProjectAgent, "id">>,
): ProjectAgent[] {
  return list.map((a) => (a.id === id ? { ...a, ...patch } : a));
}

/** Remplace l'agent de même id par `agent`, tel quel : un réglage retiré
 * (« Hériter ») disparaît, alors que `updateAgent` le garderait. */
export function replaceAgent(list: ProjectAgent[], agent: ProjectAgent): ProjectAgent[] {
  return list.map((a) => (a.id === agent.id ? agent : a));
}

/** Les serveurs de modèles du PC, et les harness qui annoncent
 * `fournisseur/modèle`. Miroir de `binome_prix::noms`. */
const SERVEURS_DU_PC = ["omarchy", "ollama", "lm-studio", "llama-cpp", "lmstudio", "llama.cpp"];
const AVEC_FOURNISSEUR = ["opencode", "pi"];

/** Dans combien de fils un agent travaille à la fois, sans réglage : un seul
 * pour un modèle que sert le PC. Miroir de `ProjectAgent::instances`. */
export function instancesParDefaut({ harness, model }: Pick<ProjectAgent, "harness" | "model">): number {
  if (!model) return 4;
  const [serveur, nom] = AVEC_FOURNISSEUR.includes(harness) ? model.split(/\/(.*)/s) : [harness, model];
  // Ollama relaie aussi des modèles distants (`…-cloud`).
  return SERVEURS_DU_PC.includes(serveur) && nom && !nom.endsWith("cloud") ? 1 : 4;
}

/** Le nombre de fils saisi, entre 1 et 1000 ; `null` : le défaut. */
export const lireInstances = (texte: string): number | null => lireBorne(texte, 1, 1000);

/** Les niveaux d'effort des harness, du plus petit au plus grand. Miroir de
 * `binome_store::settings::EFFORTS`. */
const EFFORTS = ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"];

/** La plage d'effort avec ce changement ; `null` : sans borne, il n'y en a
 * plus. Une borne qui passe l'autre l'emmène. `annonces` : les efforts du
 * harness, pour ranger ceux que Binome ne connaît pas. */
export function withEfforts(actuelle: EffortRange | null | undefined, change: Partial<EffortRange>, annonces: string[]): EffortRange | null {
  const plage = { min: null, max: null, strict: false, ...actuelle, ...change };
  if (!plage.min && !plage.max) return null;
  // Une borne absente n'est dans aucun ordre.
  const ordre = [EFFORTS, annonces].find((o) => o.includes(plage.min!) && o.includes(plage.max!));
  if (!ordre || ordre.slice(ordre.indexOf(plage.min!)).includes(plage.max!)) return plage;
  const choisie = change.min ?? plage.max;
  return { ...plage, min: choisie, max: choisie };
}

/** Les deux listes ont les mêmes agents (mêmes ids, même ordre). */
export function sameIds(a: ProjectAgent[], b: ProjectAgent[]): boolean {
  return a.length === b.length && a.every((x, i) => x.id === b[i].id);
}

/** D'où vient un agent de passage, ou `null` pour un agent du projet. */
export function agentRole(_agents: ProjectAgent[], a: ProjectAgent): string | null {
  if (a.spawnedBy?.startsWith("flux:tournoi-")) return tr("dans un tournoi");
  return a.spawnedBy?.startsWith("flux:") ? tr("créé par un flux") : null;
}

/** Met `id` en tête : le premier agent est l'agent par défaut du projet.
 * Un agent de passage ne peut pas l'être. */
export function makeDefaultAgent(list: ProjectAgent[], id: string): ProjectAgent[] {
  const a = list.find((x) => x.id === id);
  return a && !a.spawnedBy ? [a, ...list.filter((x) => x !== a)] : list;
}

/** Thème lu tel quel : les anciennes valeurs `dark` et `light` deviennent
 * Encre et Papier (miroir de `binome_store::settings::Theme`). */
export function normalizeTheme(raw: string | null | undefined): Theme {
  if (raw === "encre" || raw === "dark") return "encre";
  if (raw === "papier" || raw === "light") return "papier";
  return "system";
}

export const THEME_CHOICES: { value: Theme; label: string }[] = [
  { value: "system", label: tr("Système") },
  { value: "encre", label: tr("Encre (sombre)") },
  { value: "papier", label: tr("Papier (clair)") },
];

const THEME_KEY = "binome.theme";

/** Pose le thème sur la page (sans attribut : le système choisit) et le garde
 * pour le poser dès le chargement suivant, avant la réponse du moteur. */
export function applyTheme(raw: string) {
  const theme = normalizeTheme(raw);
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  localStorage.setItem(THEME_KEY, theme);
}

/** Dernier thème posé sur ce navigateur. */
export function cachedTheme(): Theme {
  return normalizeTheme(localStorage.getItem(THEME_KEY));
}

/** Nom lisible d'une valeur choisie (modèle, effort), ou la valeur brute. */
export function choiceName(h: Harness | undefined, category: string, value: string | null): string | null {
  const o = h && optionOf(h, category);
  return o?.values.find((v) => v.value === value)?.name ?? value;
}

/** Enchaîne les écritures : chacune part à la fin de la précédente, pour que
 * le moteur les reçoive dans l'ordre (SPD-41) ; un échec ne bloque pas la suite. */
export function enSerie<A extends unknown[], R>(f: (...args: A) => Promise<R>): (...args: A) => Promise<R> {
  let file: Promise<unknown> = Promise.resolve();
  return (...args) => {
    const suivante = file.then(() => f(...args));
    file = suivante.catch(() => undefined);
    return suivante;
  };
}

/** Reprend ce que le moteur a gardé sans jamais écraser un changement plus
 * récent : une lecture partie avant lui ne le connaît pas. */
export function creerRelecture() {
  let changements = 0;
  let enRoute = 0;
  return {
    /** Un changement, de l'écran au moteur. */
    async pendant<R>(ecrire: () => Promise<R>): Promise<R> {
      // Stryker disable next-line UpdateOperator: seul compte que la valeur change.
      changements++;
      enRoute++;
      try {
        return await ecrire();
      } finally {
        enRoute--;
      }
    },
    /** Le changement encore en route relira à son tour. */
    async relire<S>(lire: () => Promise<S>, poser: (s: S) => void) {
      if (enRoute > 0) return;
      const avant = changements;
      const lu = await lire();
      if (avant === changements) poser(lu);
    },
  };
}
