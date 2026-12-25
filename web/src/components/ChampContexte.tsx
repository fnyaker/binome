import { lireNombre } from "../contexte";
import type { Lien } from "./Ligne";

/** Champ d'un réglage de contexte (`contextMax` en jetons, `compactAt` en %) :
 * vide, il hérite ; une valeur hors bornes est refusée et le champ revient à
 * la valeur enregistrée. */
export default function ChampContexte(props: Partial<Lien> & {
  label: string;
  cle: "contextMax" | "compactAt";
  value: number | null | undefined;
  /** La valeur héritée, en mots. */
  placeholder: string;
  onChange: (v: number | null) => void;
}) {
  return (
    <input
      type="number"
      class="champ-contexte"
      id={props.id}
      aria-describedby={props["aria-describedby"]}
      step="1"
      min={props.cle === "contextMax" ? 1000 : 0}
      max={props.cle === "contextMax" ? 100000000 : 100}
      aria-label={props.label}
      placeholder={props.placeholder}
      value={props.value ?? ""}
      onChange={(e) => {
        const v = lireNombre(e.currentTarget.value, props.cle);
        if (v === undefined) e.currentTarget.value = String(props.value ?? "");
        else props.onChange(v);
      }}
    />
  );
}
