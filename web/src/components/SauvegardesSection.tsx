import { For, Show, createResource, createSignal } from "solid-js";

import { Settings, api } from "../api";
import { dateHeure } from "../dates";
import { errorText } from "../dossiers";
import { avecDossier, avecExclus, avecGarde, avecIntervalle, decrire } from "../sauvegardes";
import { Confirmer, Nombre } from "./Champs";
import { suivi } from "./HarnessSection";
import Ligne, { Groupe } from "./Ligne";

/** Rubrique « Sauvegardes » des réglages de l'application : quand, combien de
 * temps, où ; puis, par projet (même supprimé), la liste et la restauration
 * (voir docs/sauvegardes.md). */
export default function SauvegardesSection(props: { settings: Settings; save: (s: Settings) => Promise<string | null> }) {
  const [liste, { refetch }] = createResource(() => api.sauvegardes());
  const [message, setMessage] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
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
  const lu = () => (liste.error ? undefined : liste());

  // Par id : une liste relue ne referme pas le projet déplié.
  const projet = (id: string) => {
    const p = suivi(() => lu()?.projets ?? [], id);
    return (
      <details data-projet={p().nom}>
        <summary>
          <span class="element-nom">{p().nom}</span>
          <Show when={!p().existe}>
            <span class="chip">supprimé</span>
          </Show>
          <Show when={p().erreur}>
            <span class="chip failed">échec</span>
          </Show>
          <span class="small muted">
            {p().sauvegardes.length === 0 ? "pas encore sauvegardé" : dateHeure(p().sauvegardes[0].at)}
          </span>
        </summary>
        <Show when={p().erreur}>
          <p class="error small" role="alert">
            Dernière sauvegarde automatique impossible : {p().erreur}
          </p>
        </Show>
        <Show when={p().existe}>
          <button
            class="petit"
            disabled={occupe()}
            onClick={() => agir(() => api.sauvegarder(id), `« ${p().nom} » est sauvegardé.`)}
          >
            Sauvegarder maintenant
          </button>
        </Show>
        <ul class="liste-sauvegardes">
          <For each={p().sauvegardes}>
            {(b) => (
              <li data-raison={b.raison}>
                <div class="element-texte">
                  <span>{dateHeure(b.at)}</span>
                  <span class="ligne-aide">{decrire(b)}</span>
                </div>
                <div class="element-actions">
                  <button
                    class="petit discret"
                    disabled={occupe()}
                    onClick={() => agir(() => api.restaurer(id, b.nom), `« ${p().nom} » est revenu au ${dateHeure(b.at)}.`)}
                  >
                    Restaurer
                  </button>
                  <Confirmer
                    nom="Effacer"
                    confirme="Effacer pour de bon"
                    disabled={occupe()}
                    onOui={() => agir(() => api.supprimerSauvegarde(id, b.nom), "Sauvegarde effacée.")}
                  />
                </div>
              </li>
            )}
          </For>
        </ul>
      </details>
    );
  };

  const nombre = (label: string, valeur: number, min: number, change: (n: number) => Settings) => (
    <Ligne nom={label}>{(l) => <Nombre {...l} min={min} valeur={valeur} onChange={(n) => regler(change(n))} />}</Ligne>
  );

  return (
    <section class="sauvegardes">
      <Groupe titre="Sauvegardes" aide="Un dossier de travail choisi hors de Binome n'est pas copié.">
        <Ligne nom="Sauvegarde automatique toutes les (heures)" aide="0 : jamais.">
          {(l) => <Nombre {...l} min={0} max={8760} valeur={s().backupEvery} onChange={(n) => regler(avecIntervalle(s(), n))} />}
        </Ligne>
        {nombre("Garder une sauvegarde par jour, pendant (jours)", s().backupDays, 1, (n) => avecGarde(s(), "backupDays", n))}
        {nombre("Puis une par semaine, pendant (semaines)", s().backupWeeks, 0, (n) => avecGarde(s(), "backupWeeks", n))}
        <Ligne nom="Sauvegarder aussi les fichiers du projet">
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().backupFiles}
              onChange={(e) => regler({ ...s(), backupFiles: e.currentTarget.checked })}
            />
          )}
        </Ligne>
        <Ligne nom="Jamais sauvegardés" aide="Des noms, séparés par des virgules." large>
          {(l) => (
            <input
              {...l}
              class="mono"
              value={s().backupExclude.join(", ")}
              onChange={(e) => regler(avecExclus(s(), e.currentTarget.value))}
            />
          )}
        </Ligne>
        <Ligne nom="Dossier des sauvegardes" aide="Sur un autre disque, il protège aussi d'une panne de celui-ci." large>
          {(l) => (
            <input
              {...l}
              class="mono"
              value={s().backupDir ?? ""}
              placeholder={lu()?.dossier}
              onChange={(e) => regler(avecDossier(s(), e.currentTarget.value))}
            />
          )}
        </Ligne>
      </Groupe>
      <Groupe nu titre="Projets sauvegardés" action={<span class="small muted" role="status">{occupe() ? "En cours…" : message()}</span>}>
        <Show when={erreur() ?? (liste.error && errorText(liste.error))}>
          <p class="error small" role="alert">
            {erreur() ?? errorText(liste.error)}
          </p>
        </Show>
        <div class="liste-projets">
          <For
            each={lu()?.projets.map((p) => p.id) ?? []}
            fallback={<p class="liste-vide">{liste.loading ? "Chargement…" : "Aucun projet à sauvegarder."}</p>}
          >
            {projet}
          </For>
        </div>
      </Groupe>
    </section>
  );
}
