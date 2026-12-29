// Les réglages d'une carte (docs/modeles.md § 5) : les paramètres de son
// modèle, sa mise à jour, et la garder comme modèle.

import { For, Index, Show, createMemo, createResource, createSignal } from "solid-js";

import { type ModeleInfo, type Parametre, api } from "../api";
import { dire, libelleSujet, liensDe, sujetsDuProjet } from "../cartes/echanges";
import { errorText } from "../dossiers";
import { partager } from "../echange";
import { aToi, deplacer, ligneNeuve, modeleDe, montre, nomPlugin, valeurDe } from "../modeles";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";
import Modal from "./Modal";
import { tr } from "../langues/langue";

type Valeurs = Record<string, unknown>;

/** Les sujets déjà utilisés dans le projet, proposés aux champs « sujet ». */
const LISTE_SUJETS = "reglages-carte-sujets";

/** Les fichiers du projet que ce paramètre peut prendre, à choisir ou à taper. */
function ChampFichier(props: { projet: string; carte: string; p: Parametre; valeur: string; nom: string; onChange: (v: string) => void }) {
  const [liste] = createResource(async () => {
    try {
      return (await api.carte.proposerFichiers(props.projet, props.carte, props.p.motif!)).fichiers;
    } catch {
      // Rien à proposer (dossier de travail absent…) : le chemin se tape.
      return [];
    }
  });
  const id = () => `reglages-carte-fichiers-${props.p.nom}`;
  return (
    <>
      <input
        type="text"
        list={id()}
        aria-label={props.nom}
        placeholder={liste()?.length ? tr("Choisis ou tape un chemin") : tr("Chemin dans le dossier de travail")}
        value={props.valeur}
        onInput={(e) => props.onChange(e.currentTarget.value)}
      />
      <datalist id={id()}>
        <For each={liste()}>{(f) => <option value={f} />}</For>
      </datalist>
    </>
  );
}

/** Le champ d'un paramètre simple. */
function Champ(props: {
  p: Parametre;
  valeur: unknown;
  /** Le nom lu par un lecteur d'écran (le libellé seul ne suffit pas dans une liste). */
  nom: string;
  agents: AgentNomme[];
  roles: string[];
  onChange: (v: unknown) => void;
}) {
  const nommes = (vide: string, noms: string[]) => {
    // Un nom effacé depuis reste montré : sinon la liste dirait autre chose que la carte.
    const garde = typeof props.valeur === "string" && props.valeur && !noms.includes(props.valeur) ? [props.valeur] : [];
    return [{ valeur: "", libelle: vide }, ...[...noms, ...garde].map((n) => ({ valeur: n, libelle: n }))];
  };
  const choix = () => {
    if (props.p.sorte === "agent") return nommes(tr("celui de la carte"), props.agents.map((a) => a.name));
    if (props.p.sorte === "role") return nommes(tr("tous les agents"), props.roles);
    return props.p.choix ?? [];
  };
  return (
    <Show
      when={["choix", "agent", "role"].includes(props.p.sorte)}
      fallback={
        <Show
          when={props.p.sorte === "case"}
          fallback={
            <input
              type={props.p.sorte === "nombre" ? "number" : "text"}
              step="any"
              list={props.p.sorte === "sujet" ? LISTE_SUJETS : undefined}
              aria-label={props.nom}
              value={String(props.valeur)}
              // À chaque frappe : « Appliquer » s'allume sans avoir à quitter le champ.
              // Un nombre à moitié tapé (« - », « 1. ») attend sa suite.
              onInput={(e) => {
                if (props.p.sorte !== "nombre") props.onChange(e.currentTarget.value);
                else if (!Number.isNaN(e.currentTarget.valueAsNumber)) props.onChange(e.currentTarget.valueAsNumber);
              }}
              onChange={(e) => props.p.sorte === "nombre" && props.onChange(e.currentTarget.valueAsNumber || 0)}
            />
          }
        >
          <input
            type="checkbox"
            aria-label={props.nom}
            checked={props.valeur === true}
            onChange={(e) => props.onChange(e.currentTarget.checked)}
          />
        </Show>
      }
    >
      <select aria-label={props.nom} onChange={(e) => props.onChange(e.currentTarget.value)}>
        <For each={choix()}>
          {(c) => (
            <option value={c.valeur} selected={c.valeur === props.valeur}>
              {c.libelle}
            </option>
          )}
        </For>
      </select>
    </Show>
  );
}

