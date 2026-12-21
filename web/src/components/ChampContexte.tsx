import { lireNombre } from "../contexte";

/** Champ d'un réglage de contexte (`contextMax` en jetons, `compactAt` en %) :
 * vide, il hérite ; une valeur hors bornes est refusée et le champ revient à
 * la valeur enregistrée. */
export default function ChampContexte(props: {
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
      class="mono champ-contexte"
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
