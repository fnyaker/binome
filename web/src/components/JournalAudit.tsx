import { For, Show, createResource, createSignal } from "solid-js";

import { AuditEntry, AuditFilter, AuditKind, ProjectAgent, api } from "../api";
import { errorText } from "../dossiers";
import { AUDIT_KINDS, auditKindLabel, plusAncien } from "../reseau";
import Modal from "./Modal";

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
  // Lire une ressource en erreur lève : la fenêtre se viderait au lieu de le dire.
  const entrees = () => [...((page.error ? undefined : page()) ?? []), ...plus()];
  const changer = (patch: AuditFilter) => setFiltre({ ...filtre(), ...patch });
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
    <Modal title="Journal d'audit" onClose={props.onClose} wide>
      <div class="audit">
        <div class="inline-form audit-filtres">
          <select aria-label="Agent" onChange={(e) => changer({ agent: e.currentTarget.value })}>
            <option value="">Tous les agents</option>
            <For each={props.agents}>{(a) => <option value={a.id}>{a.name}</option>}</For>
          </select>
          <select aria-label="Sorte" onChange={(e) => changer({ kind: e.currentTarget.value as AuditKind | "" })}>
            <option value="">Toutes les sortes</option>
            <For each={AUDIT_KINDS}>{(k) => <option value={k.kind}>{k.label}</option>}</For>
          </select>
          <input type="search" aria-label="Rechercher" placeholder="Rechercher…" onChange={(e) => changer({ q: e.currentTarget.value })} />
        </div>
        <Show when={page.error || erreur()}>
          <p class="error small" role="alert">
            {erreur() ?? errorText(page.error)}
          </p>
        </Show>
        <table class="agents-table audit-table">
          <thead>
            <tr>
              <th>Quand</th>
              <th>Agent</th>
              <th>Sorte</th>
              <th>Action</th>
              <th>Détail</th>
              <th>Résultat</th>
            </tr>
          </thead>
          <tbody>
            <For
              each={entrees()}
              fallback={
                <tr>
                  <td colSpan={6} class="muted small">
                    {page.loading ? "Chargement…" : page.error ? "" : filtre().agent || filtre().kind || filtre().q ? "Rien ne correspond à ces filtres." : "Rien encore : ce que font les agents s'écrit ici."}
                  </td>
                </tr>
              }
            >
              {(e) => (
                <tr data-kind={e.kind}>
                  <td class="small muted">{new Date(e.at).toLocaleString("fr-FR")}</td>
                  <td>{e.agentName}</td>
                  <td class="small">{auditKindLabel(e.kind)}</td>
                  <td>{e.action}</td>
                  <td class="mono small audit-detail">{e.detail}</td>
                  <td class="small">{e.outcome}</td>
                </tr>
              )}
            </For>
          </tbody>
        </table>
        <Show when={!fin() && entrees().length > 0}>
          <button class="link" onClick={suite}>
            Plus anciennes
          </button>
        </Show>
      </div>
    </Modal>
  );
}
