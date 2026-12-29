// « Ouvrir un fichier partagé » : ses cartes, ses flux et ses rôles, à garder
// un par un (docs/partage.md § 2).

import { For, Show, createSignal } from "solid-js";

import { errorText } from "../dossiers";
import { type Objet, direDeja, echangeApi, libelleGenre, lireFichier } from "../echange";
import { ChoixFichier } from "./ChoixFichier";
import Modal from "./Modal";
import "../echange.css";
import { tr } from "../langues/langue";

interface Lu {
  fichier: unknown;
  objets: Objet[];
  ecarts: string[];
}

export default function OuvrirPartage(props: {
  /** Le projet qui reçoit ; aucun : pour tous les projets. */
  projet?: string;
  onGarde: () => unknown;
  onClose: () => void;
}) {
  const [lu, setLu] = createSignal<Lu | null>(null);
  const [choisis, setChoisis] = createSignal<string[]>([]);
  const [commun, setCommun] = createSignal(!props.projet);
  const [occupe, setOccupe] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);
  const [poses, setPoses] = createSignal<string[] | null>(null);
  const agir = async (f: () => Promise<void>) => {
    setOccupe(true);
    setEchec(null);
    try {
      await f();
    } catch (e) {
      setEchec(errorText(e));
    }
    setOccupe(false);
  };
  const ouvrir = (f: File) =>
    agir(async () => {
      const fichier = await lireFichier(f);
      const r = await echangeApi.ouvrir<{ objets: Objet[]; ecarts: string[] }>({ projet: props.projet, fichier });
      setLu({ fichier, ...r });
      setChoisis(r.objets.filter((o) => o.deja !== "identique").map((o) => o.cle));
    });
  const garder = () =>
    agir(async () => {
      const r = await echangeApi.ouvrir<{ poses: string[] }>({
        projet: props.projet,
        niveau: commun() ? "commun" : "projet",
        fichier: lu()!.fichier,
        garder: choisis(),
      });
      await props.onGarde();
      setPoses(r.poses);
    });
  const basculer = (cle: string) => setChoisis(choisis().includes(cle) ? choisis().filter((c) => c !== cle) : [...choisis(), cle]);
  /** Un rôle vaut toujours pour tous les projets. */
  const desModeles = () => lu()?.objets.some((o) => o.genre !== "role") ?? false;
  return (
    <Modal
      title={tr("Ouvrir un fichier partagé")}
      onClose={props.onClose}
      pied={
        lu() && (
          <Show when={!poses()} fallback={<button onClick={props.onClose}>{tr("Fermer")}</button>}>
            <button class="primary" disabled={occupe() || choisis().length === 0} onClick={garder}>{tr("Garder ({nombre})", { nombre: choisis().length })}</button>
          </Show>
        )
      }
    >
      <Show when={echec()}>
        <p class="error" role="alert">
          {echec()}
        </p>
      </Show>
      <Show when={poses()}>
        {(p) => (
          <p role="status">
            {p().length === 0 ? tr("Tout y était déjà.") : tr("Gardés : {noms}.", { noms: p().join(", ") })}
            <Show when={desModeles() && p().length > 0}>{" "}{tr("Les cartes se posent depuis « Modèles », les flux depuis « Nouveau flux ».")}</Show>
          </p>
        )}
      </Show>
      <Show when={!lu()}>
        <p class="muted">{tr("Des cartes, des canevas, des flux ou des rôles qu'on t'a donnés. Tu vois ce que contient le fichier avant d'en garder.")}</p>
        <ChoixFichier accepte=".json,application/json" occupe={occupe()} enCours={tr("Lecture…")} onFichier={ouvrir} />
      </Show>
      <Show when={!poses() && lu()}>
        {(l) => (
          <>
            <ul class="partage-objets" role="list">
              <For each={l().objets} fallback={<li class="vide">{tr("Rien d'utilisable dans ce fichier.")}</li>}>
                {(o) => (
                  <li>
                    <label>
                      <input type="checkbox" checked={choisis().includes(o.cle)} disabled={o.deja === "identique"} onChange={() => basculer(o.cle)} />
                      <span class="partage-objet">
                        <span>
                          <strong>{o.nom}</strong> <span class="chip">{libelleGenre(o.genre)}</span>
                        </span>
                        <Show when={o.description}>
                          <span class="muted small">{o.description}</span>
                        </Show>
                        <Show when={o.reseau?.length}>
                          <span class="small">{tr("Demandera à joindre : {adresses}", { adresses: o.reseau!.join(", ") })}</span>
                        </Show>
                        <Show when={o.deja}>
                          <span class="muted small">{direDeja(o.deja)}</span>
                        </Show>
                      </span>
                    </label>
                  </li>
                )}
              </For>
            </ul>
            <Show when={l().ecarts.length > 0}>
              <details>
                <summary>{tr("Illisible, laissé de côté ({nombre})", { nombre: l().ecarts.length })}</summary>
                <ul class="small">
                  <For each={l().ecarts}>{(t) => <li>{t}</li>}</For>
                </ul>
              </details>
            </Show>
            <Show when={props.projet && desModeles()}>
              <label class="param-case">
                <input type="checkbox" checked={commun()} onChange={(e) => setCommun(e.currentTarget.checked)} />
                {tr("Disponible dans tous les projets")}
              </label>
            </Show>
          </>
        )}
      </Show>
    </Modal>
  );
}
