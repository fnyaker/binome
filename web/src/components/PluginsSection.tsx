// Rubrique « Plugins » des réglages de l'application et d'un projet
// (docs/plugins.md) : ce qui est installé, où il est allumé, et de quoi en
// installer un.

import { For, Show, createMemo, createResource, createSignal, onCleanup } from "solid-js";

import { errorText } from "../dossiers";
import { direTaille } from "../echange";
import {
  type DuProjet,
  type Examen,
  type Propose,
  type Vu,
  aProposer,
  direContenu,
  direEnPlus,
  direProjets,
  lignesDuProjet,
  nomVersion,
  pluginsApi,
  seMetAJour,
  signalerPlugins,
  surPlugins,
  versionsDe,
} from "../plugins";
import { Choix } from "./Champs";
import { ChoixFichier } from "./ChoixFichier";
import FichePlugin, { ContenuPlugin, DroitsPlugin, IconePlugin, OriginePlugin } from "./FichePlugin";
import FolderPicker from "./FolderPicker";
import Ligne, { Groupe } from "./Ligne";
import "../plugins.css";
import { tr } from "../langues/langue";

/** Un élément d'une liste qui se relit : sa ligne reste la même, focus et
 * détails ouverts compris ; retiré, elle garde sa dernière valeur. */
const suivi = <T,>(liste: () => T[], est: (x: T) => boolean) => createMemo<T>((avant) => liste().find(est) ?? avant!);

type Projet = { id: string; nom: string };
/** Un examen à montrer, et ce qu'on cherchait. */
interface AMontrer {
  plugins: { fiche: Examen["plugin"]; deja?: Examen["deja"] }[];
  recus?: boolean;
  attendu?: DuProjet;
}

const ACCEPTE = ".binome-plugin,.zip";

const Details = (props: { fiche: Examen["plugin"] }) => (
  <details class="plugin-details">
    <summary>{direContenu(props.fiche)}</summary>
    <OriginePlugin fiche={props.fiche} />
    <DroitsPlugin fiche={props.fiche} />
    <ContenuPlugin fiche={props.fiche} />
  </details>
);

/** « Proposés par Binome » : connus du moteur, téléchargés à la demande. */
function Proposes(props: { liste: Propose[]; onExamen: (e: Examen) => void }) {
  const [enCours, setEnCours] = createSignal<string | null>(null);
  const [echec, setEchec] = createSignal<{ nom: string; texte: string } | null>(null);
  let coupure: AbortController | undefined;
  onCleanup(() => coupure?.abort());
  const prendre = async (nom: string) => {
    const { signal } = (coupure = new AbortController());
    setEnCours(nom);
    setEchec(null);
    try {
      const e = await pluginsApi.proposer(nom, signal);
      if (!signal.aborted) props.onExamen(e);
    } catch (e) {
      if (!signal.aborted) setEchec({ nom, texte: errorText(e) });
    }
    if (!signal.aborted) setEnCours(null);
  };
  const arreter = () => {
    coupure?.abort();
    setEnCours(null);
  };
  return (
    <Groupe titre={tr("Proposés par Binome")} aide={tr("Rien ne se télécharge avant que tu le demandes. Tu vois ensuite leur fiche, et tu acceptes ou non.")} nu>
      <ul class="liste-reglages">
        <For each={props.liste.map((p) => p.nom)}>
          {(nom) => {
            const p = suivi(
              () => props.liste,
              (x) => x.nom === nom,
            );
            return (
              <li data-propose={nom}>
                <IconePlugin fiche={undefined} />
                <div class="element-texte">
                  <span class="element-nom">
                    {p().titre} <span class="mono small muted">{p().version}</span>
                  </span>
                  <span class="small">{p().description}</span>
                  <span class="small muted">{tr("{licence} · {direTaille} à télécharger", { licence: p().licence, direTaille: direTaille(p().poids) })}</span>
                  <Show when={direEnPlus(p())}>{(t) => <span class="small plugin-attention">{t()}</span>}</Show>
                </div>
                <Show
                  when={enCours() === nom}
                  fallback={
                    <button class="petit" aria-label={tr("Télécharger et installer {titre}", { titre: p().titre })} disabled={enCours() !== null} onClick={() => void prendre(nom)}>{tr("Télécharger et installer")}</button>
                  }
                >
                  <div class="plugin-large plugin-manque">
                    <p class="small" role="status">{tr("Téléchargement en cours ({direTaille}). Il peut durer plusieurs minutes.", { direTaille: direTaille(p().poids) })}</p>
                    <button class="petit" onClick={arreter}>{tr("Arrêter")}</button>
                    <progress class="plugin-large" aria-label={tr("Téléchargement de {titre}", { titre: p().titre })} />
                  </div>
                </Show>
                <Show when={echec()?.nom === nom && echec()}>
                  {(e) => (
                    <p class="plugin-large small error" role="alert">
                      {e().texte}
                    </p>
                  )}
                </Show>
              </li>
            );
          }}
        </For>
      </ul>
    </Groupe>
  );
}

