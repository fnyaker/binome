import { For, Match, Show, Switch, createEffect, createMemo, createSignal } from "solid-js";

import { ProjectAgent, actorColor } from "../api";
import {
  Activity,
  ChatMessage,
  Mentionable,
  Permission,
  agentStateLabel,
  completeMention,
  hasRejectOption,
  insertMention,
  mentionsIn,
  recipients,
} from "../chat";
import { Inline, parseMarkdown } from "../markdown";
import { ProjectSync } from "../sync";

const TOOL_LABELS = { pending: "en attente", in_progress: "en cours", completed: "terminé", failed: "échec" };
const PLAN_MARKS = { pending: "☐", in_progress: "◐", completed: "☑" };

const hour = (at: string) => new Date(at).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });

/** Texte brut avec les mentions surlignées. */
function Mentioned(props: { text: string; agents: Mentionable[] }) {
  const parts = createMemo(() => {
    const out: { text: string; mention: boolean }[] = [];
    let at = 0;
    for (const m of mentionsIn(props.text, props.agents)) {
      if (m.start > at) out.push({ text: props.text.slice(at, m.start), mention: false });
      out.push({ text: props.text.slice(m.start, m.end), mention: true });
      at = m.end;
    }
    if (at < props.text.length) out.push({ text: props.text.slice(at), mention: false });
    return out;
  });
  return (
    <For each={parts()}>
      {(p) => (p.mention ? <span class="mention">{p.text}</span> : <>{p.text}</>)}
    </For>
  );
}

function Inlines(props: { nodes: Inline[]; agents: Mentionable[] }) {
  return (
    <For each={props.nodes}>
      {(n) => (
        <Switch>
          <Match when={n.t === "text" && n}>{(t) => <Mentioned text={t().text} agents={props.agents} />}</Match>
          <Match when={n.t === "b" && n}>{(b) => <strong><Inlines nodes={b().children} agents={props.agents} /></strong>}</Match>
          <Match when={n.t === "i" && n}>{(i) => <em><Inlines nodes={i().children} agents={props.agents} /></em>}</Match>
          <Match when={n.t === "code" && n}>{(c) => <code>{c().text}</code>}</Match>
          <Match when={n.t === "a" && n}>
            {(a) => (
              <a href={a().href} target="_blank" rel="noopener noreferrer">
                <Inlines nodes={a().children} agents={props.agents} />
              </a>
            )}
          </Match>
        </Switch>
      )}
    </For>
  );
}

function Markdown(props: { text: string; agents: Mentionable[] }) {
  const blocks = createMemo(() => parseMarkdown(props.text));
  return (
    <div class="md">
      <For each={blocks()}>
        {(b) => (
          <Switch>
            <Match when={b.t === "p" && b}>{(p) => <p><Inlines nodes={p().inline} agents={props.agents} /></p>}</Match>
            <Match when={b.t === "code" && b}>{(c) => <pre><code>{c().text}</code></pre>}</Match>
            <Match when={b.t === "ul" && b}>
              {(l) => <ul><For each={l().items}>{(it) => <li><Inlines nodes={it} agents={props.agents} /></li>}</For></ul>}
            </Match>
            <Match when={b.t === "ol" && b}>
              {(l) => <ol><For each={l().items}>{(it) => <li><Inlines nodes={it} agents={props.agents} /></li>}</For></ol>}
            </Match>
          </Switch>
        )}
      </For>
    </div>
  );
}

function ActivityCard(props: { activity: Activity }) {
  return (
    <Switch>
      <Match when={props.activity.kind === "tool" && props.activity}>
        {(a) => (
          <div class="activity tool" data-status={(a() as any).status} aria-label="Outil">
            <span class="activity-title">{(a() as any).title}</span>
            <span class="chip">{TOOL_LABELS[(a() as any).status as keyof typeof TOOL_LABELS]}</span>
          </div>
        )}
      </Match>
      <Match when={props.activity.kind === "plan" && props.activity}>
        {(a) => (
          <ul class="activity plan" aria-label="Plan">
            <For each={(a() as any).entries as { content: string; status: keyof typeof PLAN_MARKS }[]}>
              {(e) => (
                <li data-status={e.status}>
                  <span aria-hidden="true">{PLAN_MARKS[e.status]}</span> {e.content}
                </li>
              )}
            </For>
          </ul>
        )}
      </Match>
    </Switch>
  );
}

