import { For, Index, Show, createResource, createSignal } from "solid-js";

import "./entretien.css";
import { LignePlace, MisesAJour, Settings, VersionsHarness, api } from "../api";
import { errorText } from "../dossiers";
import { dateHeure } from "../dates";
import { type EtatVersion, detail, etatBinome, etatHarness, poids, rendu, resumePlace, versDerniere, versOrigine } from "../entretien";
import { Choix } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Rubrique « Entretien » des réglages (docs/entretien.md). */
export default function EntretienSection(props: { settings: Settings; save: (s: Settings) => Promise<unknown> }) {
  return (
    <>
      <Versions settings={props.settings} save={props.save} />
      <PlaceDisque />
    </>
  );
}

const VERIFICATIONS = [
  { valeur: "daily", libelle: tr("Une fois par jour") },
  { valeur: "manual", libelle: tr("Quand je le demande") },
];

const Pastille = (p: { etat: EtatVersion }) => <span class={`chip ${p.etat.classe}`}>{p.etat.nom}</span>;

/** Ce qui existe de plus récent, et comment y passer. Binome n'installe rien. */
function Versions(props: { settings: Settings; save: (s: Settings) => Promise<unknown> }) {
  const [lu, { mutate, refetch }] = createResource(api.misesAJour);
  const [occupe, setOccupe] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [message, setMessage] = createSignal("");
  const [copie, setCopie] = createSignal(false);
  const etat = () => (lu.error ? undefined : lu.latest);

  const agir = async (f: () => Promise<MisesAJour>, fait: string) => {
    setOccupe(true);
    setErreur(null);
    setMessage("");
    try {
      mutate(await f());
      setMessage(fait);
    } catch (e) {
      setErreur(errorText(e));
    }
    setOccupe(false);
  };
  const quand = () => {
    if (occupe()) return tr("Binome regarde…");
    if (message()) return message();
    const q = etat()?.quand;
    return q ? tr("Vérifié le {date}.", { date: dateHeure(q) }) : tr("Jamais vérifié.");
  };
  const copier = async (commandes: string[]) => {
    try {
      await navigator.clipboard.writeText(commandes.join("\n"));
      setCopie(true);
    } catch {
      setErreur(tr("Le navigateur a refusé la copie."));
    }
  };

  const harness = (h: VersionsHarness) => (
    <li data-harness={h.id}>
      <div class="element-texte">
        <span>
          {h.nom} <Pastille etat={etatHarness(h)} />
        </span>
        <For each={h.paquets} fallback={<span class="ligne-aide">{tr("Binome ne l'installe pas : il se met à jour par ses propres moyens.")}</span>}>
          {(p) => (
            <span class="ligne-aide">
              <span class="mono">{p.nom}</span> {p.nouvelle ? tr("{version}, la {derniere} est publiée", { version: p.version, derniere: p.derniere }) : p.version}
            </span>
          )}
        </For>
        <Show when={h.pcAncien}>
          <span class="ligne-aide">{tr("Celui de ton PC est en {version} : il se met à jour à part.", { version: h.surCePc })}</span>
        </Show>
      </div>
      <div class="element-actions">
        <Show when={Object.keys(versOrigine(h)).length > 0}>
          <button
            class="petit discret"
            disabled={occupe()}
            aria-label={tr("Revenir aux versions d'origine de {nom}", { nom: h.nom })}
            onClick={() => void agir(() => api.choisirVersions(h.id, versOrigine(h)), tr("{nom} revient aux versions d'origine à sa prochaine session.", { nom: h.nom }))}
          >{tr("Version d'origine")}</button>
        </Show>
        <Show when={Object.keys(versDerniere(h)).length > 0}>
          <button
            class="petit"
            disabled={occupe()}
            aria-label={tr("Passer {nom} à la dernière version", { nom: h.nom })}
            onClick={() =>
              void agir(
                () => api.choisirVersions(h.id, versDerniere(h)),
                tr("{nom} prendra cette version à sa prochaine session. Son image se reconstruit : quelques minutes.", { nom: h.nom }),
              )
            }
          >{tr("Passer à la dernière")}</button>
        </Show>
      </div>
    </li>
  );

  return (
    <Groupe titre={tr("Mises à jour")} nu>
      <div class="entretien-tete" aria-busy={occupe() || lu.loading}>
        <p role="status">{etat() ? quand() : lu.error ? "" : tr("Chargement…")}</p>
        <button disabled={occupe()} onClick={() => void agir(api.verifierMisesAJour, "")}>{tr("Vérifier maintenant")}</button>
      </div>
      <Show when={erreur() ?? (lu.error && errorText(lu.error))}>
        {(texte) => (
          <div class="error small" role="alert">
            {texte()}{" "}
            <Show when={lu.error}>
              <button class="petit discret" onClick={() => void refetch()}>{tr("Réessayer")}</button>
            </Show>
          </div>
        )}
      </Show>
      <For each={etat()?.erreurs}>{(e) => <p class="error small">{e}</p>}</For>
      <div class="groupe-lignes">
        <Ligne
          nom={tr("Chercher des mises à jour")}
          aide={tr("Binome lit le dépôt GitHub et le registre npm, avec les mêmes demandes chez tout le monde : rien sur toi, ni sur ce que tu utilises. Il n'installe jamais rien seul.")}
        >
          {(l) => (
            <Choix
              {...l}
              valeur={props.settings.updateCheck}
              options={VERIFICATIONS}
              onChange={(v) => void props.save({ ...props.settings, updateCheck: v as Settings["updateCheck"] })}
            />
          )}
        </Ligne>
      </div>
      <Show when={etat()}>
        {(m) => (
          <ul class="liste-reglages versions" role="list">
            <li data-version-binome>
              <div class="element-texte">
                <span>
                  {tr("Binome")}{" "}<Pastille etat={etatBinome(m().binome)} />
                </span>
                <span class="ligne-aide">{etatBinome(m().binome).detail}</span>
              </div>
              <details class="versions-marche" open={m().binome.etat === "nouvelle"}>
                <summary>{tr("Mettre Binome à jour")}</summary>
                <p class="ligne-aide">{tr("Arrête Binome (Ctrl+C dans son terminal), puis tape ces commandes. Tes projets restent ; un projet à convertir est sauvegardé juste avant.")}</p>
                <pre class="mono">{m().binome.marche.join("\n")}</pre>
                <button class="petit" onClick={() => void copier(m().binome.marche)}>
                  {copie() ? tr("Commandes copiées") : tr("Copier les commandes")}
                </button>
              </details>
            </li>
            <For each={m().harness} fallback={<li class="muted small">{tr("Aucun harness actif sur ce PC.")}</li>}>
              {harness}
            </For>
          </ul>
        )}
      </Show>
    </Groupe>
  );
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
      setMessage(tr("{nom} : c'est nettoyé.", { nom: l.nom }));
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
          <button class="petit discret" disabled={occupe()} aria-label={tr("Nettoyer {nom}", { nom: l.nom })} onClick={() => setDemandee(l.cle)}>{tr("Nettoyer")}</button>
        </div>
      </Show>
      <Show when={demandee() === l.cle}>
        <div class="place-perte" role="group" aria-label={tr("Nettoyer {nom} ?", { nom: l.nom })}>
          <p>
            <strong>{tr("Ce qui sera perdu.")}</strong> {l.perte} {tr("Le nettoyage {rendu}.", { rendu: rendu(l) })}
          </p>
          <button class="petit" disabled={occupe()} ref={(b) => queueMicrotask(() => b.focus())} onClick={() => setDemandee(null)}>{tr("Garder")}</button>
          <button class="petit danger" disabled={occupe()} onClick={() => void nettoyer(l)}>
            {occupe() ? tr("Nettoyage…") : tr("Nettoyer pour de bon")}
          </button>
        </div>
      </Show>
    </li>
  );

  return (
    <Groupe cle={tr("Place sur le disque")} titre={tr("Place sur le disque")} nu>
      <div class="entretien-tete" aria-busy={lu.loading}>
        <p role="status">{message() || (place() ? resumePlace(place()!) : lu.error ? "" : tr("Binome pèse ce qu'il garde…"))}</p>
        <button onClick={() => void relire()} disabled={occupe() || lu.loading}>{tr("Peser à nouveau")}</button>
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
                <For each={p().lignes} fallback={<li class="muted small">{tr("Rien pour l'instant.")}</li>}>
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
