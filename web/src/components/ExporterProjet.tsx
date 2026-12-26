// « Exporter le projet » : tout le projet dans un fichier (docs/partage.md § 1).

import { For, Show, createSignal } from "solid-js";

import type { ProjectInfo } from "../api";
import { errorText } from "../dossiers";
import { type Sorti, direTaille, echangeApi, enregistrer } from "../echange";
import Icone from "./Icone";
import Ligne, { Groupe } from "./Ligne";
import "../echange.css";

export default function ExporterProjet(props: { projet: ProjectInfo }) {
  const [fichiers, setFichiers] = createSignal(true);
  const [conversation, setConversation] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  const [sorti, setSorti] = createSignal<Sorti | null>(null);
  const [echec, setEchec] = createSignal<string | null>(null);
  const exporter = async () => {
    setOccupe(true);
    setEchec(null);
    setSorti(null);
    try {
      const r = await echangeApi.exporter(props.projet.id, { fichiers: fichiers(), conversation: conversation() });
      enregistrer(r.nom, r.contenu);
      setSorti(r);
    } catch (e) {
      setEchec(errorText(e));
    }
    setOccupe(false);
  };
  return (
    <Groupe
      titre="Exporter le projet"
      aide="Un fichier à garder ou à donner, qui s'importe depuis l'accueil. Les secrets, les accords, les dossiers partagés et l'historique n'y sont jamais."
    >
      <Ligne nom="Avec les fichiers du projet" aide="Sauf .git, les dossiers qui se refont seuls et ce qui a l'air d'un secret (.env, clés).">
        {(l) => <input {...l} type="checkbox" checked={fichiers()} onChange={(e) => setFichiers(e.currentTarget.checked)} />}
      </Ligne>
      <Ligne nom="Avec la conversation" aide="Tous les messages et leurs images. Relis-les avant de donner le fichier à quelqu'un.">
        {(l) => <input {...l} type="checkbox" checked={conversation()} onChange={(e) => setConversation(e.currentTarget.checked)} />}
      </Ligne>
      <div class="groupe-pied">
        <Show when={sorti()}>
          {(s) => (
            <div class="echange-bilan" role="status">
              <p>
                « {s().nom} » est enregistré ({direTaille(s().contenu.size)}).
              </p>
              <Show when={s().ecarts.length > 0}>
                <details open={s().ecarts.length <= 5}>
                  <summary>Laissé de côté ({s().ecarts.length})</summary>
                  <ul class="small">
                    <For each={s().ecarts}>{(e) => <li>{e}</li>}</For>
                  </ul>
                </details>
              </Show>
            </div>
          )}
        </Show>
        <Show when={echec()}>
          <p class="error" role="alert">
            {echec()}
          </p>
        </Show>
        <button type="button" class="primary" disabled={occupe()} onClick={exporter}>
          <Icone nom="telecharger" taille={16} />
          {occupe() ? "Export en cours…" : "Exporter"}
        </button>
      </div>
    </Groupe>
  );
}
