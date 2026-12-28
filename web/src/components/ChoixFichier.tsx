import { createSignal } from "solid-js";

import Icone from "./Icone";
import { tr } from "../langues/langue";

/** Choisir un fichier, ou le déposer. */
export function ChoixFichier(props: { accepte: string; occupe: boolean; enCours: string; onFichier: (f: File) => void }) {
  const [dessus, setDessus] = createSignal(false);
  let champ!: HTMLInputElement;
  const prendre = (f: File | undefined) => {
    if (f && !props.occupe) props.onFichier(f);
    // Le même fichier se choisit une seconde fois.
    champ.value = "";
  };
  return (
    <div
      class="choix-fichier"
      classList={{ dessus: dessus() }}
      onDragOver={(e) => (e.preventDefault(), setDessus(true))}
      onDragLeave={() => setDessus(false)}
      onDrop={(e) => {
        e.preventDefault();
        setDessus(false);
        prendre(e.dataTransfer?.files[0]);
      }}
    >
      <input ref={champ} type="file" hidden aria-hidden="true" tabindex="-1" accept={props.accepte} onChange={(e) => prendre(e.currentTarget.files?.[0])} />
      <button type="button" autofocus aria-busy={props.occupe} disabled={props.occupe} onClick={() => champ.click()}>
        <Icone nom="dossier" taille={16} />
        {props.occupe ? props.enCours : tr("Choisir un fichier…")}
      </button>
      <span class="muted small">{tr("ou dépose-le ici")}</span>
    </div>
  );
}
