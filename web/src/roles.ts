// Les rôles des agents : une consigne, un modèle conseillé et des droits,
// partagés par tous les projets (voir docs/roles.md).

import type { ProjectAgent, Role } from "./api";
import { tr } from "./langues/langue";

const cle = (nom: string) => nom.trim().toLowerCase();

export const roleDe = (roles: Role[], id: string | null | undefined): Role | undefined => roles.find((r) => r.id === id);

/** « Nouveau rôle », sinon « Nouveau rôle 2 »… */
export function ajouterRole(roles: Role[], id: string = crypto.randomUUID()): Role[] {
  const pris = new Set(roles.map((r) => cle(r.name)));
  let name = tr("Nouveau rôle");
  for (let n = 2; pris.has(cle(name)); n++) name = tr("Nouveau rôle {n}", { n });
  return [...roles, { id, name, prompt: "" }];
}

export const changerRole = (roles: Role[], id: string, change: Partial<Role>): Role[] =>
  roles.map((r) => (r.id === id ? { ...r, ...change } : r));

/** Pourquoi le rôle `id` ne peut pas s'appeler `nom`. Miroir de
 * `binome_store::roles::validate`. */
export function erreurNomRole(roles: Role[], id: string, nom: string): string | null {
  if (!cle(nom)) return tr("un rôle doit avoir un nom");
  return roles.some((r) => r.id !== id && cle(r.name) === cle(nom)) ? tr("un rôle s'appelle déjà « {nom} »", { nom: nom.trim() }) : null;
}

/** Ce que reçoit un agent avec un rôle : le modèle conseillé avec, s'il y en a
 * un ; il reste libre d'en changer ensuite. */
export function donnerRole(role: Role | undefined): Partial<ProjectAgent> {
  if (!role) return { role: null };
  const a = role.advised;
  return a ? { role: role.id, harness: a.harness, model: a.model ?? null, effort: a.effort ?? null } : { role: role.id };
}
