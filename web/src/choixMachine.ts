import type { HarnessPrefs, LieuDeTravail } from "./api";
import { tr } from "./langues/langue";

/** Où un agent peut travailler (docs/machines.md) : « auto »,
 * « prefere:<machine> » ou « seulement:<machine> ». Avec une seule machine, il
 * n'y a rien à choisir ; un choix déjà fait reste montré, pour le défaire. */
export function montrerMachine(machines: LieuDeTravail[] | undefined, valeur: string | null | undefined): boolean {
  return (machines?.length ?? 0) > 1 || valeur != null;
}

type Option = { valeur: string; libelle: string };

/** Les choix, « » pour celui d'office. `harness` : les préférences du harness
 * d'un agent, qui les suit d'office. */
export function choixDeMachine(machines: LieuDeTravail[] | undefined, harness?: Pick<HarnessPrefs, "machine">): Option[] {
  const chacune = (machines ?? []).flatMap(({ nom, allumee }) => {
    const laquelle = allumee ? tr("« {nom} »", { nom }) : tr("« {nom} » (éteinte)", { nom });
    return [
      { valeur: `prefere:${nom}`, libelle: tr("De préférence sur {laquelle}", { laquelle }) },
      { valeur: `seulement:${nom}`, libelle: tr("Seulement sur {laquelle}", { laquelle }) },
    ];
  });
  if (!harness) return [{ valeur: "", libelle: tr("Automatique") }, ...chacune];
  const tous = [{ valeur: "auto", libelle: tr("Automatique") }, ...chacune];
  const sien = harness.machine ?? "auto";
  const libelle = tous.find((o) => o.valeur === sien)?.libelle ?? sien;
  return [{ valeur: "", libelle: tr("Comme son harness ({libelle})", { libelle }) }, ...tous];
}
