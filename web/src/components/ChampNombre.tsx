import { lireBorne } from "../nombre";

/** Un nombre borné : une valeur trop grande ou trop petite est ramenée à la
 * borne, une saisie illisible laisse la valeur d'avant, et le champ le montre. */
export default function ChampNombre(props: {
  label: string;
  value: number;
  min: number;
  max: number;
  pas?: number;
  disabled?: boolean;
  onChange: (n: number) => void;
}) {
  return (
    <input
      type="number"
      min={props.min}
      max={props.max}
      step={props.pas ?? 1}
      aria-label={props.label}
      disabled={props.disabled}
      value={props.value}
      onChange={(e) => {
        const n = lireBorne(e.currentTarget.value, props.min, props.max, props.pas) ?? props.value;
        e.currentTarget.value = String(n);
        if (n !== props.value) props.onChange(n);
      }}
    />
  );
}
