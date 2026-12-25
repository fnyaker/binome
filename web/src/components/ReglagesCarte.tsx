// Les réglages d'une carte (docs/modeles.md § 5) : les paramètres de son
// modèle, sa mise à jour, et la garder comme modèle.

import { For, Index, Show, createSignal } from "solid-js";

import { type ModeleInfo, type Parametre, api } from "../api";
import { errorText } from "../dossiers";
import { deplacer, ligneNeuve, modeleDe, valeurDe } from "../modeles";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";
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
      ? [
          { valeur: "", libelle: "celui de la carte" },
          ...props.agents.map((a) => ({ valeur: a.name, libelle: a.name })),
        ]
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
              onChange={(e) =>
                props.onChange(props.p.sorte === "nombre" ? e.currentTarget.valueAsNumber || 0 : e.currentTarget.value)
              }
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
                <label class="param">
                  <span>{c.libelle}</span>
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
                class="icon"
                title="Monter"
                disabled={i === 0}
                aria-label={`Monter la ligne ${i + 1}`}
                onClick={() => props.onChange(deplacer(props.valeur, i, -1))}
              >
                <Icone nom="monter" />
              </button>
              <button
                class="icon"
                title="Retirer"
                aria-label={`Retirer la ligne ${i + 1}`}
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
  const [message, setMessage] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);

  const agir = async (f: () => Promise<string>) => {
    setErreur(null);
    setMessage(null);
    try {
      setMessage(await f());
    } catch (e) {
      setErreur(errorText(e));
    }
  };
  const appliquer = () =>
    agir(async () => {
      await api.modeles.regler(projet, props.id, { parametres: valeurs() });
      return "Appliqué.";
    });
  const mettreAJour = () =>
    agir(async () => {
      await api.modeles.regler(projet, props.id, { maj: true });
      return "Carte à jour. L'ancien code reste dans son historique.";
    });
  const garder = () =>
    agir(async () => {
      const niveau = commun() ? "commun" : "projet";
      const r = await api.modeles.enregistrer(projet, {
        carte: props.id,
        nom: nom(),
        description: description(),
        niveau,
      });
      await props.onChange();
      return `Modèle enregistré, version ${r.version}.`;
    });

  return (
    <Modal title={`Réglages de la carte « ${el()?.text ?? ""} »`} wide onClose={props.onClose}>
      <div class="reglages-carte">
        <Show when={erreur()}>
          <p class="error" role="alert">
            {erreur()}
          </p>
        </Show>
        <Show when={message()}>
          <p class="muted small" role="status">
            {message()}
          </p>
        </Show>
        <Show when={lien()}>
          <div class="reglages-modele">
            <span class="muted small">
              Modèle {modele()?.nom ?? `« ${lien()!.id} », effacé depuis`} · version {lien()!.version}
              {lien()!.modifiee ? " · code modifié" : ""}
            </span>
            <Show when={enRetard()}>
              <button onClick={mettreAJour}>Passer à la version {modele()!.version}</button>
              <Show when={lien()!.modifiee}>
                <span class="muted small">Tes changements du code restent dans son historique.</span>
              </Show>
            </Show>
          </div>
        </Show>
        <Show when={(modele()?.parametres.length ?? 0) > 0}>
          <section>
            <h3 class="etiquette">Paramètres</h3>
            <For each={modele()!.parametres}>
              {(p) => (
                <>
                  <Show
                    when={p.sorte === "liste"}
                    fallback={
                      <label class="param">
                        <span>{p.libelle}</span>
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
              <button class="primary" onClick={appliquer}>
                Appliquer
              </button>
            </div>
          </section>
        </Show>
        <section>
          <h3 class="etiquette">Garder comme modèle</h3>
          <label class="param">
            <span>Nom du modèle</span>
            <input
              aria-label="Nom du modèle"
              value={nom()}
              maxLength={60}
              onInput={(e) => setNom(e.currentTarget.value)}
            />
          </label>
          <label class="param">
            <span>Description</span>
            <input
              aria-label="Description"
              value={description()}
              maxLength={500}
              onInput={(e) => setDescription(e.currentTarget.value)}
            />
          </label>
          <label class="param-case">
            <input type="checkbox" checked={commun()} onChange={(e) => setCommun(e.currentTarget.checked)} />
            Disponible dans tous les projets
          </label>
          <div class="actions">
            <button disabled={!nom().trim()} onClick={garder}>
              Enregistrer le modèle
            </button>
          </div>
        </section>
      </div>
    </Modal>
  );
}
