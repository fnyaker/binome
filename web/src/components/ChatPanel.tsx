import { For, Index, Match, Show, Switch, createEffect, createMemo, createSignal, on, untrack } from "solid-js";

import { ProjectAgent, actorColor } from "../api";
import {
  Channel,
  ChatMessage,
  ContextItem,
  FIL,
  Mentionable,
  Permission,
  channelMessages,
  channelRecipients,
  completeMention,
  contextPreview,
  defaultChannelName,
  findChannel,
  hasRejectOption,
  insertMention,
  mentionsIn,
  recipients,
  unreadCounts,
} from "../chat";
import type { AvisAttendu } from "../apercu";
import { champGarde } from "../brouillons";
import { etroite } from "../ecran";
import { etapes, outilsDe, texteDe } from "../activite";
import { extraire } from "../confiance";
import { lireCitation } from "../code";
import { lireEtiquette } from "../annotations";
import { consigneALAgent } from "../messageAgent";
import { liaisonDe } from "../liaisonCode";
import { listerFlux } from "../flux/modele";
import { commandesDe, commandesFlux, completeCommand, insertCommand } from "../contexte";
import { avisDossiers, dossiersDe, fichiersDe, imagesDe, porteDesFichiers } from "../fichiers";
import { dictee, remettre } from "../conversation";
import { errorText } from "../dossiers";
import { pageVisible } from "../onglet";
import { jourChange } from "../quand";
import { mesMessages, rappeler } from "../rappel";
import { permissionLabel } from "../securite";
import { insecables } from "../markdown";
import { ProjectSync } from "../sync";
import { defilerVers } from "./fichier/defiler";
import { insertText } from "../voix";
import { EnCeMoment, EnTrain, Outils, Plan, Reflexion } from "./Activite";
import BoutonCopier from "./BoutonCopier";
import { BoutonsImage, ImagesJointes, TemoinPartage, creerCaptures } from "./Captures";
import Icone from "./Icone";
import ImageJointe from "./ImageJointe";
import Conversation from "./Conversation";
import { ChargerFil, creerRemontee } from "./filAncien";
import AttentesFlux from "./flux/Attentes";
import { BarreLecture, BoutonLire, type Lecture, creerLecture } from "./Lecture";
import Confiance from "./Confiance";
import Markdown from "./Markdown";
import Micro, { AppelDuMicro } from "./Micro";
import { fragments, region, tr, trn } from "../langues/langue";

const hour = (at: string) => new Date(at).toLocaleTimeString(region(), { hour: "2-digit", minute: "2-digit" });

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

export function PermissionCard(props: { permission: Permission; sync: ProjectSync }) {
  return (
    <div
      class="permission-card"
      data-request-id={props.permission.requestId}
      data-kind={props.permission.kind ?? "permission"}
      role="group"
      aria-label={tr("Demande d'autorisation")}
    >
      <div class="permission-kind small muted">{permissionLabel(props.permission.kind)}</div>
      <div class="permission-title">{props.permission.title}</div>
      <Show when={props.permission.detail}>
        {(d) => <div class="permission-detail small" role="region" tabindex="0" aria-label={tr("Détail de la demande")}>{d()}</div>}
      </Show>
      <Show when={props.permission.remember}>
        <p class="small muted permission-remember">{tr("Ton accord sera retenu pour cet agent.")}</p>
      </Show>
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
          <button class="ghost" aria-label={tr("Refuser")} onClick={() => props.sync.permit(props.permission.requestId, null)}>{tr("Refuser")}</button>
        </Show>
      </div>
    </div>
  );
}

/** Un agent attend l'avis de l'humain sur l'aperçu : de quoi y aller. */
export function AvisCard(props: { avis: AvisAttendu; onVoir: () => void }) {
  return (
    <div class="permission-card avis-card" role="group" aria-label={tr("Avis demandé")}>
      <span>
        <For each={fragments(tr("<b>{nom}</b> attend ton avis.", { nom: props.avis.nom }))}>{(f) => (f.balise ? <strong>{f.texte}</strong> : f.texte)}</For>
      </span>
      <button class="small primary" onClick={props.onVoir}>{tr("Voir l'aperçu")}</button>
    </div>
  );
}

