import { For, Show, createResource, createSignal } from "solid-js";

import { ProjetSauvegarde, Settings, api } from "../api";
import { dateHeure } from "../dates";
import { errorText } from "../dossiers";
import { avecDossier, avecExclus, decrire, retour } from "../sauvegardes";
import { Confirmer, Nombre } from "./Champs";
import { suivi } from "./HarnessSection";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Rubrique « Sauvegardes » des réglages de l'application : quand, combien de
 * temps, où ; puis, par projet (même supprimé), la liste et la restauration
 * (voir docs/sauvegardes.md). */
export default function SauvegardesSection(props: { settings: Settings; save: (s: Settings) => Promise<string | null> }) {
  const [liste, { refetch }] = createResource(() => api.sauvegardes());
  const [message, setMessage] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  /** Le dernier réglage refusé, montré sur sa ligne. */
  const [refus, setRefus] = createSignal<{ nom: string; texte: string } | null>(null);
  const refusDe = (nom: string) => (refus()?.nom === nom ? refus()!.texte : null);
  // Le projet restauré, tel qu'il était avant, pour revenir en arrière.
  const [revenu, setRevenu] = createSignal<ProjetSauvegarde | null>(null);
  const rattrapage = () => retour(lu()?.projets.find((p) => p.id === revenu()?.id), revenu());
  const s = () => props.settings;

  const regler = async (nom: string, change: Partial<Settings>) => {
    const texte = await props.save({ ...s(), ...change });
    setRefus(texte === null ? null : { nom, texte });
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
  const restaurer = async (p: ProjetSauvegarde, nom: string, at: string) => {
    await agir(() => api.restaurer(p.id, nom), tr("« {nom} » est revenu au {dateHeure}.", { nom: p.nom, dateHeure: dateHeure(at) }));
    if (erreur() === null) setRevenu(p);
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
            <span class="chip">{tr("supprimé")}</span>
          </Show>
          <Show when={p().erreur}>
            <span class="chip failed">{tr("échec")}</span>
          </Show>
          <span class="small muted">
            {p().sauvegardes.length === 0 ? tr("pas encore sauvegardé") : dateHeure(p().sauvegardes[0].at)}
          </span>
        </summary>
        <Show when={p().erreur}>
          <p class="error small" role="alert">{tr("Dernière sauvegarde automatique impossible : {erreur}", { erreur: p().erreur })}</p>
        </Show>
        <Show when={p().existe}>
          <button
            class="petit"
            disabled={occupe()}
            onClick={() => agir(() => api.sauvegarder(id), tr("« {nom} » est sauvegardé.", { nom: p().nom }))}
          >{tr("Sauvegarder maintenant")}</button>
        </Show>
        <ul class="liste-sauvegardes">
          <For each={p().sauvegardes} fallback={<li class="muted small">{tr("Aucune copie pour l'instant.")}</li>}>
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
                    onClick={() => void restaurer(p(), b.nom, b.at)}
                  >{tr("Restaurer")}</button>
                  <Confirmer
                    nom={tr("Effacer")}
                    confirme={tr("Effacer pour de bon")}
                    disabled={occupe()}
                    onOui={() => agir(() => api.supprimerSauvegarde(id, b.nom), tr("Sauvegarde effacée."))}
                  />
                </div>
              </li>
            )}
          </For>
        </ul>
      </details>
    );
  };

  const nombre = (cle: "backupEvery" | "backupDays" | "backupWeeks", nom: string, min: number, max: number, aide?: string) => (
    <Ligne nom={nom} aide={aide} refus={refusDe(nom)}>
      {(l) => <Nombre {...l} min={min} max={max} valeur={s()[cle]} onChange={(n) => regler(nom, { [cle]: n })} />}
    </Ligne>
  );

  return (
    <section class="sauvegardes">
      <Groupe
        titre={tr("Sauvegardes")}
        aide={tr("Binome copie chaque projet tout seul. Un dossier de travail choisi hors de Binome n'est pas copié.")}
      >
        {nombre("backupEvery", tr("Sauvegarde automatique toutes les (heures)"), 0, 8760, "0 : jamais.")}
        {nombre("backupDays", tr("Garder une sauvegarde par jour, pendant (jours)"), 1, 3650)}
        {nombre("backupWeeks", tr("Puis une par semaine, pendant (semaines)"), 0, 520)}
        <Ligne nom={tr("Sauvegarder aussi les fichiers du projet")} refus={refusDe("fichiers")}>
          {(l) => (
            <input
              {...l}
              type="checkbox"
              checked={s().backupFiles}
              onChange={(e) => regler("fichiers", { backupFiles: e.currentTarget.checked })}
            />
          )}
        </Ligne>
        <Ligne nom={tr("Jamais sauvegardés")} aide={tr("Des noms de fichiers ou de dossiers, séparés par des virgules.")} large refus={refusDe("exclus")}>
          {(l) => (
            <input
              {...l}
              class="mono"
              value={s().backupExclude.join(", ")}
              onChange={(e) => regler("exclus", avecExclus(s(), e.currentTarget.value))}
            />
          )}
        </Ligne>
        <Ligne
          nom={tr("Dossier des sauvegardes")}
          aide={tr("Sur un autre disque, il protège aussi d'une panne de celui-ci.")}
          large
          refus={refusDe("dossier")}
        >
          {(l) => (
            <input
              {...l}
              class="mono"
              value={s().backupDir ?? ""}
              placeholder={lu()?.dossier}
              onChange={(e) => regler("dossier", avecDossier(s(), e.currentTarget.value))}
            />
          )}
        </Ligne>
      </Groupe>
      <Groupe
        nu
        titre={tr("Projets sauvegardés")}
        aide={tr("Restaurer remplace le projet par sa copie ; son état du moment est sauvegardé juste avant.")}
      >
        <Show when={occupe() || message() || rattrapage()}>
          <div class="element-actions">
            <span class="small" role="status">
              {occupe() ? tr("En cours…") : message()}
            </span>
            <Show when={!occupe() && rattrapage()}>
              {(b) => (
                <button class="petit" onClick={() => void restaurer(revenu()!, b().nom, b().at)}>{tr("Annuler cette restauration")}</button>
              )}
            </Show>
          </div>
        </Show>
        <Show when={erreur() ?? (liste.error && errorText(liste.error))}>
          <p class="error small" role="alert">
            {erreur() ?? errorText(liste.error)}
          </p>
        </Show>
        <div class="liste-projets">
          <For
            each={lu()?.projets.map((p) => p.id) ?? []}
            fallback={<p class="liste-vide">{liste.loading ? tr("Chargement…") : tr("Aucun projet à sauvegarder.")}</p>}
          >
            {projet}
          </For>
        </div>
      </Groupe>
    </section>
  );
}
