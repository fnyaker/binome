import { createSignal, onCleanup } from "solid-js";

import Icone from "./Icone";
import { tr } from "../langues/langue";

/** Copie un texte ; la coche dit que c'est fait, puis s'efface. */
export default function BoutonCopier(props: { texte: () => string; libelle: string }) {
  const [etat, setEtat] = createSignal<"pret" | "fait" | "echec">("pret");
  let minuteur: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(minuteur));
  const copier = async () => {
    setEtat(await navigator.clipboard.writeText(props.texte()).then(() => "fait" as const, () => "echec" as const));
    clearTimeout(minuteur);
    minuteur = setTimeout(() => setEtat("pret"), 2000);
  };
  const dit = () => ({ pret: props.libelle, fait: tr("Copié"), echec: tr("Copie refusée par le navigateur") })[etat()];
  return (
    <button class="icon copier" classList={{ [etat()]: true }} aria-label={dit()} title={dit()} onClick={copier}>
      <Icone nom={etat() === "fait" ? "coche" : etat() === "echec" ? "fermer" : "copier"} taille={14} />
    </button>
  );
}