function PermissionCard(props: { permission: Permission; sync: ProjectSync }) {
  return (
    <div class="permission-card" data-request-id={props.permission.requestId} role="group" aria-label="Demande d'autorisation">
      <div class="permission-title">{props.permission.title}</div>
      <div class="permission-actions">
        <For each={props.permission.options}>
          {(o) => (
            <button
              data-kind={o.kind}
              onClick={() => props.sync.permit(props.permission.requestId, o.optionId)}
            >
              {o.name}
            </button>
          )}
        </For>
        <Show when={!hasRejectOption(props.permission.options)}>
          <button class="ghost" aria-label="Refuser" onClick={() => props.sync.permit(props.permission.requestId, null)}>
            Refuser
          </button>
        </Show>
      </div>
    </div>
  );
}

function Message(props: { m: ChatMessage; agents: Mentionable[]; sync: ProjectSync; permissions: Permission[] }) {
  const m = () => props.m;
  return (
    <article
      class="chat-message"
      classList={{ system: m().authorKind === "system", error: m().status === "error" }}
      data-message-id={m().id}
      data-author-kind={m().authorKind}
      data-author-id={m().authorId}
      data-status={m().status}
    >
      <Show when={m().authorKind !== "system"}>
        <header>
          <span class="author" style={{ color: actorColor(m().authorId) }}>{m().authorName}</span>
          <time class="muted small" datetime={m().at}>{hour(m().at)}</time>
          <Show when={m().status === "cancelled"}><span class="chip">arrêté</span></Show>
          <Show when={m().status === "streaming" && m().authorKind === "agent"}>
            <button class="ghost small msg-stop" aria-label={`Arrêter ${m().authorName}`} onClick={() => props.sync.stop(m().authorId)}>
              ■ Stop
            </button>
          </Show>
        </header>
      </Show>
      <Show when={m().thought}>
        <details class="thought">
          <summary>Réflexion</summary>
          <div class="thought-text">{m().thought}</div>
        </details>
      </Show>
      <For each={m().activities}>{(a) => <ActivityCard activity={a} />}</For>
      <Show when={m().text}>
        <Show when={m().authorKind !== "system"} fallback={<div class="system-text">{m().text}</div>}>
          <Markdown text={m().text} agents={props.agents} />
        </Show>
      </Show>
      <Show when={m().status === "streaming" && m().authorKind === "agent"}>
        <span class="typing" role="status" aria-label="En cours de réponse">…</span>
      </Show>
      <For each={props.permissions}>{(p) => <PermissionCard permission={p} sync={props.sync} />}</For>
    </article>
  );
}

