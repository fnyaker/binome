import { createSignal, onCleanup } from "solid-js";

/** Un geste qui ne se rattrape pas : le premier appui demande confirmation à
 * la même place, le second agit. Quitter le bouton annule. */
export default function BoutonSur(props: {
  libelle: string;
  /** Ce que dit le bouton une fois pressé. */
  confirmer: string;
  /** Le nom complet, pour un lecteur d'écran. */
  nom?: string;
  disabled?: boolean;
  onConfirme: () => void;
}) {
  const [arme, setArme] = createSignal(false);
  let retour: ReturnType<typeof setTimeout> | undefined;
  const desarmer = () => {
    clearTimeout(retour);
    setArme(false);
  };
  onCleanup(() => clearTimeout(retour));
  return (
    <button
      type="button"
      class="link small"
      classList={{ "bouton-sur": arme() }}
      aria-label={arme() ? `${props.confirmer}${props.nom ? ` : ${props.nom}` : ""}` : (props.nom ?? props.libelle)}
      disabled={props.disabled}
      onBlur={desarmer}
      onClick={() => {
        if (arme()) {
          desarmer();
          return props.onConfirme();
        }
        setArme(true);
        retour = setTimeout(desarmer, 5000);
      }}
    >
      {arme() ? props.confirmer : props.libelle}
    </button>
  );
}
