import { For, Show, createResource, createSignal } from "solid-js";

import { ProjetSauvegarde, Sauvegarde, Settings, api } from "../api";
import { errorText } from "../dossiers";
import { avecDossier, avecExclus, avecGarde, avecIntervalle, decrire } from "../sauvegardes";

/** Rubrique « Sauvegardes » des réglages de l'application : quand, combien de
 * temps, où ; puis, par projet (même supprimé), la liste et la restauration
 * (voir docs/sauvegardes.md). */
export default function SauvegardesSection(props: { settings: Settings; save: (s: Settings) => Promise<string | null> }) {
  const [liste, { refetch }] = createResource(() => api.sauvegardes());
  const [message, setMessage] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  // Effacer ne se rattrape pas : le bouton demande une seconde fois.
  const [aEffacer, setAEffacer] = createSignal<string | null>(null);
  const s = () => props.settings;

  const regler = async (next: Settings) => {
    setErreur(await props.save(next));
    await refetch();
  };
  const agir = async (f: () => Promise<unknown>, fait: string) => {
    setErreur(null);
    setMessage(null);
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
  const effacer = (p: ProjetSauvegarde, b: Sauvegarde) => {
    const cle = `${p.id}/${b.nom}`;
    if (aEffacer() !== cle) return setAEffacer(cle);
    setAEffacer(null);
    void agir(() => api.supprimerSauvegarde(p.id, b.nom), "Sauvegarde effacée.");
  };

  const nombre = (label: string, valeur: number, change: (n: number) => Settings) => (
    <label class="field">
      {label}
      <input
        type="number"
        min="0"
        step="1"
        aria-label={label}
        value={valeur}
        onChange={(e) => regler(change(e.currentTarget.valueAsNumber))}
      />
    </label>
  );

  return (
    <section class="sauvegardes">
      <h3>Sauvegardes</h3>
      <p class="muted small">
        Binome copie chaque projet tout seul, sur ce PC, et relit la copie. Un fichier inchangé ne prend pas de place
        en plus. Restaurer remplace le projet ; son état du moment est sauvegardé juste avant.
      </p>
      {nombre("Sauvegarde automatique toutes les (heures, 0 : jamais)", s().backupEvery, (n) => avecIntervalle(s(), n))}
      {nombre("Garder une sauvegarde par jour, pendant (jours)", s().backupDays, (n) => avecGarde(s(), "backupDays", n))}
      {nombre("Puis une par semaine, pendant (semaines)", s().backupWeeks, (n) => avecGarde(s(), "backupWeeks", n))}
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
        Jamais sauvegardés
        <input
          type="text"
          aria-label="Jamais sauvegardés"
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
          placeholder={liste()?.dossier}
          onChange={(e) => regler(avecDossier(s(), e.currentTarget.value))}
        />
      </label>
      <p class="muted small">
        Un dossier sur un autre disque protège aussi d'une panne de celui-ci. Un dossier de travail choisi hors de
        Binome n'est pas copié.
      </p>
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
      <p class="small" role="status">
        {occupe() ? "En cours…" : message()}
      </p>
      <For each={liste()?.projets ?? []} fallback={<p class="muted small">Aucun projet à sauvegarder.</p>}>
        {(p) => (
          <details data-projet={p.nom}>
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
              <For each={p.sauvegardes}>
                {(b) => (
                  <li data-raison={b.raison}>
                    <span>
                      {date(b)} <span class="muted small">{decrire(b)}</span>
                    </span>
                    <button
                      class="link small"
                      disabled={occupe()}
                      onClick={() => agir(() => api.restaurer(p.id, b.nom), `« ${p.nom} » est revenu au ${date(b)}.`)}
                    >
                      Restaurer
                    </button>
                    <button class="link small" disabled={occupe()} onClick={() => effacer(p, b)}>
                      {aEffacer() === `${p.id}/${b.nom}` ? "Effacer pour de bon" : "Effacer"}
                    </button>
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