/** « Installer un plugin » : un fichier, une adresse ou un dossier de ce PC. */
function Installer(props: { projet?: Projet; onExamen: (e: Examen) => void }) {
  const [adresse, setAdresse] = createSignal("");
  const [dossier, setDossier] = createSignal(false);
  const [occupe, setOccupe] = createSignal<"fichier" | "adresse" | "dossier" | null>(null);
  const [echec, setEchec] = createSignal<string | null>(null);
  // Le dossier est celui du PC : d'un autre appareil, le moteur le refuse.
  const local = location.protocol !== "https:";
  const examiner = async (genre: "fichier" | "adresse" | "dossier", f: () => Promise<Examen>) => {
    setOccupe(genre);
    setEchec(null);
    try {
      props.onExamen(await f());
      setAdresse("");
    } catch (e) {
      setEchec(errorText(e));
    }
    setOccupe(null);
  };
  return (
    <Groupe
      titre={tr("Installer un plugin")}
      aide={
        props.projet
          ? tr("Tu vois ce qu'il contient avant d'accepter. Il sera allumé dans ce projet seulement.")
          : tr("Tu vois ce qu'il contient avant d'accepter. Il reste éteint tant que tu ne l'allumes pas.")
      }
    >
      <Ligne nom={tr("Un fichier")} aide={tr(".binome-plugin, ou .zip d'un dépôt.")} large sansChamp>
        {() => <ChoixFichier accepte={ACCEPTE} occupe={occupe() !== null} enCours={tr("Lecture…")} onFichier={(f) => void examiner("fichier", () => pluginsApi.examiner(f))} />}
      </Ligne>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (adresse().trim() && !occupe()) void examiner("adresse", () => pluginsApi.adresse(adresse().trim()));
        }}
      >
        <Ligne nom={tr("Une adresse")} aide={tr("Celle de son fichier, en https.")} large>
          {(l) => (
            <>
              <input {...l} class="mono" type="url" placeholder="https://exemple.fr/meteo.binome-plugin" value={adresse()} onInput={(e) => setAdresse(e.currentTarget.value)} />
              <button type="submit" disabled={occupe() !== null || !adresse().trim()}>
                {occupe() === "adresse" ? tr("Téléchargement…") : tr("Examiner")}
              </button>
            </>
          )}
        </Ligne>
      </form>
      <Show when={local}>
        <Ligne nom={tr("Un dossier de ce PC")} aide={tr("Pour essayer un plugin que tu écris : son dossier, avec plugin.json.")} large={dossier()} sansChamp>
          {() => (
            <Show
              when={dossier()}
              fallback={
                <button type="button" disabled={occupe() !== null} onClick={() => setDossier(true)}>
                  {occupe() === "dossier" ? tr("Lecture…") : tr("Choisir un dossier…")}
                </button>
              }
            >
              <FolderPicker
                title={tr("Choisir le dossier du plugin")}
                onPick={(chemin) => {
                  setDossier(false);
                  void examiner("dossier", () => pluginsApi.dossier(chemin));
                }}
                onCancel={() => setDossier(false)}
              />
            </Show>
          )}
        </Ligne>
      </Show>
      <Show when={echec()}>
        <div class="groupe-pied">
          <p class="error" role="alert">
            {echec()}
          </p>
        </div>
      </Show>
    </Groupe>
  );
}