/** Ce que dit Binome ; une consigne à un agent se déplie. */
function TexteSysteme(props: { texte: string }) {
  return (
    <div class="system-text">
      <Show when={consigneALAgent(props.texte)} fallback={insecables(props.texte)}>
        {(c) => (
          <details>
            <summary>{insecables(c().debut)}</summary>
            <span>{insecables(c().suite)}</span>
          </details>
        )}
      </Show>
    </div>
  );
}

function Message(props: { m: ChatMessage; agents: Mentionable[]; sync: ProjectSync; permissions: Permission[]; canevas: string; lecture: Lecture }) {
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
          <span class="dot" classList={{ agent: m().authorKind === "agent" }} aria-hidden="true" style={{ background: actorColor(m().authorId) }} />
          <span class="author">{m().authorName}</span>
          <time class="muted small mono" datetime={m().at}>{hour(m().at)}</time>
          <Show when={m().status === "cancelled"}><span class="chip">{tr("arrêté")}</span></Show>
          <span class="message-actions">
            <BoutonLire l={props.lecture} m={m()} />
            <Show when={m().status !== "streaming" && m().text}>
              <BoutonCopier texte={() => m().text} libelle={tr("Copier le message")} />
            </Show>
          </span>
          <Show when={m().status === "streaming" && m().authorKind === "agent"}>
            <button class="ghost small msg-stop" aria-label={tr("Arrêter {nom}", { nom: m().authorName })} onClick={() => (props.sync.stop(m().authorId), props.lecture.arreter())}>
              <Icone nom="stop" taille={16} />
              {tr("Arrêter")}
            </button>
          </Show>
        </header>
      </Show>
      <Reflexion m={m()} />
      <Plan m={m()} />
      <Show when={m().authorKind !== "system"} fallback={<TexteSysteme texte={m().text} />}>
        <Index each={etapes(m())}>
          {(e) => (
            <Switch>
              <Match when={texteDe(e())}>
                {(t) => {
                  const lu = () => (m().authorKind === "agent" ? extraire(t()) : { texte: t(), badge: null });
                  return (
                    <>
                      <Markdown text={lu().texte} texte={(x) => <Mentioned text={x} agents={props.agents} />} onOuvrir={liaisonDe(props.sync).ouvrir} />
                      <Show when={lu().badge}>{(b) => <Confiance badge={b()} onOuvrir={liaisonDe(props.sync).ouvrir} />}</Show>
                    </>
                  );
                }}
              </Match>
              <Match when={outilsDe(e())}>{(o) => <Outils outils={o()} fini={m().status !== "streaming"} onOuvrir={liaisonDe(props.sync).ouvrir} />}</Match>
            </Switch>
          )}
        </Index>
      </Show>
      <Show when={dictee(m())}>
        {(d) => (
          <Show when={d().exact} fallback={<span class="muted small">{tr("Dit à voix haute")}</span>}>
            <details class="dictee small">
              <summary>{tr("Dit à voix haute, texte exact")}</summary>
              <p>{d().exact}</p>
            </details>
          </Show>
        )}
      </Show>
      <Show when={(m().images ?? []).length > 0}>
        <div class="context-chips" aria-label={tr("Images jointes")}>
          <For each={m().images}>{(i) => <ImageJointe sync={props.sync} image={i} canevas={props.canevas} />}</For>
        </div>
      </Show>
      <Show when={(m().context ?? []).length > 0}>
        <div class="context-chips" aria-label={tr("Contexte joint")}>
          <For each={m().context}>
            {(c) => {
              const lignes = c.kind === "code" ? lireCitation(c.title) : null;
              const endroit = c.kind === "code" && !lignes ? lireEtiquette(c.title) : null;
              const l = liaisonDe(props.sync);
              const ouvrir = lignes ? () => l.ouvrir(lignes.chemin, lignes) : endroit && (() => l.enCarte(endroit.chemin, endroit.endroit));
              return (
                <Show
                  when={ouvrir}
                  fallback={
                    <span class="context-chip" data-kind={c.kind} title={contextPreview(c.text)}>
                      {c.title}
                    </span>
                  }
                >
                  {(o) => (
                    <button
                      class="context-chip"
                      data-kind="code"
                      title={contextPreview(c.text)}
                      onClick={() => o()()}
                    >
                      {c.title}
                    </button>
                  )}
                </Show>
              );
            }}
          </For>
        </div>
      </Show>
      <Show when={m().status === "streaming" && m().authorKind === "agent"}>
        <EnTrain m={m()} attend={props.permissions.length > 0} />
      </Show>
      <For each={props.permissions}>{(p) => <PermissionCard permission={p} sync={props.sync} />}</For>
    </article>
  );
}

