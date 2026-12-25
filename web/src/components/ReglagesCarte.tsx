// Les réglages d'une carte (docs/modeles.md § 5) : les paramètres de son
// modèle, sa mise à jour, et la garder comme modèle.

import { For, Index, Show, createSignal } from "solid-js";

import { type ModeleInfo, type Parametre, api } from "../api";
import { errorText } from "../dossiers";
import { deplacer, ligneNeuve, modeleDe, valeurDe } from "../modeles";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import Modal from "./Modal";

type Valeurs = Record<string, unknown>;

/** Le champ d'un paramètre simple. */
function Champ(props: {
  p: Parametre;
  valeur: unknown;
  /** Le nom lu par un lecteur d'écran (le libellé seul ne suffit pas dans une liste). */
  nom: string;
  agents: AgentNomme[];
  onChange: (v: unknown) => void;
}) {
  const choix = () =>
    props.p.sorte === "agent"
      ? [{ valeur: "", libelle: "celui de la carte" }, ...props.agents.map((a) => ({ valeur: a.name, libelle: a.name }))]
      : (props.p.choix ?? []);
  return (
    <Show
      when={props.p.sorte === "choix" || props.p.sorte === "agent"}
      fallback={
        <Show
          when={props.p.sorte === "case"}
          fallback={
            <input
              type={props.p.sorte === "nombre" ? "number" : "text"}
              step="any"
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
function Lignes(props: { p: Parametre; valeur: Valeurs[]; agents: AgentNomme[]; onChange: (v: Valeurs[]) => void }) {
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
                <label class="small muted">
                  {c.libelle}
                  <Champ
                    p={c}
                    nom={`${c.libelle}, ligne ${i + 1}`}
                    valeur={valeurDe(c, ligne())}
                    agents={props.agents}
                    onChange={(v) => changer(i, c.nom, v)}
                  />
                </label>
              )}
            </For>
            <span class="param-gestes">
              <button
                class="small"
                disabled={i === 0}
                aria-label={`Monter la ligne ${i + 1}`}
                onClick={() => props.onChange(deplacer(props.valeur, i, -1))}
              >
                Monter
              </button>
              <button
                class="small"
                aria-label={`Retirer la ligne ${i + 1}`}
                onClick={() => props.onChange(props.valeur.filter((_, j) => j !== i))}
              >
                Retirer
              </button>
            </span>
          </div>
        )}
      </Index>
      <button class="small" onClick={() => props.onChange([...props.valeur, ligneNeuve(champs())])}>
        Ajouter une ligne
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
  const enRetard = () => (modele()?.version ?? 0) > (lien()?.version ?? 0);
  // Une copie : rien n'est écrit avant « Appliquer ».
  const [valeurs, setValeurs] = createSignal<Valeurs>(JSON.parse(JSON.stringify(el()?.parametres ?? {})));
  const regler = (nom: string, v: unknown) => setValeurs((avant) => ({ ...avant, [nom]: v }));
  const [nom, setNom] = createSignal(lien()?.niveau === "livre" ? "" : (modele()?.nom ?? el()?.text ?? ""));
  const [description, setDescription] = createSignal("");
  const [commun, setCommun] = createSignal(false);
  /** Le résultat du dernier geste, montré près du bouton pressé. */
  type Geste = "maj" | "parametres" | "modele";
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
    setDit({ geste: "parametres", texte: "Ces réglages ne sont pas appliqués : fermer encore une fois les perd.", erreur: true });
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
      return "Appliqué.";
    });
  const mettreAJour = () =>
    agir("maj", async () => {
      await api.modeles.regler(projet, props.id, { maj: true });
      return "La carte est à jour. L'ancien code est dans son historique (bouton Code).";
    });
  const garder = () =>
    agir("modele", async () => {
      const niveau = commun() ? "commun" : "projet";
      const r = await api.modeles.enregistrer(projet, { carte: props.id, nom: nom(), description: description(), niveau });
      await props.onChange();
      return `Modèle enregistré, version ${r.version}.`;
    });

  return (
    <Modal title={`Réglages de la carte « ${el()?.text ?? ""} »`} wide onClose={fermer}>
      <div class="reglages-carte">
        <Show when={lien()}>
          <p class="muted small">
            D'après le modèle {modele()?.nom ?? `« ${lien()!.id} », effacé depuis`}, version {lien()!.version}
            {lien()!.modifiee ? ", code modifié" : ""}.
          </p>
          <Show when={enRetard()}>
            <p>
              La version {modele()!.version} est disponible.{" "}
              {lien()!.modifiee ? "Elle remplacerait tes changements du code ; l'historique les garde. " : ""}
              <button onClick={mettreAJour}>Mettre à jour</button>
            </p>
          </Show>
          <Dit geste="maj" />
        </Show>
        <Show when={(modele()?.parametres.length ?? 0) > 0}>
          <section>
            <h3>Paramètres</h3>
            <For each={modele()!.parametres}>
              {(p) => (
                <>
                  <Show
                    when={p.sorte === "liste"}
                    fallback={
                      <label class="field">
                        {p.libelle}
                        <Champ
                          p={p}
                          nom={p.libelle}
                          valeur={valeurDe(p, valeurs())}
                          agents={props.agents}
                          onChange={(v) => regler(p.nom, v)}
                        />
                      </label>
                    }
                  >
                    <Lignes
                      p={p}
                      valeur={valeurDe(p, valeurs()) as Valeurs[]}
                      agents={props.agents}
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
              <button class="primary" disabled={!modifiees()} onClick={appliquer}>
                Appliquer
              </button>
              <Dit geste="parametres" />
            </div>
          </section>
        </Show>
        <section>
          <h3>Garder comme modèle</h3>
          <p class="muted small">
            Une copie réutilisable de cette carte, avec ses paramètres mais sans ses données. Le même nom fait une nouvelle
            version.
          </p>
          <label class="field">
            Nom du modèle
            <input aria-label="Nom du modèle" value={nom()} maxLength={60} onInput={(e) => setNom(e.currentTarget.value)} />
          </label>
          <label class="field">
            Description
            <input
              aria-label="Description"
              value={description()}
              maxLength={500}
              onInput={(e) => setDescription(e.currentTarget.value)}
            />
          </label>
          <label class="field">
            Disponible dans tous les projets
            <input type="checkbox" checked={commun()} onChange={(e) => setCommun(e.currentTarget.checked)} />
          </label>
          <div class="actions">
            <button disabled={!nom().trim()} onClick={garder}>
              Enregistrer le modèle
            </button>
            <Dit geste="modele" />
          </div>
        </section>
      </div>
    </Modal>
  );
}