export default function PluginsSection(props: {
  /** Vu d'un projet : les siens, et ceux qu'il pourrait allumer. */
  projet?: Projet;
  /** Des rôles sont arrivés d'un plugin : les réglages sont à relire. */
  onRoles?: () => unknown;
}) {
  const [installes, { refetch: relireInstalles }] = createResource(pluginsApi.lister);
  const [siens, { refetch: relireSiens }] = createResource(
    () => props.projet?.id,
    (id) => pluginsApi.duProjet(id),
  );
  // Lire une ressource en échec relance son erreur.
  const vus = () => (installes.error ? [] : (installes.latest?.plugins ?? []));
  const proposes = () => (installes.error ? [] : aProposer(installes.latest?.proposes ?? []));
  const duProjet = () => (siens.error ? [] : (siens.latest ?? []));
  const panne = () => installes.error ?? (props.projet && siens.error);
  const pret = () => !!installes.latest && (!props.projet || !!siens.latest);
  const relire = () => Promise.all([relireInstalles(), props.projet && relireSiens()]);
  onCleanup(surPlugins(() => void relire()));

  const [fiche, setFiche] = createSignal<AMontrer | null>(null);
  // Un geste à la fois ; son refus ou son résultat se montre sur sa ligne.
  const [occupe, setOccupe] = createSignal(false);
  const [dit, setDit] = createSignal<{ cle: string; texte: string; erreur: boolean } | null>(null);
  const [aRetirer, setARetirer] = createSignal<string | null>(null);
  const agir = async (cle: string, f: () => Promise<string | void>, change = true) => {
    setOccupe(true);
    setDit(null);
    try {
      const texte = await f();
      if (texte) setDit({ cle, texte, erreur: false });
      if (change) signalerPlugins();
    } catch (e) {
      setDit({ cle, texte: errorText(e), erreur: true });
      // La case revient à ce que le moteur a gardé.
      if (change) void relire();
    }
    setOccupe(false);
  };
  const Dit = (p: { cle: string }) => (
    <Show when={dit()?.cle === p.cle && dit()}>
      {(d) => (
        <p class={`plugin-large small ${d().erreur ? "error" : "muted"}`} role={d().erreur ? "alert" : "status"}>
          {d().texte}
        </p>
      )}
    </Show>
  );
  /** Coche selon ce que rend le moteur, pas selon le clic : un refus la remet. */
  const Case = (p: { nom: string; libelle: string; cochee: boolean; onChange: (oui: boolean) => void }) => (
    <label class="element-case">
      <input
        type="checkbox"
        aria-label={p.nom}
        checked={p.cochee}
        onChange={(e) => {
          const oui = e.currentTarget.checked;
          e.currentTarget.checked = p.cochee;
          // Pas éteinte pendant l'envoi : elle perdrait le focus.
          if (!occupe()) p.onChange(oui);
        }}
      />
      {p.libelle}
    </label>
  );

  // ---- Dans l'application -------------------------------------------------------

  const ajouterRoles = (v: Vu) =>
    agir(
      v.empreinte,
      async () => {
        const ajoutes = await pluginsApi.roles(v.nom, v.empreinte);
        await props.onRoles?.();
        return ajoutes.length === 0 ? tr("Ses rôles étaient déjà là.") : tr("Ajoutés à tes rôles : {ajoutes}.", { ajoutes: ajoutes.join(", ") });
      },
      false,
    );
  const installe = (empreinte: string) => {
    const v = suivi(vus, (x) => x.empreinte === empreinte);
    const nom = () => `${v().nom} ${nomVersion(v(), vus())}`;
    return (
      <li data-plugin={v().nom} data-version={v().version}>
        <IconePlugin fiche={v()} installe />
        <div class="element-texte">
          <span class="element-nom">
            {v().nom} <span class="mono small muted">{nomVersion(v(), vus())}</span>
          </span>
          <Show when={v().description}>
            <span class="small">{v().description}</span>
          </Show>
          <span class="small muted">
            {v().licence || tr("Sans licence")} · {direTaille(v().poids)} · {direProjets(v().projets)}
          </span>
          <Show when={seMetAJour(v(), vus())}>
            <span class="small muted">{tr("Se met à jour seul, quand Binome cherche des mises à jour")}</span>
          </Show>
        </div>
        <Case
          nom={tr("{nom} dans tous les projets", { nom: nom() })}
          libelle={tr("Dans tous les projets")}
          cochee={v().partout}
          onChange={(oui) => void agir(v().empreinte, () => pluginsApi.partout(v().nom, oui ? v().empreinte : null))}
        />
        <div class="element-actions">
          <Show when={v().roles.length > 0}>
            <button class="petit discret" aria-label={tr("Ajouter les rôles de {nom}", { nom: nom() })} disabled={occupe()} onClick={() => void ajouterRoles(v())}>{tr("Ajouter ses rôles")}</button>
          </Show>
          <button class="petit discret" aria-label={tr("Retirer {nom}", { nom: nom() })} disabled={occupe()} onClick={() => setARetirer(v().empreinte)}>{tr("Retirer")}</button>
        </div>
        <Show when={aRetirer() === v().empreinte}>
          <div class="plugin-large plugin-retrait" role="group" aria-label={tr("Retirer {nom} ?", { nom: nom() })}>
            <p class="small">{tr("Ses cartes gardent leur contenu dans tes projets, et montrent « Plugin manquant » jusqu'à ce qu'il revienne. {direProjets}.", { direProjets: direProjets(v().projets) })}</p>
            <button class="petit" ref={(b) => queueMicrotask(() => b.focus())} onClick={() => setARetirer(null)}>{tr("Annuler")}</button>
            <button
              class="petit danger"
              disabled={occupe()}
              onClick={() => {
                setARetirer(null);
                void agir(v().empreinte, () => pluginsApi.retirer(v().nom, v().empreinte));
              }}
            >{tr("Retirer pour de bon")}</button>
          </div>
        </Show>
        <Dit cle={v().empreinte} />
        <Details fiche={v()} />
      </li>
    );
  };

  // ---- Dans un projet -----------------------------------------------------------

  const examiner = (d: DuProjet, f: () => Promise<Examen>) =>
    agir(
      d.nom,
      async () => {
        const e = await f();
        setFiche({ plugins: [{ fiche: e.plugin, deja: e.deja }], attendu: d });
      },
      false,
    );
  const partout = (nom: string) => vus().some((v) => v.nom === nom && v.partout);
  const lignes = () => lignesDuProjet(duProjet(), vus());
  const sien = (nom: string) => {
    const d = suivi(lignes, (x) => x.nom === nom);
    const versions = () => versionsDe(vus(), d().nom);
    const regler = (allume: boolean, empreinte = d().empreinte) => agir(d().nom, () => pluginsApi.regler(props.projet!.id, d().nom, { allume, empreinte }));
    return (
      <li data-plugin={d().nom} data-etat={d().etat}>
        <IconePlugin fiche={d().fiche} installe={d().etat === "pret"} />
        <div class="element-texte">
          <span class="element-nom">
            {d().nom} <span class="mono small muted">{d().version}</span>
          </span>
          <Show when={d().fiche?.description}>
            <span class="small">{d().fiche!.description}</span>
          </Show>
          <span class="small muted">
            {d().utilise ? tr("Des cartes ou des modèles du projet en viennent") : d().allume ? tr("Rien dans le projet n'en vient encore") : tr("Éteint dans ce projet")}
          </span>
        </div>
        <Show when={d().herite}>
          <span class="etat-herite">{tr("Allumé dans tous les projets")}</span>
        </Show>
        <Show when={d().etat === "pret"}>
          <Show when={versions().length > 1}>
            <Choix
              label={tr("Version de {nom}", { nom: d().nom })}
              valeur={d().empreinte}
              disabled={occupe()}
              options={versions().map((v) => ({ valeur: v.empreinte, libelle: nomVersion(v, vus()) }))}
              onChange={(empreinte) => void regler(d().allume, empreinte)}
            />
          </Show>
          <Case nom={tr("{nom} dans ce projet", { nom: d().nom })} libelle={tr("Allumé")} cochee={d().allume} onChange={(oui) => void regler(oui)} />
        </Show>
        <Show when={d().dit && !d().herite && (partout(d().nom) || d().etat !== "pret")}>
          <div class="element-actions">
            <button class="petit discret" disabled={occupe()} onClick={() => void agir(d().nom, () => pluginsApi.suivre(props.projet!.id, d().nom))}>
              {partout(d().nom) ? tr("Suivre l'application") : tr("Oublier")}
              <span class="plugin-cache"> {d().nom}</span>
            </button>
          </div>
        </Show>
        <Show when={d().etat === "en-attente"}>
          <div class="plugin-large plugin-manque">
            <p class="small">{tr("Arrivé avec le projet, il attend ton accord. D'ici là, ses cartes montrent « Plugin manquant ».")}</p>
            <button
              class="petit"
              aria-label={tr("Installer {nom}", { nom: d().nom })}
              disabled={!d().fiche}
              onClick={() => setFiche({ plugins: [{ fiche: d().fiche! }], recus: true })}
            >{tr("Installer…")}</button>
          </div>
        </Show>
        <Show when={d().etat === "absent"}>
          <div class="plugin-large plugin-manque">
            <p class="small">
              {d().adresse ? tr("Il n'est pas sur ce PC : redonne son fichier, ou reprends-le à son adresse.") : tr("Il n'est pas sur ce PC : redonne son fichier, ou son adresse plus bas.")}
              <Show when={d().adresse}>
                {" "}
                <span class="mono muted chemin">{d().adresse}</span>
              </Show>
            </p>
            <Show when={d().adresse}>
              <button class="petit" aria-label={tr("Reprendre {nom} à son adresse", { nom: d().nom })} disabled={occupe()} onClick={() => void examiner(d(), () => pluginsApi.adresse(d().adresse!))}>{tr("Reprendre à son adresse")}</button>
            </Show>
            <ChoixFichier accepte={ACCEPTE} occupe={occupe()} enCours={tr("Lecture…")} onFichier={(f) => void examiner(d(), () => pluginsApi.examiner(f))} />
          </div>
        </Show>
        <Dit cle={d().nom} />
        <Show when={d().fiche}>{(f) => <Details fiche={f()} />}</Show>
      </li>
    );
  };

  return (
    <section class="plugins">
      <Groupe
        nu
        cle={props.projet ? tr("Plugins du projet") : tr("Plugins installés")}
        aide={
          props.projet
            ? tr("Allumé, un plugin ajoute ses modèles à ceux du projet, et ses cartes marchent.")
            : tr("Des cartes, des canevas, des flux et des rôles en plus. Installé, un plugin est éteint : allume-le ici partout, ou dans les réglages d'un projet.")
        }
      >
        <Show when={panne()}>
          <div role="alert">
            <p class="error small">{errorText(panne())}</p>
            <button class="petit" onClick={() => void relire()}>{tr("Réessayer")}</button>
          </div>
        </Show>
        <Show when={pret()} fallback={<Show when={!panne()}>{<p class="liste-vide">{tr("Chargement…")}</p>}</Show>}>
          <ul class="liste-reglages">
            <Show
              when={props.projet}
              fallback={
                <For
                  each={vus().map((v) => v.empreinte)}
                  fallback={<li class="liste-vide">{tr("Aucun plugin installé. Donne plus bas le fichier ou l'adresse d'un plugin pour ajouter ses cartes à Binome.")}</li>}
                >
                  {installe}
                </For>
              }
            >
              <For
                each={lignes().map((d) => d.nom)}
                fallback={<li class="liste-vide">{tr("Aucun plugin. Donne plus bas le fichier ou l'adresse d'un plugin pour ajouter ses cartes à ce projet.")}</li>}
              >
                {sien}
              </For>
            </Show>
          </ul>
        </Show>
      </Groupe>
      <Show when={proposes().length > 0}>
        <Proposes liste={proposes()} onExamen={(e) => setFiche({ plugins: [{ fiche: e.plugin, deja: e.deja }] })} />
      </Show>
      <Installer projet={props.projet} onExamen={(e) => setFiche({ plugins: [{ fiche: e.plugin, deja: e.deja }] })} />
      <Show when={fiche()} keyed>
        {(f) => (
          <FichePlugin
            plugins={f.plugins}
            recus={f.recus}
            attendu={f.attendu}
            projet={props.projet}
            onInstalle={() => {}}
            onClose={() => setFiche(null)}
          />
        )}
      </Show>
    </section>
  );
}