export default function ChatPanel(props: {
  sync: ProjectSync;
  agents: ProjectAgent[];
  onOpenSettings: () => void;
  open: boolean;
  onToggle: () => void;
}) {
  const { sync } = props;
  const chat = () => sync.chat();
  const mentionable = createMemo<Mentionable[]>(() => props.agents.map((a) => ({ id: a.id, name: a.name })));
  const thinking = () => props.agents.some((a) => chat().agents[a.id]?.state === "thinking");

  const [text, setText] = createSignal("");
  const [caret, setCaret] = createSignal(0);
  const [pick, setPick] = createSignal(0);
  const [dismissed, setDismissed] = createSignal(false);
  const [unsent, setUnsent] = createSignal(false);
  const completion = createMemo(() => (dismissed() ? null : completeMention(text(), caret(), mentionable())));
  const to = createMemo(() => recipients(text(), mentionable()));
  let input: HTMLTextAreaElement | undefined;
  let list: HTMLDivElement | undefined;
  let stick = true;

  const permissionsFor = (id: string) => chat().permissions.filter((p) => p.messageId === id);
  const orphans = () => chat().permissions.filter((p) => !chat().messages.some((m) => m.id === p.messageId));

  // Défilement automatique, sauf si l'utilisateur a remonté.
  createEffect(() => {
    chat();
    if (stick && list) list.scrollTop = list.scrollHeight;
  });
  const onScroll = () => {
    if (list) stick = list.scrollHeight - list.scrollTop - list.clientHeight < 40;
  };

  const syncCaret = () => {
    setCaret(input?.selectionStart ?? text().length);
    setPick(0);
  };
  const choose = (name: string) => {
    const c = completion();
    if (!c) return;
    const r = insertMention(text(), c, name);
    setText(r.text);
    setCaret(r.caret);
    queueMicrotask(() => {
      input?.focus();
      input?.setSelectionRange(r.caret, r.caret);
    });
  };
  const send = () => {
    const t = text().trim();
    if (!t) return;
    if (sync.say(t)) {
      setText("");
      setCaret(0);
      setUnsent(false);
      stick = true;
    } else setUnsent(true);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const c = completion();
    if (c) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const n = c.names.length;
        setPick((p) => (p + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        choose(c.names[pick()] ?? c.names[0]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setDismissed(true);
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    }
  };

  return (
    <aside class="chat-panel" classList={{ collapsed: !props.open }} aria-label="Conversation">
      <Show
        when={props.open}
        fallback={
          <button class="chat-toggle" aria-label="Ouvrir la conversation" title="Ouvrir la conversation" onClick={props.onToggle}>
            💬
          </button>
        }
      >
        <header class="chat-head">
          <div class="chat-tabs" role="tablist">
            <button role="tab" aria-selected="true" class="tab active">Fil</button>
            <Show when={thinking()}>
              <button class="stop-all" aria-label="Tout arrêter" onClick={() => sync.stop()}>■ Stop</button>
            </Show>
            <button class="icon" aria-label="Replier la conversation" title="Replier" onClick={props.onToggle}>»</button>
          </div>
          <div class="agent-pills">
            <For each={props.agents} fallback={<span class="muted small">Aucun agent</span>}>
              {(a) => {
                const st = () => chat().agents[a.id]?.state ?? "idle";
                return (
                  <span class="agent-pill" data-agent-id={a.id} data-state={st()} title={chat().agents[a.id]?.detail ?? ""}>
                    <span class="pill-name" style={{ color: actorColor(a.id) }}>{a.name}</span>
                    <span class="muted small">{agentStateLabel(st())}</span>
                  </span>
                );
              }}
            </For>
          </div>
        </header>

        <div class="chat-messages" role="log" aria-label="Messages" ref={list} onScroll={onScroll}>
          <For each={chat().messages} fallback={<p class="muted small chat-empty">Aucun message pour l'instant.</p>}>
            {(m) => <Message m={m} agents={mentionable()} sync={sync} permissions={permissionsFor(m.id)} />}
          </For>
          <For each={orphans()}>{(p) => <PermissionCard permission={p} sync={sync} />}</For>
        </div>

        <footer class="chat-input">
          <Show
            when={props.agents.length > 0}
            fallback={
              <p class="muted small">
                Ce projet n'a pas d'agent.{" "}
                <button class="link" onClick={props.onOpenSettings}>Ajouter un agent dans les réglages du projet</button>
              </p>
            }
          >
            <Show when={completion()}>
              {(c) => (
                <ul class="mention-menu" role="listbox" aria-label="Mentions">
                  <For each={c().names}>
                    {(n, i) => (
                      <li
                        role="option"
                        aria-selected={i() === pick()}
                        classList={{ active: i() === pick() }}
                        onMouseDown={(e) => {
                          e.preventDefault();
                          choose(n);
                        }}
                      >
                        @{n}
                      </li>
                    )}
                  </For>
                </ul>
              )}
            </Show>
            <textarea
              ref={input}
              class="chat-text"
              aria-label="Message"
              placeholder="Écris un message… (@ pour mentionner)"
              rows={2}
              value={text()}
              onInput={(e) => {
                setText(e.currentTarget.value);
                setDismissed(false);
                setUnsent(false);
                syncCaret();
              }}
              onKeyDown={onKeyDown}
              onKeyUp={(e) => !["ArrowDown", "ArrowUp", "Enter", "Tab", "Escape"].includes(e.key) && syncCaret()}
              onClick={syncCaret}
            />
            <div class="chat-send-row">
              <span class="chat-recipients muted small" aria-label="Destinataires">
                → {to().map((a) => a.name).join(", ")}
              </span>
              <button class="send" aria-label="Envoyer" disabled={!text().trim()} onClick={send}>Envoyer</button>
            </div>
            <Show when={unsent()}><p class="error small">Hors ligne : message non envoyé.</p></Show>
          </Show>
        </footer>
      </Show>
    </aside>
  );
}
