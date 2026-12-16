// Réglages : règles pures partagées par les écrans de réglages et de projet.

import type { AgentPrefs, ConfigOption, DetectedAgent, ProjectAgent, Settings, Theme } from "./api";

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

export function agentPrefs(s: Settings, id: string): AgentPrefs {
  const saved: Partial<AgentPrefs> | undefined = s.agents[id];
  return { enabled: true, model: null, effort: null, ...saved };
}

/** Nouveaux réglages avec les préférences de `id` modifiées. Un agent
 * désactivé cesse d'être l'agent par défaut. */
export function withAgentPrefs(s: Settings, id: string, patch: Partial<AgentPrefs>): Settings {
  const prefs = { ...agentPrefs(s, id), ...patch };
  return {
    ...s,
    agents: { ...s.agents, [id]: prefs },
    defaultAgent: !prefs.enabled && s.defaultAgent === id ? null : s.defaultAgent,
  };
}

/** Option de session d'un agent prêt, par catégorie (`model`, `thought_level`). */
export function optionOf(a: DetectedAgent, category: string): ConfigOption | undefined {
  if (a.status.state !== "ready") return undefined;
  return a.status.handshake.options.find((o) => o.category === category);
}

export function addProjectAgent(list: ProjectAgent[], id: string, s: Settings): ProjectAgent[] {
  if (list.some((a) => a.id === id)) return list;
  const { model, effort } = agentPrefs(s, id);
  return [...list, { id, model, effort }];
}

export function removeProjectAgent(list: ProjectAgent[], id: string): ProjectAgent[] {
  return list.filter((a) => a.id !== id);
}

export function updateProjectAgent(
  list: ProjectAgent[],
  id: string,
  patch: Partial<Omit<ProjectAgent, "id">>,
): ProjectAgent[] {
  return list.map((a) => (a.id === id ? { ...a, ...patch } : a));
}

/** Met `id` en tête : le premier agent est l'agent par défaut du projet. */
export function makeDefaultAgent(list: ProjectAgent[], id: string): ProjectAgent[] {
  const a = list.find((x) => x.id === id);
  return a ? [a, ...list.filter((x) => x !== a)] : list;
}

export function applyTheme(theme: Theme) {
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
}

/** Nom lisible d'une valeur choisie (modèle, effort), ou la valeur brute. */
export function choiceName(a: DetectedAgent | undefined, category: string, value: string | null): string | null {
  const o = a && optionOf(a, category);
  return o?.values.find((v) => v.value === value)?.name ?? value;
}