export default function ChatPanel(props: {
  sync: ProjectSync;
  agents: ProjectAgent[];
  onOpenSettings: () => void;
  /** Les harness connectés, pour donner son premier agent au projet. */
  harness: { id: string; name: string }[];
  onAjouterAgent: (harness: string) => Promise<void>;
  open: boolean;
  onToggle: () => void;
  /** Demande « Demander à l'agent » : éléments à joindre ; `n` change à chaque demande. */
  attach?: { n: number; items: ContextItem[]; images?: File[]; texte?: string } | null;
  /** Un message à amener sous les yeux, dans son onglet ; `n` change à chaque demande. */
  viser?: { n: number; id: string } | null;
  /** Les avis que des agents attendent sur l'aperçu. */
  avis: AvisAttendu[];
  onVoirApercu: (a: AvisAttendu) => void;
  onVoirCarte: (carte: string) => void;
  /** Ce que les flux attendent de l'humain : combien, et de quoi aller le voir. */
  attentesFlux: number;
  onVoirFlux: (flux: string) => void;
  /** Projet archivé : les agents ne travaillent pas. */
  archived?: boolean;
  /** Le canevas affiché : une image du fil s'y pose. */
  canevas: string;
  /** Le nombre de messages non lus, tous onglets réunis (barre du téléphone). */
  onNonLus?: (n: number) => void;
}) {
  const { sync } = props;
  let placeVoix!: HTMLDivElement;
  const chat = () => sync.chat();
  const mentionable = createMemo<Mentionable[]>(() => props.agents.map((a) => ({ id: a.id, name: a.name })));

  // Onglets : le fil, puis un par canal privé.
  const [tab, setTab] = createSignal(FIL);
  const channel = createMemo<Channel | undefined>(() => chat().channels.find((c) => c.id === tab()));
  // Un canal qui disparaît ramène au fil.
  const current = createMemo(() => (tab() === FIL || channel() ? tab() : FIL));
  const currentChannel = () => (current() === FIL ? undefined : channel());
  const shown = createMemo(() => channelMessages(chat().messages, current()));
  // Les plus anciens, à la demande (docs/conversation.md).
  const remontee = creerRemontee({ projet: sync.projectId, canal: current, derniers: shown, recus: () => chat().messages.length });
  const tous = createMemo(remontee.tous);
  const parId = createMemo(() => new Map(tous().map((m) => [m.id, m])));
  // Participants que l'on peut mentionner dans l'onglet courant.
  const scope = createMemo<Mentionable[]>(() => {
    const c = currentChannel();
    return c ? channelRecipients(c, mentionable()) : mentionable();
  });

  // Non-lus : nombre de messages déjà montrés par onglet, tenu côté client.
  const [seen, setSeen] = createSignal<Record<string, number>>({});
  const total = (channelId: string) => channelMessages(chat().messages, channelId).length;
  // Mémo : `chat()` change à chaque message, mais l'historique ne se charge qu'une fois.
  const loaded = createMemo(() => chat().loaded);
  createEffect(
    on(
      loaded,
      (loaded) => {
        if (!loaded) return;
        const all: Record<string, number> = { [FIL]: total(FIL) };
        for (const c of chat().channels) all[c.id] = total(c.id);
        setSeen(all);
      },
    ),
  );
  createEffect(() => {
    const id = current();
    const n = props.open && pageVisible() && chat().loaded ? total(id) : -1;
    if (n >= 0) setSeen((s) => (s[id] === n ? s : { ...s, [id]: n }));
  });
  const unread = createMemo(() => unreadCounts(chat().messages, seen(), sync.actor.id));
  const nonLus = createMemo(() => Object.values(unread()).reduce((a, b) => a + b, 0));
  createEffect(() => props.onNonLus?.(nonLus()));
  /** Repliée, la conversation dit ce qui attend : messages et autorisations. */
  const aVoir = () => nonLus() + chat().permissions.length + props.avis.length + props.attentesFlux;

  // Nouveau canal.
  const [creating, setCreating] = createSignal(false);
  const [picked, setPicked] = createSignal<string[]>([]);
  const [chanName, setChanName] = createSignal("");
  const [waiting, setWaiting] = createSignal<{ members: string[]; name: string } | null>(null);
  const pickedInOrder = () => props.agents.filter((a) => picked().includes(a.id));
  const placeholderName = () => defaultChannelName(pickedInOrder().map((a) => a.name));
  const togglePick = (id: string) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  const createChannel = (e: Event) => {
    e.preventDefault();
    const members = pickedInOrder().map((a) => a.id);
    if (members.length === 0) return;
    const name = chanName().trim();
    const known = findChannel(chat().channels, members, name);
    if (known) setTab(known.id);
    else if (sync.openChannel(members, name || undefined)) setWaiting({ members, name });
    else return;
    setCreating(false);
    setPicked([]);
    setChanName("");
  };
  // Dès que le moteur annonce le canal demandé, on bascule dessus.
  createEffect(() => {
    const w = waiting();
    if (!w) return;
    const c = findChannel(chat().channels, w.members, w.name);
    if (c) {
      setTab(c.id);
      setWaiting(null);
    }
  });

  // Contexte joint au prochain message.
  const [context, setContext] = createSignal<ContextItem[]>([]);
  createEffect(
    on(
      () => props.attach?.n,
      () => {
        const items = props.attach?.items;
        if (!items) return;
        setContext((cur) => [...cur.filter((c) => !items.some((i) => i.id === c.id)), ...items]);
        if (props.attach?.texte) reprendre(props.attach.texte);
        if (props.attach?.images?.length) void captures.joindre(props.attach.images);
        // Le champ n'existe qu'une fois le panneau ouvert.
        queueMicrotask(() => input?.focus());
      },
      { defer: true },
    ),
  );
  const thinking = () => props.agents.some((a) => chat().agents[a.id]?.state === "thinking");

  // Gardé par ce navigateur : recharger la page ne le perd pas.
  const [text, setText] = champGarde(`fil.${sync.projectId}`);
  const [rang, setRang] = createSignal<number | null>(null);
  const [caret, setCaret] = createSignal(0);
  const [pick, setPick] = createSignal(0);
  /** Le choix fait au clavier reste visible quand le menu défile. */
  const enVue = (choisi: () => boolean) => (li: HTMLLIElement) =>
    createEffect(() => choisi() && queueMicrotask(() => li.scrollIntoView({ block: "nearest" })));
  const [dismissed, setDismissed] = createSignal(false);
  /** Le message n'est pas parti ; « attente » : il part dès que le projet, à
   * peine ouvert, est relié, sauf si l'humain y retouche. */
  const [unsent, setUnsent] = createSignal<false | "attente" | "horsLigne">(false);
  const completion = createMemo(() => (dismissed() ? null : completeMention(text(), caret(), scope())));
  const to = createMemo(() => {
    const c = currentChannel();
    return c ? channelRecipients(c, mentionable()) : recipients(text(), mentionable());
  });
  // Commandes de Binome et des harness des destinataires, après « / ».
  const commandMenu = createMemo(() =>
    dismissed() || completion()
      ? null
      : completeCommand(text(), caret(), [
          ...commandesFlux(listerFlux(sync.state)),
          ...commandesDe(chat().commands, to().map((a) => a.id)),
        ]),
  );
  let input: HTMLTextAreaElement | undefined;
  /** Insère des mots (dictée) au curseur du champ. */
  const inserer = (mots: string) => {
    const r = insertText(text(), input?.selectionStart ?? text().length, mots);
    setText(r.text);
    setCaret(r.caret);
    setUnsent(false);
    queueMicrotask(() => {
      input?.focus();
      input?.setSelectionRange(r.caret, r.caret);
    });
  };
  /** Remet à la fin du champ une demande dite qui n'est pas partie, sans
   * déplacer le curseur de l'humain s'il est en train d'écrire. */
  const reprendre = (demande: string) => {
    const ici = document.activeElement === input ? input?.selectionStart : null;
    setText(remettre(text(), demande));
    setUnsent(false);
    if (ici != null) input?.setSelectionRange(ici, ici);
  };
  // Images jointes et partage d'écran (docs/captures.md).
  const captures = creerCaptures({
    sync,
    agents: () => props.agents,
    mentionnables: mentionable,
    destinataires: to,
    canal: current,
    texte: text,
    inserer,
    ouvrir: () => props.open || props.onToggle(),
  });
  // Lire les messages à voix haute (docs/lecture.md), même panneau replié.
  const lecture = creerLecture({ sync, agents: () => props.agents });
  const [ajout, setAjout] = createSignal(false);
  const [echecAjout, setEchecAjout] = createSignal<string | null>(null);
  const ajouter = async (harness: string) => {
    setAjout(true);
    setEchecAjout(null);
    await props.onAjouterAgent(harness).then(
      () => queueMicrotask(() => input?.focus()),
      (e) => setEchecAjout(errorText(e)),
    );
    setAjout(false);
  };
  /** Le champ est là : il y a un agent à qui écrire. */
  const composable = () => props.open && props.agents.length > 0;
  /** Une image collée se joint ; un texte collé reste un texte. */
  const coller = (e: ClipboardEvent) => {
    const images = imagesDe(e.clipboardData);
    if (images.length === 0) return;
    e.preventDefault();
    void captures.joindre(images);
  };
  let list: HTMLDivElement | undefined;
  // L'humain a remonté le fil : il ne descend plus tout seul.
  const [enBas, setEnBas] = createSignal(true);

  const permissionsFor = (id: string) => chat().permissions.filter((p) => p.messageId === id);
  const orphans = () => chat().permissions.filter((p) => !chat().messages.some((m) => m.id === p.messageId));

  const descendre = () => {
    setEnBas(true);
    if (list) list.scrollTop = list.scrollHeight;
  };
  // Défilement automatique, sauf si l'utilisateur a remonté.
  createEffect(() => {
    chat();
    current();
    if (untrack(enBas)) descendre();
  });
  const onScroll = () => {
    if (list) setEnBas(list.scrollHeight - list.scrollTop - list.clientHeight < 40);
  };

  /** Charge plus de messages sans bouger ce qu'on lit : `repere`, son élément. */
  const charger = async (page: () => Promise<unknown>, repere: string | undefined) => {
    const e = () => repere && list?.querySelector(`[data-message-id="${CSS.escape(repere)}"]`);
    const haut = (x = e()) => (x ? x.getBoundingClientRect().top : 0);
    const avant = haut();
    const caler = () => list?.scrollBy(0, haut() - avant);
    setEnBas(false);
    await page();
    caler();
    // Le navigateur a pu le faire aussi, à l'image suivante.
    requestAnimationFrame(caler);
  };

  createEffect(
    on(
      () => props.viser?.n,
      async (n) => {
        const id = props.viser?.id;
        if (!id) return;
        setEnBas(false);
        const m = { id, channel: chat().messages.find((x) => x.id === id)?.channel ?? (await remontee.trouver(id)) };
        // Illisible, ou un autre a été demandé entre-temps.
        if (!m.channel || props.viser?.n !== n) return;
        setTab(m.channel);
        // Le panneau vient peut-être de s'ouvrir : ses messages arrivent avec l'image suivante.
        requestAnimationFrame(() => {
          const e = list?.querySelector(`[data-message-id="${CSS.escape(m.id)}"]`);
          if (!e) return;
          defilerVers(list!, e, "milieu");
          e.classList.add("vise");
          e.addEventListener("animationend", () => e.classList.remove("vise"), { once: true });
        });
      },
      { defer: true },
    ),
  );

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
  const chooseCommand = (name: string) => {
    const c = commandMenu();
    if (!c) return;
    const r = insertCommand(text(), c, name);
    setText(r.text);
    setCaret(r.caret);
    queueMicrotask(() => {
      input?.focus();
      input?.setSelectionRange(r.caret, r.caret);
    });
  };
  // Un texte ou des images ; une commande de Binome n'emporte pas d'image.
  const pretAPartir = () =>
    !captures.envoi() && !captures.bloque() && (!!text().trim() || captures.jointes().length > 0);
  /** Envoie le champ, ou `autre` à sa place (même message, autre agent). */
  const send = async (autre?: string) => {
    if (captures.envoi() || (autre === undefined && !pretAPartir())) return;
    const saisi = text();
    const t = (autre ?? saisi).trim();
    const [canal, contexte] = [current(), context()];
    const avecImages = captures.jointes().length > 0 && !captures.commande();
    const images = avecImages ? await captures.televerser() : [];
    if (!images) return;
    if (sync.say(t, canal, contexte, images)) {
      if (avecImages) captures.vider();
      setContext([]);
      // Ce qui a été tapé pendant l'envoi des images reste.
      if (text() === saisi) {
        setText("");
        setCaret(0);
      }
      setUnsent(false);
      descendre();
    } else setUnsent(autre === undefined && !sync.ready() ? "attente" : "horsLigne");
  };
  createEffect(on(sync.ready, (pret) => pret && unsent() === "attente" && void send(), { defer: true }));
  const onKeyDown = (e: KeyboardEvent) => {
    const c = completion();
    const cmd = commandMenu();
    const names = c ? c.names : cmd?.items.map((i) => i.name);
    if (names) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const n = names.length;
        setPick((p) => (p + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        const name = names[pick()] ?? names[0];
        if (c) choose(name);
        else chooseCommand(name);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setDismissed(true);
        return;
      }
    }
    // Le curseur au bout : ailleurs, les flèches parcourent le texte.
    if ((e.key === "ArrowUp" || e.key === "ArrowDown") && !e.shiftKey && input?.selectionStart === text().length) {
      const r = rappeler(mesMessages(shown(), sync.actor.id), text(), rang(), e.key);
      if (!r) return;
      e.preventDefault();
      setRang(r.rang);
      setText(r.texte);
      setCaret(r.texte.length);
      // Un message rappelé qui commence par « / » n'ouvre pas le menu des commandes.
      setDismissed(true);
      input.setSelectionRange(r.texte.length, r.texte.length);
      return;
    }
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void send();
    }
  };

  return (
    <aside
      class="chat-panel"
      classList={{ collapsed: !props.open }}
      aria-label={tr("Conversation")}
      onDragOver={(e) => composable() && porteDesFichiers(e.dataTransfer) && e.preventDefault()}
      onDrop={(e) => {
        if (!composable() || !porteDesFichiers(e.dataTransfer)) return;
        e.preventDefault();
        void captures.joindre(fichiersDe(e.dataTransfer), avisDossiers(dossiersDe(e.dataTransfer)));
      }}
    >
      <TemoinPartage c={captures} />
      <Show
        when={props.open}
        fallback={
          <>
          <Show when={props.agents.length > 0}>
            <AppelDuMicro projectId={sync.projectId} onOuvrir={props.onToggle} />
          </Show>
          <BarreLecture l={lecture} projectId={sync.projectId} />
          <button class="icon chat-toggle" aria-label={tr("Ouvrir la conversation")} title={tr("Ouvrir la conversation")} onClick={props.onToggle}>
            <Icone nom="fil" taille={20} />
            <Show when={aVoir() > 0}>
              <span class="badge" aria-label={tr("{nombre} à voir", { nombre: aVoir() })}>{aVoir()}</span>
            </Show>
          </button>
          </>
        }
      >
        <header class="chat-head">
          <div class="chat-tabs" role="tablist">
            <button
              role="tab"
              class="tab"
              classList={{ active: current() === FIL }}
              aria-selected={current() === FIL}
              data-channel={FIL}
              onClick={() => setTab(FIL)}
            >
              {tr("Fil")}
              <Show when={unread()[FIL] > 0 && current() !== FIL}>
                <span class="badge" aria-label={trn(unread()[FIL], "{n} non lu", "{n} non lus")}>{unread()[FIL]}</span>
              </Show>
            </button>
            <For each={chat().channels}>
              {(c) => (
                <button
                  role="tab"
                  class="tab"
                  classList={{ active: current() === c.id }}
                  aria-selected={current() === c.id}
                  data-channel={c.id}
                  title={c.name}
                  onClick={() => setTab(c.id)}
                >
                  <span class="tab-dots" aria-hidden="true">
                    <For each={c.members}>{(id) => <span class="dot agent" style={{ background: actorColor(id) }} />}</For>
                  </span>
                  <span class="tab-name">{c.name}</span>
                  <Show when={unread()[c.id] > 0 && current() !== c.id}>
                    <span class="badge" aria-label={trn(unread()[c.id], "{n} non lu", "{n} non lus")}>{unread()[c.id]}</span>
                  </Show>
                </button>
              )}
            </For>
            <button
              class="tab new-channel"
              aria-label={tr("Nouveau canal")}
              aria-expanded={creating()}
              disabled={props.agents.length === 0}
              onClick={() => setCreating((c) => !c)}
            >
              <Icone nom="plus" taille={16} />
              {tr("Canal")}
            </button>
            <Show when={thinking()}>
              <button class="stop-all" aria-label={tr("Tout arrêter")} onClick={() => (sync.stop(), lecture.arreter())}>
                <Icone nom="stop" taille={16} />
                {tr("Tout arrêter")}
              </button>
            </Show>
            <button class="icon replier" aria-label={tr("Replier la conversation")} title={tr("Replier")} onClick={props.onToggle}>
              <Icone nom="replier" />
            </button>
          </div>
          <Show when={creating()}>
            <form class="channel-form" aria-label={tr("Nouveau canal")} onSubmit={createChannel}>
              <fieldset>
                <legend class="small muted">{tr("Agents du canal")}</legend>
                <For each={props.agents}>
                  {(a) => (
                    <label class="channel-agent">
                      <input type="checkbox" checked={picked().includes(a.id)} onChange={() => togglePick(a.id)} />
                      <span class="dot agent" aria-hidden="true" style={{ background: actorColor(a.id) }} />
                      <span>{a.name}</span>
                    </label>
                  )}
                </For>
              </fieldset>
              <input
                class="channel-name"
                aria-label={tr("Nom du canal")}
                placeholder={placeholderName() || tr("Nom (facultatif)")}
                value={chanName()}
                onInput={(e) => setChanName(e.currentTarget.value)}
              />
              <div class="channel-actions">
                <button type="button" class="ghost" onClick={() => setCreating(false)}>{tr("Annuler")}</button>
                <button type="submit" class="primary" disabled={picked().length === 0}>{tr("Créer")}</button>
              </div>
            </form>
          </Show>
          <EnCeMoment projectId={sync.projectId} agents={props.agents} chat={chat()} canal={current()} onCanal={setTab} />
        </header>

        <div class="chat-messages" role="log" aria-label={tr("Messages")} aria-live={remontee.occupe() ? "off" : "polite"} ref={list} onScroll={onScroll}>
          {/* Par id : un morceau reçu change le message sans le recréer, ce qui
              est déplié ou sélectionné le reste. */}
          <Show when={remontee.plus()}>
            <ChargerFil libelle={tr("Messages plus anciens")} r={remontee} onCharger={() => void charger(remontee.versAvant, tous()[0]?.id)} />
          </Show>
          <For each={tous().map((m) => m.id)} fallback={<p class="vide">{tr("Aucun message")}</p>}>
            {(id, i) => (
              <Show when={parId().get(id)}>
                {(m) => (
                  <>
                    <Show when={remontee.trouAvant() === id}>
                      <ChargerFil libelle={tr("La suite de ces messages")} r={remontee} onCharger={() => void charger(remontee.versApres, tous()[i() - 1]?.id)} />
                    </Show>
                    <Show when={jourChange(remontee.trouAvant() === id ? undefined : tous()[i() - 1]?.at, m().at, Date.now())}>
                      {(jour) => <div class="fil-jour etiquette">{jour()}</div>}
                    </Show>
                    <Message m={m()} agents={mentionable()} sync={sync} permissions={permissionsFor(id)} canevas={props.canevas} lecture={lecture} />
                  </>
                )}
              </Show>
            )}
          </For>
          <For each={current() === FIL ? orphans() : []}>{(p) => <PermissionCard permission={p} sync={sync} />}</For>
        </div>

        <footer class="chat-input">
          <Show when={remontee.erreur()}>
            {(t) => (
              <p class="error small fil-refus" role="alert">
                {t()}
                <button class="icon" aria-label={tr("Fermer l'avis")} onClick={remontee.oublier}>
                  <Icone nom="fermer" taille={14} />
                </button>
              </p>
            )}
          </Show>
          <Show when={!enBas()}>
            <button class="small vers-la-fin" onClick={descendre}>
              <Icone nom="descendre" taille={14} />
              {tr("Derniers messages")}
            </button>
          </Show>
          <BarreLecture l={lecture} projectId={sync.projectId} />
          {/* Sur téléphone, c'est au-dessus des vues (ProjectView). */}
          <Show when={!etroite()}>
            <AttentesFlux sync={sync} onVoir={props.onVoirFlux} onVoirApercu={props.onVoirCarte} />
          </Show>
          <For each={etroite() ? [] : props.avis}>
            {(a) => <AvisCard avis={a} onVoir={() => props.onVoirApercu(a)} />}
          </For>
          <Show when={props.archived}>
            <p class="small archived-banner" role="note">{tr("Projet archivé : les agents sont arrêtés et ne se réveillent pas. Tout reste consultable.")}</p>
          </Show>
          <Show
            when={props.agents.length > 0}
            fallback={
              <div class="sans-agent">
                <p class="muted small">{tr("Ce projet n'a pas d'agent.")}</p>
                <div class="sans-agent-choix">
                  <For each={props.harness}>
                    {(h) => (
                      <button disabled={ajout()} onClick={() => ajouter(h.id)}>
                        <Icone nom="plus" taille={16} />
                        {h.name}
                      </button>
                    )}
                  </For>
                </div>
                <button class="link small" onClick={props.onOpenSettings}>{tr("Ajouter un agent dans les réglages du projet")}</button>
                <Show when={echecAjout()}>{(e) => <p class="error small" role="alert">{tr("Agent non ajouté : {raison}", { raison: e() })}</p>}</Show>
              </div>
            }
          >
            <Show when={completion()}>
              {(c) => (
                <ul class="mention-menu" role="listbox" aria-label={tr("Mentions")}>
                  <For each={c().names}>
                    {(n, i) => (
                      <li
                        ref={enVue(() => i() === pick())}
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
            <Show when={commandMenu()}>
              {(c) => (
                <ul class="mention-menu" role="listbox" aria-label={tr("Commandes")}>
                  <For each={c().items}>
                    {(item, i) => (
                      <li
                        ref={enVue(() => i() === pick())}
                        role="option"
                        aria-selected={i() === pick()}
                        classList={{ active: i() === pick() }}
                        onMouseDown={(e) => {
                          e.preventDefault();
                          chooseCommand(item.name);
                        }}
                      >
                        <span class="mono">/{item.name}</span>
                        <span class="command-hint small">{item.hint ? `${item.hint} · ` : ""}{item.description}</span>
                      </li>
                    )}
                  </For>
                </ul>
              )}
            </Show>
            <Show when={context().length > 0}>
              <div class="context-chips pending" aria-label={tr("Contexte à joindre")}>
                <For each={context()}>
                  {(c) => (
                    <span class="context-chip" data-kind={c.kind} title={contextPreview(c.text)}>
                      {c.title}
                      <button
                        class="chip-remove"
                        aria-label={tr("Retirer {titre}", { titre: c.title })}
                        onClick={() => setContext((cur) => cur.filter((x) => x.id !== c.id))}
                      >
                        <Icone nom="fermer" taille={14} />
                      </button>
                    </span>
                  )}
                </For>
              </div>
            </Show>
            <div ref={placeVoix} />
            <ImagesJointes c={captures} envoyer={(t) => void send(t)} />
            <span class="chat-recipients muted small" aria-label={tr("Destinataires")}>
              → {to().map((a) => a.name).join(", ")}
            </span>
            <div class="composeur">
              <textarea
                ref={input}
                class="chat-text"
                aria-label={tr("Message")}
                placeholder={currentChannel() ? tr("Message à tout le canal") : tr("Message, @agent ou /commande")}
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
                onPaste={coller}
              />
              <div class="chat-actions">
                <BoutonsImage c={captures} />
                <Micro
                  projectId={sync.projectId}
                  place={placeVoix}
                  onText={inserer}
                  onSend={() => void send()}
                  onFocus={() => input?.focus()}
                />
                <Conversation sync={sync} canal={current()} place={placeVoix} onReste={reprendre} lecture={lecture} />
                <button
                  class="send primary"
                  aria-label={tr("Envoyer")}
                  title={captures.envoi() ? tr("Envoi…") : tr("Envoyer (Entrée)")}
                  aria-busy={captures.envoi()}
                  disabled={!pretAPartir()}
                  onClick={() => void send()}
                >
                  <Icone nom="envoyer" />
                </button>
              </div>
            </div>
            <Show when={unsent() === "horsLigne"}><p class="error small">{tr("Hors ligne : message non envoyé.")}</p></Show>
            <Show when={unsent() === "attente"}><p class="muted small" role="status">{tr("Le projet s'ouvre : ton message part dans un instant.")}</p></Show>
          </Show>
        </footer>
      </Show>
    </aside>
  );
}
