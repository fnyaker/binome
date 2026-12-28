// Dossiers supplémentaires partagés avec les agents : règles pures des
// réglages et des réglages du projet (voir docs/dossiers.md).

import type { ExtraFolder, ProjectAgent } from "./api";
import { tr } from "./langues/langue";

/** Miroir de `binome_store::folders::FOLDER_NAME_LIMIT`. */
export const FOLDER_NAME_LIMIT = 64;

const key = (name: string) => name.trim().toLowerCase();

// Ce qu'un nom ne peut pas contenir : séparateurs de chemin et de `-v`,
// caractères de contrôle.
const FORBIDDEN = /[/\\:,\p{Cc}]/u;

/** Erreur si le dossier d'indice `index` ne peut pas s'appeler `name`.
 * Miroir de `binome_store::folders::validate_name` et de l'unicité. */
export function folderNameError(list: ExtraFolder[], index: number, name: string): string | null {
  const n = name.trim();
  if (n === "") return tr("un dossier doit avoir un nom");
  if ([...n].length > FOLDER_NAME_LIMIT) return tr("le nom de dossier « {n} » dépasse {FOLDER_NAME_LIMIT} caractères", { n, FOLDER_NAME_LIMIT });
  if (n.startsWith(".")) return tr("le nom de dossier « {n} » ne peut pas commencer par un point", { n });
  if (FORBIDDEN.test(n)) {
    return tr("le nom de dossier « {n} » ne peut contenir ni / ni \\ ni : ni , ni caractère de contrôle", { n });
  }
  if (list.some((f, i) => i !== index && key(f.name) === key(n))) return tr("deux dossiers s'appellent « {key} »", { key: key(n) });
  return null;
}

/** Le dernier élément d'un chemin. */
export function baseName(path: string): string {
  return path.split("/").filter((p) => p !== "").pop() ?? "";
}

/** Un nom sûr tiré d'un nom de dossier : séparateurs remplacés, points de
 * tête retirés, 64 caractères au plus ; « Dossier » s'il ne reste rien. */
export function safeName(raw: string): string {
  const name = [...raw.replace(new RegExp(FORBIDDEN.source, "gu"), "-").replace(/^\.+/, "").trim()]
    .slice(0, FOLDER_NAME_LIMIT)
    .join("");
  return name === "" ? tr("Dossier") : name;
}

/** `wanted`, sinon `wanted 2`, `wanted 3`… : un nom libre dans la liste. */
export function uniqueFolderName(list: ExtraFolder[], wanted: string): string {
  const taken = new Set(list.map((f) => key(f.name)));
  let name = wanted;
  for (let n = 2; taken.has(key(name)); n++) {
    const suffix = ` ${n}`;
    name = [...wanted].slice(0, FOLDER_NAME_LIMIT - suffix.length).join("") + suffix;
  }
  return name;
}

/** Ajoute le dossier `path`, en lecture seule, nommé d'après son dernier
 * élément ; un chemin déjà présent ne s'ajoute pas deux fois. */
export function addFolder(list: ExtraFolder[], path: string): ExtraFolder[] {
  if (list.some((f) => f.path === path)) return list;
  return [...list, { path, name: uniqueFolderName(list, safeName(baseName(path))), write: false }];
}

export function renameFolder(list: ExtraFolder[], index: number, name: string): ExtraFolder[] {
  return list.map((f, i) => (i === index ? { ...f, name: name.trim() } : f));
}

export function setFolderWrite(list: ExtraFolder[], index: number, write: boolean): ExtraFolder[] {
  return list.map((f, i) => (i === index ? { ...f, write } : f));
}

export function removeFolder(list: ExtraFolder[], index: number): ExtraFolder[] {
  return list.filter((_, i) => i !== index);
}

/** Les dossiers des réglages vus d'un projet : `replaced` quand un dossier du
 * projet porte le même nom. */
export function inherited(app: ExtraFolder[], project: ExtraFolder[]): { folder: ExtraFolder; replaced: boolean }[] {
  return app.map((folder) => ({ folder, replaced: project.some((p) => key(p.name) === key(folder.name)) }));
}

/** Les dossiers d'un projet : ceux des réglages (remplacés à leur place par
 * ceux du projet du même nom), puis ceux du projet. Miroir de
 * `binome_store::folders::effective`. */
export function effectiveFolders(app: ExtraFolder[], project: ExtraFolder[]): ExtraFolder[] {
  const replaced = app.map((a) => project.find((p) => key(p.name) === key(a.name)) ?? a);
  return [...replaced, ...project.filter((p) => !app.some((a) => key(a.name) === key(p.name)))];
}

/** L'agent voit-il le dossier `name` ? */
export function agentSees(agent: ProjectAgent, name: string): boolean {
  return agent.folders == null || agent.folders.some((n) => key(n) === key(name));
}

/** Tous les dossiers (`null`) ou une sélection pour l'agent `id`. */
export function setSelection(agents: ProjectAgent[], id: string, folders: string[] | null): ProjectAgent[] {
  return agents.map((a) => (a.id === id ? { ...a, folders } : a));
}

/** Coche ou décoche `name` dans la sélection de l'agent `id` ; sans effet
 * pour un agent qui voit tous les dossiers. */
export function toggleFolder(agents: ProjectAgent[], id: string, name: string): ProjectAgent[] {
  const a = agents.find((x) => x.id === id);
  if (!a?.folders) return agents;
  const has = a.folders.some((n) => key(n) === key(name));
  return setSelection(agents, id, has ? a.folders.filter((n) => key(n) !== key(name)) : [...a.folders, name]);
}

/** Les sélections suivent le renommage d'un dossier. */
export function renameInSelections(agents: ProjectAgent[], from: string, to: string): ProjectAgent[] {
  if (from === to) return agents;
  return agents.map((a) =>
    a.folders?.some((n) => key(n) === key(from))
      ? { ...a, folders: a.folders.map((n) => (key(n) === key(from) ? to : n)) }
      : a,
  );
}

export function rightLabel(write: boolean): string {
  return write ? tr("lecture et écriture") : tr("lecture seule");
}

/** Le dossier de travail d'un projet, en mots. */
export function workdirLabel(workdir: string | null | undefined): string {
  return workdir ?? tr("espace-agents, dans le dossier du projet");
}

/** Le message d'une erreur du moteur, sans son code HTTP. */
export function errorText(e: unknown): string {
  return e instanceof Error ? e.message.replace(/^\d{3} /, "") : String(e);
}
