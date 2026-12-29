// « Exporter le projet » : tout le projet dans un fichier (docs/partage.md § 1).

import { For, Show, createResource, createSignal } from "solid-js";

import type { ProjectInfo } from "../api";
import { errorText } from "../dossiers";
import { type Sorti, direTaille, echangeApi, enregistrer } from "../echange";
import { cocheesAuDepart, emportables, pluginsApi, pourquoiPas } from "../plugins";
import Icone from "./Icone";
import Ligne, { Groupe } from "./Ligne";
import "../echange.css";
import { tr } from "../langues/langue";

export default function ExporterProjet(props: { projet: ProjectInfo }) {
  const [fichiers, setFichiers] = createSignal(true);
  const [conversation, setConversation] = createSignal(false);
  const [duProjet] = createResource(() => pluginsApi.duProjet(props.projet.id).then(emportables));
  // Lire une ressource en échec relance son erreur.
  const plugins = () => (duProjet.error ? [] : (duProjet() ?? []));
  /** Ceux que l'humain a cochés ou décochés ; `null` : comme au départ. */
  const [choix, setChoix] = createSignal<string[] | null>(null);
  const choisis = () => choix() ?? cocheesAuDepart(plugins());
  const basculer = (nom: string) => setChoix(choisis().includes(nom) ? choisis().filter((n) => n !== nom) : [...choisis(), nom]);
  const [occupe, setOccupe] = createSignal(false);
  const [sorti, setSorti] = createSignal<Sorti | null>(null);
  const [echec, setEchec] = createSignal<string | null>(null);
  const exporter = async () => {
    setOccupe(true);
    setEchec(null);
    setSorti(null);
    try {
      const r = await echangeApi.exporter(props.projet.id, {
        fichiers: fichiers(),
        conversation: conversation(),
        ...(plugins().length > 0 ? { plugins: choisis() } : {}),
      });
      enregistrer(r.nom, r.contenu);
      setSorti(r);
    } catch (e) {
      setEchec(errorText(e));
    }
    setOccupe(false);
  };
  return (
    <Groupe
      titre={tr("Exporter le projet")}
      aide={tr("Un fichier à garder ou à donner, qui s'importe depuis l'accueil. Les secrets, les accords, les dossiers partagés et l'historique n'y sont jamais.")}
    >
      <Ligne nom={tr("Avec les fichiers du projet")} aide={tr("Sauf .git, les dossiers qui se refont seuls et ce qui a l'air d'un secret (.env, clés).")}>
        {(l) => <input {...l} type="checkbox" checked={fichiers()} onChange={(e) => setFichiers(e.currentTarget.checked)} />}
      </Ligne>
      <Ligne nom={tr("Avec la conversation")} aide={tr("Tous les messages et leurs images. Relis-les avant de donner le fichier à quelqu'un.")}>
        {(l) => <input {...l} type="checkbox" checked={conversation()} onChange={(e) => setConversation(e.currentTarget.checked)} />}
      </Ligne>
      <For each={plugins()}>
        {(f) => (
          <Ligne
            nom={tr("Avec le plugin « {nom} »", { nom: f.nom })}
            aide={pourquoiPas(f) ?? tr("Version {version}, {direTaille}. Sans lui, seuls son nom, sa version et son adresse partent : celui qui reçoit devra le trouver.", { version: f.version, direTaille: direTaille(f.poids) })}
          >
            {(l) => <input {...l} type="checkbox" checked={choisis().includes(f.nom)} disabled={!f.redistribuable} onChange={() => basculer(f.nom)} />}
          </Ligne>
        )}
      </For>
      <Show when={duProjet.error}>
        <p class="error small acces-note" role="alert">
          {errorText(duProjet.error)}
        </p>
      </Show>
      <div class="groupe-pied">
        <Show when={sorti()}>
          {(s) => (
            <div class="echange-bilan" role="status">
              <p>{tr("« {nom} » est enregistré ({direTaille}).", { nom: s().nom, direTaille: direTaille(s().contenu.size) })}</p>
              <Show when={s().ecarts.length > 0}>
                <details open={s().ecarts.length <= 5}>
                  <summary>{tr("Laissé de côté ({length})", { length: s().ecarts.length })}</summary>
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
          {occupe() ? tr("Export en cours…") : tr("Exporter")}
        </button>
      </div>
    </Groupe>
  );
}
