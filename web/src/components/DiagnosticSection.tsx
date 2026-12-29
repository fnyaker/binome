import { For, Show, createResource, createSignal } from "solid-js";

import "../diagnostic.css";
import { api } from "../api";
import { ETATS, bilan, parGroupe, rapport, redetecter } from "../diagnostic";
import { errorText } from "../dossiers";
import { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Rubrique « Diagnostic » : ce dont Binome se sert sur ce PC, ce qui manque,
 * pourquoi et quoi faire (docs/diagnostic.md). */
export default function DiagnosticSection() {
  const [lu, { refetch }] = createResource(() => api.diagnostic());
  const [occupe, setOccupe] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [copie, setCopie] = createSignal(false);
  // Relu : l'ancien reste à l'écran jusqu'au nouveau.
  const d = () => (lu.error ? undefined : lu.latest);

  const relancer = async () => {
    setOccupe(true);
    setErreur(null);
    setCopie(false);
    try {
      await redetecter();
      await refetch();
    } catch (e) {
      setErreur(errorText(e));
    }
    setOccupe(false);
  };
  const copier = async () => {
    try {
      await navigator.clipboard.writeText(rapport(d()!));
      setCopie(true);
    } catch {
      setErreur(tr("Le navigateur a refusé la copie."));
    }
  };

  return (
    <>
      <Groupe cle={tr("Diagnostic du PC")} nu>
        <div class="diagnostic-tete" aria-busy={occupe() || lu.loading}>
          <p role="status">{occupe() || !d() ? (lu.error ? "" : tr("Binome regarde ce PC…")) : bilan(d()!.points)}</p>
          <button onClick={copier} disabled={!d()} title={tr("Sans secret ni nom de ton dossier personnel")}>
            {copie() ? tr("Rapport copié") : tr("Copier le rapport")}
          </button>
          <button onClick={relancer} disabled={occupe() || lu.loading}>{tr("Relancer")}</button>
        </div>
        <Show when={erreur() ?? (lu.error && errorText(lu.error))}>
          <p class="error small" role="alert">
            {erreur() ?? errorText(lu.error)}
          </p>
        </Show>
      </Groupe>
      <For each={parGroupe(d()?.points ?? [])}>
        {([nom, points]) => (
          <Groupe titre={nom}>
            <ul class="diagnostic-points" role="list">
              <For each={points}>
                {(p) => (
                  <li data-point={p.nom}>
                    <strong>{p.nom}</strong>
                    <span class={`chip ${ETATS[p.etat].classe}`}>{ETATS[p.etat].nom}</span>
                    <p>
                      {p.detail}
                      <Show when={p.cause}>. {p.cause}</Show>
                    </p>
                    <Show when={p.faire}>
                      <p class="diagnostic-faire">{p.faire}</p>
                    </Show>
                  </li>
                )}
              </For>
            </ul>
          </Groupe>
        )}
      </For>
    </>
  );
}