/** Un paramètre « liste » : une ligne par élément, à ajouter, ranger, retirer. */
function Lignes(props: { p: Parametre; valeur: Valeurs[]; agents: AgentNomme[]; roles: string[]; onChange: (v: Valeurs[]) => void }) {
  const champs = () => props.p.champs ?? [];
  const changer = (i: number, nom: string, v: unknown) =>
    props.onChange(props.valeur.map((l, j) => (i === j ? { ...l, [nom]: v } : l)));
  return (
    <fieldset class="param-liste">
      <legend>{props.p.libelle}</legend>
      <Index each={props.valeur}>
        {(ligne, i) => (
          <div class="param-ligne">
            <For each={champs()}>
              {(c) => (
                <Show when={montre(c, champs(), ligne())}>
                  <label class="param" title={c.aide}>
                    <span>{c.libelle}</span>
                    <Champ
                      p={c}
                      nom={tr("{libelle}, ligne {valeur}", { libelle: c.libelle, valeur: i + 1 })}
                      valeur={valeurDe(c, ligne())}
                      agents={props.agents}
                      roles={props.roles}
                      onChange={(v) => changer(i, c.nom, v)}
                    />
                  </label>
                </Show>
              )}
            </For>
            <span class="param-gestes">
              <button
                class="icon"
                title={tr("Monter")}
                disabled={i === 0}
                aria-label={tr("Monter la ligne {valeur}", { valeur: i + 1 })}
                onClick={() => props.onChange(deplacer(props.valeur, i, -1))}
              >
                <Icone nom="monter" />
              </button>
              <button
                class="icon"
                title={tr("Retirer")}
                aria-label={tr("Retirer la ligne {valeur}", { valeur: i + 1 })}
                onClick={() => props.onChange(props.valeur.filter((_, j) => j !== i))}
              >
                <Icone nom="supprimer" />
              </button>
            </span>
          </div>
        )}
      </Index>
      <button onClick={() => props.onChange([...props.valeur, ligneNeuve(champs())])}>
        <Icone nom="plus" taille={16} />
        {tr("Ajouter une ligne")}
      </button>
    </fieldset>
  );
}

