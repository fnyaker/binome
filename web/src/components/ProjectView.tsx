import { For, Show, createEffect, createMemo, createResource, createSignal, onCleanup, onMount } from "solid-js";

import { contextFromSelection, ContextItem, Permission } from "../chat";
import { ProjectInfo, actorColor, api, localActor } from "../api";
import * as S from "../schema";
import { agentRole, choiceName } from "../settings";
import { ProjectSync } from "../sync";
import { notifierDemandes, nouvellesDemandes } from "../notifications";
import HarnessPanel from "./HarnessPanel";
import JournalAudit from "./JournalAudit";
import ChatPanel from "./ChatPanel";
import { ContexteDialog, JaugeContexte } from "./ContexteAgent";
import Canvas from "./Canvas";
import DocEditor from "./DocEditor";
import ProjectSettingsDialog from "./ProjectSettingsDialog";
import SettingsDialog from "./SettingsDialog";
import { definirAccents } from "../theme/accent";

export default function ProjectView(props: { projectId: string; onLeave: () => void }) {
  const sync = new ProjectSync(props.projectId, localActor());
  onCleanup(() => sync.close());
  const st = sync.state;

  const [canvas, setCanvas] = createSignal(S.ROOT_CANVAS);
  const [openDoc, setOpenDoc] = createSignal<string | null>(null);
  const [chatOpen, setChatOpen] = createSignal(true);
  // Sélection du canevas, partagée avec « Demander à l'agent ».
  const [selected, setSelected] = createSignal<string | null>(null);
  const [attach, setAttach] = createSignal<{ n: number; items: ContextItem[] } | null>(null);
  const ask = () => {
    const id = selected();
    const items = id ? contextFromSelection(st, [id]) : [];
    if (items.length === 0) return;
    setChatOpen(true);
    setAttach((a) => ({ n: (a?.n ?? 0) + 1, items }));
  };
  const [dialog, setDialog] = createSignal<"settings" | "project" | "audit" | null>(null);
  // L'agent dont on regarde le contexte.
  const [contexteDe, setContexteDe] = createSignal<{ id: string; name: string } | null>(null);
  const [info, { mutate: setInfo }] = createResource(async () =>
    (await api.listProjects()).find((p) => p.id === props.projectId),
  );
  // Liste d'agents poussée par le moteur (sous-agents créés ou arrêtés).
  createEffect(() => {
    const roster = sync.chat().roster;
    if (roster) setInfo((p) => (p ? { ...p, agents: roster } : p));
  });
  // Une approbation qui arrive pendant que l'humain regarde ailleurs : une
  // notification système, s'il les a allumées.
  let vues: Permission[] = [];
  createEffect(() => {
    const demandes = sync.chat().permissions;
    const visible = document.visibilityState === "visible" && document.hasFocus();
    notifierDemandes(nouvellesDemandes(vues, demandes), info()?.name ?? "Binome", visible);
    vues = demandes;
  });
  // L'accent propre du projet remplace celui de l'application tant qu'il est ouvert.
  createEffect(() => definirAccents({ projet: info()?.accent ?? null }));
  onCleanup(() => definirAccents({ projet: null }));
  const [discovery] = createResource(api.harnesses);
  // Le réseau des cartes des canevas qui ne le règlent pas : projet, sinon application.
  const [reglages] = createResource(() => api.settings().catch(() => null));
  const reseauDefaut = () => info()?.cardNetwork ?? reglages()?.cardNetwork ?? "ask";
  const harnessOf = (id: string) => discovery()?.harnesses.find((h) => h.id === id);
  const harnessName = (id: string) => harnessOf(id)?.name ?? id;

  // Si le canevas ou le document affiché disparaît (suppression distante), on revient en lieu sûr.
  const currentCanvas = createMemo(() => (st.canvases[canvas()] ? canvas() : S.ROOT_CANVAS));
  const currentDoc = createMemo(() => {
    const id = openDoc();
    return id && st.documents[id] ? id : null;
  });

  const sections = createMemo(() =>
    Object.entries(st.sections).sort(([, a], [, b]) => a.order - b.order),
  );
  const docsOf = (section: string) =>
    Object.entries(st.documents)
      .filter(([, d]) => d.section === section)
      .sort(([, a], [, b]) => a.order - b.order);
  const childCanvases = (parent: string) =>
    Object.entries(st.canvases).filter(([, c]) => c.parent === parent);

  const addSection = () => {
    sync.edit((d) => S.createSection(d, "Nouvelle section", Date.now()), "nouvelle section");
  };
  const removeSection = (id: string, name: string) => {
    sync.edit((d) => S.deleteSection(d, id), `suppression de la section ${name}`);
  };
  const removeCanvas = (id: string, name: string) => {
    if (currentCanvas() === id || S.canvasPath(st, currentCanvas()).includes(id)) setCanvas(S.ROOT_CANVAS);
    sync.edit((d) => S.deleteCanvas(d, id), `suppression du sous-canevas ${name}`);
  };
  const addDocument = (section: string) => {
    let id = "";
    sync.edit((d) => (id = S.createDocument(d, section, "Sans titre")), "nouveau document");
    setOpenDoc(id);
  };

  // Annuler / rétablir : seulement les changements de cet acteur, pas ceux des autres.
  const onKey = (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey)) return;
    const k = e.key.toLowerCase();
    if (k === "z" && !e.shiftKey) {
      e.preventDefault();
      sync.undo.undo();
    } else if ((k === "z" && e.shiftKey) || k === "y") {
      e.preventDefault();
      sync.undo.redo();
    }
  };
  onMount(() => window.addEventListener("keydown", onKey));
  onCleanup(() => window.removeEventListener("keydown", onKey));

  // Journal : qui a changé quoi, rafraîchi régulièrement.
  const [journal, { refetch }] = createResource(() => api.journal(props.projectId, 12));
  const timer = window.setInterval(refetch, 4000);
  onCleanup(() => window.clearInterval(timer));

  const CanvasTree = (p: { parent: string; depth: number }) => (
    <For each={childCanvases(p.parent)}>
      {([id, c]) => (
        <>
          <li>
            <button
              class="link"
              classList={{ active: currentCanvas() === id }}
              style={{ "padding-left": `${p.depth * 12}px` }}
              onClick={() => setCanvas(id)}
            >
              {c.name || "Sans nom"}
            </button>
            <button class="icon hover-only" title={`Supprimer ${c.name || "ce sous-canevas"}`} onClick={() => removeCanvas(id, c.name)}>
              ×
            </button>
          </li>
          <CanvasTree parent={id} depth={p.depth + 1} />
        </>
      )}
    </For>
  );

  return (
    <div
      class="project"
      classList={{ "with-doc": !!currentDoc() }}
      style={{ "grid-template-columns": `260px 1fr${currentDoc() ? " 420px" : ""} ${chatOpen() ? "360px" : "40px"}` }}
    >
      <aside class="sidebar">
        <button class="link back" onClick={props.onLeave}>
          ← Projets
        </button>
        <input
          class="project-name"
          value={st.meta.name}
          onChange={(e) => sync.edit((d) => S.renameProject(d, e.currentTarget.value), "renommage")}
        />
        <div class={`status ${sync.status()}`}>
          {
            {
              online: "Synchronisé",
              connecting: "Connexion…",
              offline: "Hors ligne, reconnexion…",
              closed: `Fermé : ${sync.closedReason() ?? ""}`,
            }[sync.status()]
          }
        </div>
        <button class="link small" onClick={() => setDialog("settings")}>
          Réglages
        </button>
        <button class="link small" onClick={() => setDialog("audit")}>
          Journal d'audit
        </button>

        <h3>
          Agents du projet
          <button class="icon" title="Réglages du projet" onClick={() => setDialog("project")} disabled={!info()}>
            Modifier
          </button>
        </h3>
        <ul class="project-agents">
          <For each={info()?.agents ?? []} fallback={<li class="muted small">Aucun agent.</li>}>
            {(a, i) => (
              <li>
                <span class="agent-name">{a.name}</span>
                <Show when={agentRole(info()?.agents ?? [], a)}>
                  {(role) => <span classList={{ subagent: !!a.spawnedBy, duplicable: !a.spawnedBy }}>{role()}</span>}
                </Show>
                <span class="muted small">
                  {[
                    harnessName(a.harness),
                    choiceName(harnessOf(a.harness), "model", a.model),
                    choiceName(harnessOf(a.harness), "thought_level", a.effort),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  {i() === 0 ? " (par défaut)" : ""}
                </span>
                <JaugeContexte
                  agentId={a.id}
                  name={a.name}
                  context={sync.chat().contexts[a.id]}
                  onOpen={() => setContexteDe({ id: a.id, name: a.name })}
                />
              </li>
            )}
          </For>
        </ul>

        <h3>Canevas</h3>
        <ul class="tree">
          <li>
            <button
              class="link"
              classList={{ active: currentCanvas() === S.ROOT_CANVAS }}
              onClick={() => setCanvas(S.ROOT_CANVAS)}
            >
              {st.canvases[S.ROOT_CANVAS]?.name ?? "Canevas principal"}
            </button>
          </li>
          <CanvasTree parent={S.ROOT_CANVAS} depth={1} />
        </ul>

        <h3>
          Sections
          <button class="icon" title="Nouvelle section" onClick={addSection}>
            +
          </button>
        </h3>
        <For each={sections()} fallback={<p class="muted small">Pas encore de section.</p>}>
          {([sid, s]) => (
            <div class="section">
              <div class="section-head">
                <input
                  class="inline"
                  value={s.name}
                  onChange={(e) => sync.edit((d) => S.renameSection(d, sid, e.currentTarget.value))}
                />
                <button class="icon" title="Nouveau document" onClick={() => addDocument(sid)}>
                  +
                </button>
                <button class="icon hover-only" title={`Supprimer la section ${s.name}`} onClick={() => removeSection(sid, s.name)}>
                  ×
                </button>
              </div>
              <ul>
                <For each={docsOf(sid)}>
                  {([did, d]) => (
                    <li>
                      <button
                        class="link"
                        classList={{ active: currentDoc() === did }}
                        onClick={() => setOpenDoc(did)}
                      >
                        {d.title || "Sans titre"}
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            </div>
          )}
        </For>

        <h3>Présents</h3>
        <ul class="peers">
          <li>
            <span class="dot" style={{ background: actorColor(sync.actor.id) }} />
            {sync.actor.name} (toi)
          </li>
          <For each={Object.values(sync.peers())}>
            {(p) => (
              <li>
                <span class="dot" style={{ background: actorColor(p.actor.id) }} />
                {p.actor.name}
                <Show when={p.state?.canvas && st.canvases[p.state.canvas!]}>
                  <span class="muted small"> · {st.canvases[p.state!.canvas!].name}</span>
                </Show>
              </li>
            )}
          </For>
        </ul>

        <h3>Harness du PC</h3>
        <HarnessPanel compact />

        <h3>Journal</h3>
        <ul class="journal">
          <For each={journal()}>
            {(e) => (
              <li>
                <span class="dot" style={{ background: actorColor(e.actorId) }} />
                <span>{e.actorName}</span>
                <span class="muted small">
                  {" "}
                  {e.summary} · {new Date(e.at).toLocaleTimeString("fr-FR")}
                </span>
              </li>
            )}
          </For>
        </ul>
      </aside>

      <Show when={sync.ready()} fallback={<div class="loading">Chargement du projet…</div>}>
        <Canvas
          sync={sync}
          canvasId={currentCanvas()}
          onNavigate={setCanvas}
          selected={selected()}
          onSelect={setSelected}
          onAsk={ask}
          agents={info()?.agents ?? []}
          reseauDefaut={reseauDefaut()}
        />
      </Show>

      <Show when={dialog() === "settings"}>
        <SettingsDialog onClose={() => setDialog(null)} />
      </Show>
      <Show when={dialog() === "project" && info()}>
        <ProjectSettingsDialog
          project={info() as ProjectInfo}
          onSaved={(p) => setInfo(p)}
          onClose={() => setDialog(null)}
        />
      </Show>
      <Show when={contexteDe()} keyed>
        {(c) => (
          <ContexteDialog
            projectId={props.projectId}
            agentId={c.id}
            name={c.name}
            sync={sync}
            onClose={() => setContexteDe(null)}
          />
        )}
      </Show>
      <Show when={dialog() === "audit"}>
        <JournalAudit projectId={props.projectId} agents={info()?.agents ?? []} onClose={() => setDialog(null)} />
      </Show>
      <Show when={sync.readOnly()}>
        <div class="closed-banner" role="note">
          Lecture seule : ce projet vient d'une version plus récente de Binome. Mets Binome à jour pour le modifier.
        </div>
      </Show>
      <Show when={sync.status() === "closed"}>
        <div class="closed-banner">
          Ce projet n'est plus disponible ({sync.closedReason()}).{" "}
          <button class="link" onClick={props.onLeave}>
            Retour aux projets
          </button>
        </div>
      </Show>

      <Show when={currentDoc()} keyed>
        {(id) => <DocEditor sync={sync} docId={id} onClose={() => setOpenDoc(null)} />}
      </Show>

      <ChatPanel
        sync={sync}
        agents={info()?.agents ?? []}
        open={chatOpen()}
        attach={attach()}
        onToggle={() => setChatOpen((o) => !o)}
        onOpenSettings={() => setDialog("project")}
        archived={!!info()?.archived}
        canevas={currentCanvas()}
      />
    </div>
  );
}
