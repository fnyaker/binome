import { For, Show, createResource, createSignal, onCleanup } from "solid-js";

import { AuditEntry, AuditFilter, AuditKind, ProjectAgent, api } from "../api";
import { dateHeure } from "../dates";
import { errorText } from "../dossiers";
import { AUDIT_KINDS, auditKindLabel, detailAudit, plusAncien } from "../reseau";
import { Choix } from "./Champs";
import Modal from "./Modal";

import "../reglages.css";
import { tr } from "../langues/langue";

/** Entrées lues à la fois. */
const PAGE = 100;

/** Journal d'audit du projet : ce que les agents ont fait (outils, commandes,
 * réseau, approbations), filtrable par agent, sorte et texte ; les secrets y
 * sont masqués (voir docs/securite.md). */
export default function JournalAudit(props: { projectId: string; agents: ProjectAgent[]; onClose: () => void }) {
  const [filtre, setFiltre] = createSignal<AuditFilter>({ limit: PAGE });
  const [plus, setPlus] = createSignal<AuditEntry[]>([]);
  const [fin, setFin] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [page] = createResource(filtre, async (f) => {
    setPlus([]);
    setErreur(null);
    const r = await api.audit(props.projectId, f);
    setFin(r.length < PAGE);
    return r;
  });
  // Lire une ressource en échec relance son erreur.
  const entrees = () => (page.error ? [] : [...(page() ?? []), ...plus()]);
  const changer = (patch: AuditFilter) => setFiltre({ ...filtre(), ...patch });
  // La recherche suit la frappe, sans demander à chaque lettre.
  let attente: ReturnType<typeof setTimeout> | undefined;
  const cherche = (q: string, tarder: boolean) => {
    clearTimeout(attente);
    if ((filtre().q ?? "") === q) return;
    if (tarder) attente = setTimeout(() => changer({ q }), 280);
    else changer({ q });
  };
  onCleanup(() => clearTimeout(attente));
  const suite = async () => {
    setErreur(null);
    try {
      const r = await api.audit(props.projectId, { ...filtre(), before: plusAncien(entrees()) });
      setPlus([...plus(), ...r]);
      setFin(r.length < PAGE);
    } catch (e) {
      setErreur(errorText(e));
    }
  };

  return (
    <Modal title={tr("Journal d'audit")} onClose={props.onClose} rubriques>
      <div class="audit">
        <div class="audit-filtres">
          <input
            type="search"
            aria-label={tr("Rechercher")}
            placeholder={tr("Rechercher")}
            onInput={(e) => cherche(e.currentTarget.value, true)}
            onChange={(e) => cherche(e.currentTarget.value, false)}
          />
          <Choix
            label={tr("Agent")}
            valeur={filtre().agent ?? ""}
            options={[{ valeur: "", libelle: tr("Tous les agents") }, ...props.agents.map((a) => ({ valeur: a.id, libelle: a.name }))]}
            onChange={(agent) => changer({ agent })}
          />
          <Choix
            label={tr("Sorte")}
            valeur={filtre().kind ?? ""}
            options={[{ valeur: "", libelle: tr("Toutes les sortes") }, ...AUDIT_KINDS.map((k) => ({ valeur: k.kind, libelle: k.label }))]}
            onChange={(kind) => changer({ kind: kind as AuditKind | "" })}
          />
        </div>
        <Show when={erreur() ?? (page.error && errorText(page.error))}>
          <p class="error small audit-erreur" role="alert">
            {erreur() ?? errorText(page.error)}
          </p>
        </Show>
        <div class="audit-entrees">
          <table class="audit-table">
            <thead>
              <tr>
                <th>{tr("Quand")}</th>
                <th>{tr("Agent")}</th>
                <th>{tr("Action")}</th>
                <th>{tr("Détail")}</th>
                <th>{tr("Résultat")}</th>
              </tr>
            </thead>
            <tbody aria-busy={page.loading}>
              <For
                each={entrees()}
                fallback={
                  <tr>
                    <td colSpan={5} class="liste-vide">
                      {page.loading ? tr("Chargement…") : page.error ? "" : filtre().agent || filtre().kind || filtre().q ? tr("Rien ne correspond à ces filtres.") : tr("Rien encore : ce que font les agents s'écrit ici.")}
                    </td>
                  </tr>
                }
              >
                {(e) => (
                  <tr data-kind={e.kind}>
                    <td class="mono small muted audit-quand">{dateHeure(e.at, true)}</td>
                    <td>{e.agentName}</td>
                    <td>
                      {e.action}
                      <span class="ligne-aide">{auditKindLabel(e.kind)}</span>
                    </td>
                    <td>
                      <Detail detail={e.detail} />
                    </td>
                    <td>{e.outcome}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
          <Show when={!fin() && entrees().length > 0}>
            <button class="audit-suite" onClick={suite}>{tr("Entrées plus anciennes")}</button>
          </Show>
        </div>
      </div>
    </Modal>
  );
}

/** Au-delà, un détail se replie sur quelques lignes. */
const LONG = 160;

/** Le détail d'une entrée, un argument par ligne ; long, il se déplie. */
function Detail(props: { detail: string }) {
  const [deplie, setDeplie] = createSignal(false);
  const long = () => props.detail.length > LONG;
  return (
    <>
      <div class="audit-detail" classList={{ replie: long() && !deplie() }}>
        <For each={detailAudit(props.detail)}>
          {(d) => (
            <div>
              <Show when={d.nom}>
                <span class="audit-argument">{d.nom}</span>{" "}
              </Show>
              <span class="mono">{d.valeur}</span>
            </div>
          )}
        </For>
      </div>
      <Show when={long()}>
        <button class="petit discret" aria-expanded={deplie()} onClick={() => setDeplie(!deplie())}>
          {deplie() ? tr("Replier") : tr("Tout montrer")}
        </button>
      </Show>
    </>
  );
}