export default function ReglagesCarte(props: {
  sync: ProjectSync;
  id: string;
  modeles: ModeleInfo[];
  agents: AgentNomme[];
  onChange: () => unknown;
  onClose: () => void;
}) {
  const projet = props.sync.projectId;
  const el = () => props.sync.state.elements[props.id];
  const lien = () => el()?.modele;
  const modele = () => modeleDe(lien(), props.modeles);
  const [reglages] = createResource(() => api.settings().catch(() => null));
  const roles = () => (reglages.latest?.roles ?? []).map((r) => r.name);
  const sujets = createMemo(() => sujetsDuProjet(props.sync.state.elements));
  const echanges = createMemo(() => liensDe(props.sync.state.elements, props.id));
  /** Son nom, ou pourquoi on ne le trouve plus. */
  const nomModele = () => {
    const l = lien()!;
    if (l.niveau === "plugin") return modele() ? tr("{nom}, plugin {nomPlugin}", { nom: modele()!.nom, nomPlugin: nomPlugin(l.id) }) : tr("« {id} », d'un plugin éteint ou absent", { id: l.id });
    return modele()?.nom ?? tr("« {id} », effacé depuis", { id: l.id });
  };
  const enRetard = () => (modele()?.version ?? 0) > (lien()?.version ?? 0);
  // Une copie : rien n'est écrit avant « Appliquer ».
  const [valeurs, setValeurs] = createSignal<Valeurs>(JSON.parse(JSON.stringify(el()?.parametres ?? {})));
  const regler = (nom: string, v: unknown) => setValeurs((avant) => ({ ...avant, [nom]: v }));
  const [nom, setNom] = createSignal(lien() && !aToi(lien()!) ? "" : (modele()?.nom ?? el()?.text ?? ""));
  const [description, setDescription] = createSignal("");
  const [commun, setCommun] = createSignal(false);
  /** Le résultat du dernier geste, montré près du bouton pressé. */
  type Geste = "maj" | "parametres" | "modele" | "partage";
  const [dit, setDit] = createSignal<{ geste: Geste; texte: string; erreur: boolean } | null>(null);
  const Dit = (p: { geste: Geste }) => (
    <Show when={dit()?.geste === p.geste && dit()}>
      {(d) => (
        <p class={d().erreur ? "error" : "muted small"} role={d().erreur ? "alert" : "status"}>
          {d().texte}
        </p>
      )}
    </Show>
  );
  // Les valeurs telles que la carte les a : ce qui en diffère se perdrait en fermant.
  const [appliquees, setAppliquees] = createSignal(JSON.stringify(valeurs()));
  const modifiees = () => JSON.stringify(valeurs()) !== appliquees();
  const [abandon, setAbandon] = createSignal(false);
  const fermer = () => {
    if (!modifiees() || abandon()) return props.onClose();
    setAbandon(true);
    setDit({ geste: "parametres", texte: tr("Ces réglages ne sont pas appliqués : fermer encore une fois les perd."), erreur: true });
  };

  const agir = async (geste: Geste, f: () => Promise<string>) => {
    setDit(null);
    setAbandon(false);
    try {
      setDit({ geste, texte: await f(), erreur: false });
    } catch (e) {
      setDit({ geste, texte: errorText(e), erreur: true });
    }
  };
  const appliquer = () =>
    agir("parametres", async () => {
      const v = valeurs();
      await api.modeles.regler(projet, props.id, { parametres: v });
      setAppliquees(JSON.stringify(v));
      return tr("Appliqué.");
    });
  const mettreAJour = () =>
    agir("maj", async () => {
      await api.modeles.regler(projet, props.id, { maj: true });
      return tr("Carte à jour. L'ancien code reste dans son historique.");
    });
  const garder = () =>
    agir("modele", async () => {
      const niveau = commun() ? "commun" : "projet";
      const r = await api.modeles.enregistrer(projet, { carte: props.id, nom: nom(), description: description(), niveau });
      await props.onChange();
      return tr("Modèle enregistré, version {version}.", { version: r.version });
    });

  const partagerCarte = () =>
    agir("partage", async () => {
      await partager(el()?.text || "carte", { projet, cartes: [props.id] });
      return tr("Fichier enregistré.");
    });

  return (
    <Modal title={tr("Réglages de la carte « {valeur} »", { valeur: el()?.text ?? "" })} wide onClose={fermer}>
      <div class="reglages-carte">
        <Show when={lien()}>
          <div class="reglages-modele">
            <span class="muted small">
              {lien()!.modifiee
                ? tr("Modèle {nom} · version {version} · code modifié", { nom: nomModele(), version: lien()!.version })
                : tr("Modèle {nom} · version {version}", { nom: nomModele(), version: lien()!.version })}
            </span>
            <Show when={enRetard()}>
              <button onClick={mettreAJour}>{tr("Passer à la version {version}", { version: modele()!.version })}</button>
              <Show when={lien()!.modifiee}>
                <span class="muted small">{tr("Tes changements du code restent dans son historique.")}</span>
              </Show>
            </Show>
          </div>
          <Dit geste="maj" />
        </Show>
        <Show when={(modele()?.parametres.length ?? 0) > 0}>
          <section>
            <h3 class="etiquette">{tr("Paramètres")}</h3>
            <datalist id={LISTE_SUJETS}>
              <For each={sujets()}>{(s) => <option value={s.sujet}>{libelleSujet(s)}</option>}</For>
            </datalist>
            <For each={modele()!.parametres}>
              {(p) => (
                <>
                  <Show
                    when={p.sorte === "liste"}
                    fallback={
                      <label class="param">
                        <span>{p.libelle}</span>
                        <Show
                          when={p.sorte === "fichier" && p.motif}
                          fallback={
                            <Champ
                              p={p}
                              nom={p.libelle}
                              valeur={valeurDe(p, valeurs())}
                              agents={props.agents}
                              roles={roles()}
                              onChange={(v) => regler(p.nom, v)}
                            />
                          }
                        >
                          <ChampFichier
                            projet={projet}
                            carte={props.id}
                            p={p}
                            nom={p.libelle}
                            valeur={String(valeurDe(p, valeurs()))}
                            onChange={(v) => regler(p.nom, v)}
                          />
                        </Show>
                      </label>
                    }
                  >
                    <Lignes
                      p={p}
                      valeur={valeurDe(p, valeurs()) as Valeurs[]}
                      agents={props.agents}
                      roles={roles()}
                      onChange={(v) => regler(p.nom, v)}
                    />
                  </Show>
                  <Show when={p.aide}>
                    <p class="muted small">{p.aide}</p>
                  </Show>
                </>
              )}
            </For>
            <div class="actions">
              <Dit geste="parametres" />
              <button class="primary" disabled={!modifiees()} onClick={appliquer}>{tr("Appliquer")}</button>
            </div>
          </section>
        </Show>
        <Show when={echanges().length > 0}>
          <section>
            <h3 class="etiquette">{tr("Échanges avec les autres cartes")}</h3>
            <ul class="echanges-carte">
              <For each={echanges()}>
                {(l) => (
                  <li>
                    <code>{l.sujet}</code>
                    <Show when={l.type}>
                      <span class="muted small">{l.type}</span>
                    </Show>
                    <span class="small">{dire(l)}</span>
                  </li>
                )}
              </For>
            </ul>
          </section>
        </Show>
        <section>
          <h3 class="etiquette">{tr("Garder comme modèle")}</h3>
          <label class="param">
            <span>{tr("Nom du modèle")}</span>
            <input
              aria-label={tr("Nom du modèle")}
              value={nom()}
              maxLength={60}
              onInput={(e) => setNom(e.currentTarget.value)}
            />
          </label>
          <label class="param">
            <span>{tr("Description")}</span>
            <input
              aria-label={tr("Description")}
              value={description()}
              maxLength={500}
              onInput={(e) => setDescription(e.currentTarget.value)}
            />
          </label>
          <label class="param-case">
            <input type="checkbox" checked={commun()} onChange={(e) => setCommun(e.currentTarget.checked)} />
            {tr("Disponible dans tous les projets")}
          </label>
          <div class="actions">
            <Dit geste="modele" />
            <button disabled={!nom().trim()} onClick={garder}>{tr("Enregistrer le modèle")}</button>
          </div>
        </section>
        <section>
          <h3 class="etiquette">{tr("Partager")}</h3>
          <p class="muted small">{tr("Un fichier avec le code et les réglages de la carte, sans son contenu ni ses accords. Il s'ouvre depuis « Modèles ».")}</p>
          <div class="actions">
            <Dit geste="partage" />
            <button onClick={partagerCarte}>{tr("Partager dans un fichier")}</button>
          </div>
        </section>
      </div>
    </Modal>
  );
}
