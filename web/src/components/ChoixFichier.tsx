import { createSignal } from "solid-js";

import Icone from "./Icone";
import { tr } from "../langues/langue";

type Pris = { onFichier: (f: File) => void } | { onFichiers: (f: File[]) => void };

/** Choisir un fichier, ou plusieurs, ou les déposer. */
export function ChoixFichier(props: { accepte: string; occupe: boolean; enCours: string } & Pris) {
  const plusieurs = () => "onFichiers" in props;
  const [dessus, setDessus] = createSignal(false);
  let champ!: HTMLInputElement;
  const prendre = (liste: FileList | null | undefined) => {
    const f = [...(liste ?? [])];
    if (f.length > 0 && !props.occupe) {
      if ("onFichiers" in props) props.onFichiers(f);
      else props.onFichier(f[0]);
    }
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
        prendre(e.dataTransfer?.files);
      }}
    >
      <input ref={champ} type="file" hidden aria-hidden="true" tabindex="-1" accept={props.accepte} multiple={plusieurs()} onChange={(e) => prendre(e.currentTarget.files)} />
      <button type="button" autofocus aria-busy={props.occupe} disabled={props.occupe} onClick={() => champ.click()}>
        <Icone nom="dossier" taille={16} />
        {props.occupe ? props.enCours : plusieurs() ? tr("Choisir des fichiers…") : tr("Choisir un fichier…")}
      </button>
      <span class="muted small">{plusieurs() ? tr("ou dépose-les ici") : tr("ou dépose-le ici")}</span>
    </div>
  );
}
