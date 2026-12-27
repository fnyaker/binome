import { For, Index, Show, createResource, createSignal } from "solid-js";

import "./entretien.css";
import { LignePlace, api } from "../api";
import { errorText } from "../dossiers";
import { detail, poids, rendu, resumePlace } from "../entretien";
import { Groupe } from "./Ligne";

/** Rubrique « Entretien » des réglages (docs/entretien.md). */
export default function EntretienSection() {
  return <PlaceDisque />;
}

/** Ce que Binome prend sur le disque, à nettoyer ligne par ligne. */
function PlaceDisque() {
  const [lu, { refetch }] = createResource(api.place);
  const [occupe, setOccupe] = createSignal(false);
  const [message, setMessage] = createSignal("");
  const [erreur, setErreur] = createSignal<string | null>(null);
  /** La ligne dont on lit ce qui sera perdu. */
  const [demandee, setDemandee] = createSignal<string | null>(null);
  // Pendant une relecture, l'ancien compte reste à l'écran.
  const place = () => (lu.error ? undefined : lu.latest);

  const relire = async () => {
    setMessage("");
    setErreur(null);
    await refetch();
  };
  const nettoyer = async (l: LignePlace) => {
    setOccupe(true);
    setErreur(null);
    setMessage("");
    try {
      await api.nettoyer(l.cle);
      setMessage(`${l.nom} : c'est nettoyé.`);
    } catch (e) {
      setErreur(errorText(e));
    }
    setDemandee(null);
    await refetch();
    setOccupe(false);
  };

  const ligne = (l: LignePlace) => (
    <li data-place={l.cle}>
      <div class="element-texte">
        <span>{l.nom}</span>
        <span class="ligne-aide">{[detail(l), poids(l.octets), l.sert].filter(Boolean).join(" · ")}</span>
      </div>
      <Show when={!l.sert && demandee() !== l.cle}>
        <div class="element-actions">
          <button class="petit discret" disabled={occupe()} aria-label={`Nettoyer ${l.nom}`} onClick={() => setDemandee(l.cle)}>
            Nettoyer
          </button>
        </div>
      </Show>
      <Show when={demandee() === l.cle}>
        <div class="place-perte" role="group" aria-label={`Nettoyer ${l.nom} ?`}>
          <p>
            <strong>Ce qui sera perdu.</strong> {l.perte} Le nettoyage {rendu(l)}.
          </p>
          <button class="petit" disabled={occupe()} ref={(b) => queueMicrotask(() => b.focus())} onClick={() => setDemandee(null)}>
            Garder
          </button>
          <button class="petit danger" disabled={occupe()} onClick={() => void nettoyer(l)}>
            {occupe() ? "Nettoyage…" : "Nettoyer pour de bon"}
          </button>
        </div>
      </Show>
    </li>
  );

  return (
    <Groupe cle="Place sur le disque" titre="Place sur le disque" nu>
      <div class="entretien-tete" aria-busy={lu.loading}>
        <p role="status">{message() || (place() ? resumePlace(place()!) : lu.error ? "" : "Binome pèse ce qu'il garde…")}</p>
        <button onClick={() => void relire()} disabled={occupe() || lu.loading}>
          Peser à nouveau
        </button>
      </div>
      <Show when={erreur() ?? (lu.error && errorText(lu.error))}>
        {(texte) => (
          <p class="error small" role="alert">
            {texte()}
          </p>
        )}
      </Show>
      <div class="liste-projets">
        <Index each={place()?.postes ?? []}>
          {(p) => (
            <details data-poste={p().cle}>
              <summary>
                <span class="element-nom">{p().nom}</span>
                <span class="small muted">{poids(p().octets)}</span>
              </summary>
              <p class="place-aide">{p().aide}</p>
              <For each={p().erreurs}>
                {(e) => <p class="place-aide">{e}</p>}
              </For>
              <ul class="liste-sauvegardes" role="list">
                <For each={p().lignes} fallback={<li class="muted small">Rien pour l'instant.</li>}>
                  {ligne}
                </For>
              </ul>
            </details>
          )}
        </Index>
      </div>
    </Groupe>
  );
}
