import type { HarnessPrefs, LieuDeTravail } from "./api";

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
    const laquelle = `« ${nom} »${allumee ? "" : " (éteinte)"}`;
    return [
      { valeur: `prefere:${nom}`, libelle: `De préférence sur ${laquelle}` },
      { valeur: `seulement:${nom}`, libelle: `Seulement sur ${laquelle}` },
    ];
  });
  if (!harness) return [{ valeur: "", libelle: "Automatique" }, ...chacune];
  const tous = [{ valeur: "auto", libelle: "Automatique" }, ...chacune];
  const sien = harness.machine ?? "auto";
  const libelle = tous.find((o) => o.valeur === sien)?.libelle ?? sien;
  return [{ valeur: "", libelle: `Comme son harness (${libelle})` }, ...tous];
}
