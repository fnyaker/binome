import { For, Show, createResource, createSignal } from "solid-js";

import { ProjetSauvegarde, Sauvegarde, Settings, api } from "../api";
import { errorText } from "../dossiers";
import { avecDossier, avecExclus, decrire, retour } from "../sauvegardes";
import BoutonSur from "./BoutonSur";
import ChampNombre from "./ChampNombre";

/** Rubrique « Sauvegardes » des réglages de l'application : quand, combien de
 * temps, où ; puis, par projet (même supprimé), la liste et la restauration
 * (voir docs/sauvegardes.md). */
export default function SauvegardesSection(props: { settings: Settings; save: (s: Settings) => Promise<string | null> }) {
  const [liste, { refetch }] = createResource(() => api.sauvegardes());
  const [message, setMessage] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  // La liste est relue après chaque geste : les projets dépliés le restent.
  const [ouverts, setOuverts] = createSignal<string[]>([]);
  // Le projet restauré, pour revenir en arrière.
  const [revenu, setRevenu] = createSignal<ProjetSauvegarde | null>(null);
  const rattrapage = () => retour(lue()?.projets.find((p) => p.id === revenu()?.id), revenu());
  const s = () => props.settings;
  const lue = () => (liste.error ? undefined : liste());

  const regler = async (next: Settings) => {
    setErreur(await props.save(next));
    await refetch();
  };
  const agir = async (f: () => Promise<unknown>, fait: string) => {
    setErreur(null);
    setMessage(null);
    setRevenu(null);
    setOccupe(true);
    try {
      await f();
      setMessage(fait);
    } catch (e) {
      setErreur(errorText(e));
    } finally {
      setOccupe(false);
    }
    await refetch();
  };
  const date = (b: Sauvegarde) => new Date(b.at).toLocaleString("fr-FR");
  const restaurer = async (p: ProjetSauvegarde, b: Sauvegarde) => {
    await agir(() => api.restaurer(p.id, b.nom), `« ${p.nom} » est revenu au ${date(b)}.`);
    if (erreur() === null) setRevenu(p);
  };

  return (
    <section class="sauvegardes">
      <h3>Sauvegardes</h3>
      <p class="muted small">
        Binome copie chaque projet tout seul. Restaurer remplace le projet par sa copie, et se rattrape : son état du
        moment est sauvegardé juste avant.
      </p>
      <label class="field">
        Copie automatique toutes les (heures, 0 : jamais)
        <ChampNombre
          label="Copie automatique toutes les (heures, 0 : jamais)"
          min={0}
          max={8760}
          value={s().backupEvery}
          onChange={(backupEvery) => void regler({ ...s(), backupEvery })}
        />
      </label>
      <label class="field">
        Garder une copie par jour, pendant (jours)
        <ChampNombre
          label="Garder une copie par jour, pendant (jours)"
          min={1}
          max={3650}
          value={s().backupDays}
          onChange={(backupDays) => void regler({ ...s(), backupDays })}
        />
      </label>
      <label class="field">
        Puis une par semaine, pendant (semaines)
        <ChampNombre
          label="Puis une par semaine, pendant (semaines)"
          min={0}
          max={520}
          value={s().backupWeeks}
          onChange={(backupWeeks) => void regler({ ...s(), backupWeeks })}
        />
      </label>
      <label class="field">
        Sauvegarder aussi les fichiers du projet
        <input
          type="checkbox"
          aria-label="Sauvegarder aussi les fichiers du projet"
          checked={s().backupFiles}
          onChange={(e) => regler({ ...s(), backupFiles: e.currentTarget.checked })}
        />
      </label>
      <label class="field">
        Dossiers à laisser de côté
        <input
          type="text"
          aria-label="Dossiers à laisser de côté"
          value={s().backupExclude.join(", ")}
          onChange={(e) => regler(avecExclus(s(), e.currentTarget.value))}
        />
      </label>
      <label class="field">
        Dossier des sauvegardes
        <input
          type="text"
          aria-label="Dossier des sauvegardes"
          value={s().backupDir ?? ""}
          placeholder={lue()?.dossier}
          onChange={(e) => regler(avecDossier(s(), e.currentTarget.value))}
        />
      </label>
      <p class="muted small">
        Choisis un autre disque pour te protéger aussi d'une panne. Un dossier de travail choisi hors de Binome n'est
        jamais copié.
      </p>
      <Show when={erreur() ?? (liste.error && errorText(liste.error))}>
        <p class="error small" role="alert">
          {erreur() ?? errorText(liste.error)}
        </p>
      </Show>
      <p class="small" role="status">
        {occupe() ? "En cours…" : message()}
        <Show when={!occupe() && rattrapage()}>
          {(b) => (
            <>
              {" "}
              <button class="link small" onClick={() => void restaurer(revenu()!, b())}>
                Annuler cette restauration
              </button>
            </>
          )}
        </Show>
      </p>
      <For each={lue()?.projets ?? []} fallback={<p class="muted small">{liste.loading ? "Lecture…" : "Aucun projet à sauvegarder."}</p>}>
        {(p) => (
          <details
            data-projet={p.nom}
            open={ouverts().includes(p.id)}
            onToggle={(e) => {
              const reste = ouverts().filter((id) => id !== p.id);
              setOuverts(e.currentTarget.open ? [...reste, p.id] : reste);
            }}
          >
            <summary>
              {p.nom}
              <span class="muted small">
                {p.existe ? "" : " (supprimé)"} · {p.sauvegardes.length === 0 ? "pas encore sauvegardé" : date(p.sauvegardes[0])}
              </span>
            </summary>
            <Show when={p.erreur}>
              <p class="error small" role="alert">
                Dernière sauvegarde automatique impossible : {p.erreur}
              </p>
            </Show>
            <Show when={p.existe}>
              <button disabled={occupe()} onClick={() => agir(() => api.sauvegarder(p.id), `« ${p.nom} » est sauvegardé.`)}>
                Sauvegarder maintenant
              </button>
            </Show>
            <ul class="liste-sauvegardes">
              <For each={p.sauvegardes} fallback={<li class="muted small">Aucune copie pour l'instant.</li>}>
                {(b) => (
                  <li data-raison={b.raison}>
                    <span>
                      {date(b)} <span class="muted small">{decrire(b)}</span>
                    </span>
                    <button
                      class="link small"
                      disabled={occupe()}
                      onClick={() => void restaurer(p, b)}
                    >
                      Restaurer
                    </button>
                    <BoutonSur
                      libelle="Effacer"
                      confirmer="Effacer pour de bon"
                      disabled={occupe()}
                      onConfirme={() => void agir(() => api.supprimerSauvegarde(p.id, b.nom), "Sauvegarde effacée.")}
                    />
                  </li>
                )}
              </For>
            </ul>
          </details>
        )}
      </For>
    </section>
  );
}
