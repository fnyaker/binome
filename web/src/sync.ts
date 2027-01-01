// Synchronisation temps réel d'un projet avec le moteur.
//
// Le navigateur garde sa propre copie Loro du projet. Chaque modification
// locale est validée (`commit`) puis envoyée ; chaque mise à jour reçue est
// importée. Le protocole est décrit dans `crates/binome-core/src/protocol.rs`.

import { LoroDoc, VersionVector, decodeImportBlobMeta } from "loro-crdt";
import { createSignal } from "solid-js";
import { createStore, reconcile } from "solid-js/store";

import { Annulation, type Dehors } from "./annulation";
import { Actor, joindreEcrits, surNom, wsUrl } from "./api";
import type { ChoixAvis, Execution } from "./apercu";
import type { VersionMontree } from "./montrees";
import type { EvenementCode } from "./code";
import type { MessageConnaissances } from "./connaissances";
import type { MessageDocument, MontrerFichier } from "./fichier";
import type { MessageTravail, Travail } from "./image";
import { ChatClientMsg, ChatServerMsg, ChatState, ContextItem, Facon, ImageRef, ReglagesDuFil, applyChat, emptyChat } from "./chat";
import { type MessageFlux, type Recit, enCours, recevoir } from "./flux/recits";
import { messageNotifier } from "./notifier";
import type { EtatBackend } from "./backend";
import type { EtatRust } from "./rust";
import { ProjectJSON, emptyProject, removeElement } from "./schema";
import { tr } from "./langues/langue";

const TAG_UPDATE = 1;
const TAG_SNAPSHOT = 2;

export type Status = "connecting" | "online" | "offline" | "closed";

export interface Peer {
  actor: Actor;
  state: PresenceState | null;
}

/** Ce que chaque acteur partage de son activité. */
export interface PresenceState {
  canvas?: string;
  x?: number;
  y?: number;
  selected?: string | null;
  document?: string | null;
}

type ServerMsg =
  | { type: "welcome"; peers: Peer[]; readOnly?: boolean }
  | { type: "presence"; peer: Peer }
  | { type: "leave"; actorId: string }
  | { type: "error"; message: string }
  /** Une mise à jour de cette page est arrivée. */
  | { type: "recu" }
  | { type: "closed"; reason: string }
  | ({ type: "bus" } & MessageBus)
  | { type: "fichiers"; changements: FichiersCarte[] }
  /** Un tour compté, un budget ou une limite changés : les coûts sont à relire. */
  | { type: "costs" }
  /** Où en est le module Rust d'une carte (docs/rust.md). */
  | { type: "rust"; carte: string; etat: EtatRust }
  /** Où en est le back-end d'une carte (docs/back-end.md) ; `null` : elle n'en a plus. */
  | { type: "backend"; carte: string; etat: EtatBackend | null }
  | { type: "recettes"; executions: Execution[] }
  | { type: "montrees"; versions: VersionMontree[] }
  | ({ type: "flux" } & MessageFlux)
  | ({ type: "ecriture" } & Ecriture)
  | EvenementCode
  | MontrerFichier
  | MessageDocument
  | MessageConnaissances
  | MessageTravail
  /** Une méthode a changé : l'état est à relire (docs/methodes.md § 7). */
  | { type: "methodes" }
  | ChatServerMsg;

type Version = { peer: `${number}`; counter: number };

/** Les versions du document autour d'une écriture : de quoi l'annuler. */
export interface Versions {
  avant: Version[];
  apres: Version[];
}

/** Ce qu'un agent vient d'écrire dans le document, déjà arrivé ici. */
export interface Ecriture extends Versions {
  actor: Actor;
  summary: string;
}

/** Les fichiers d'une carte qui ont changé sur le disque (docs/cartes.md § 14). */
export interface FichiersCarte {
  carte: string;
  chemins: { chemin: string; existe: boolean }[];
}

/** Un événement du bus des cartes et les cartes qui le reçoivent
 * (docs/cartes.md § 12) : le moteur a déjà fait le routage. */
export interface MessageBus {
  evenement: { sujet: string; horodatage: number } & Record<string, unknown>;
  cartes: string[];
}

export class ProjectSync {
  readonly doc = new LoroDoc();
  readonly undo: Annulation;
  readonly state: ProjectJSON;
  readonly status: () => Status;
  readonly ready: () => boolean;
  readonly peers: () => Record<string, Peer>;
  /** Raison donnée par le moteur quand il ferme le projet (supprimé…). */
  readonly closedReason: () => string | null;
  /** Projet plus récent que ce Binome : rien ne s'y écrit (docs/sauvegardes.md). */
  readonly readOnly: () => boolean;
  /** Les recettes lancées, telles que le moteur les annonce (docs/apercu.md). */
  readonly executions: () => Execution[];
  /** Les versions montrées par les agents, la plus récente d'abord (docs/apercu.md § 6). */
  readonly montrees: () => VersionMontree[];
  /** Les exécutions des flux, la plus récente d'abord (docs/flux.md). */
  readonly flux: () => Recit[];
  /** Conversation avec les agents : messages, états des agents, autorisations. */
  readonly chat: () => ChatState;

  private setState: (v: any) => void;
  private setStatus: (s: Status) => void;
  private setReadOnly: (r: boolean) => void;
  private setReady: (r: boolean) => void;
  private setPeers: (f: (p: Record<string, Peer>) => Record<string, Peer>) => void;
  private setClosedReason: (r: string) => void;
  private setExecutions: (e: Execution[]) => void;
  private setMontrees: (v: VersionMontree[]) => void;
  private setFlux: (f: (l: Recit[]) => Recit[]) => void;
  private setChat: (f: (c: ChatState) => ChatState) => void;

  private ws: WebSocket | null = null;
  private closed = false;
  private retry = 500;
  private unsentOffline = false;
  /** Les mises à jour envoyées que le moteur n'a pas dit avoir reçues. */
  private enRoute = 0;
  private presenceTimer: number | undefined;
  private abonnesBus = new Set<(m: MessageBus) => void>();
  private abonnesFichiers = new Set<(changements: FichiersCarte[]) => void>();
  private abonnesRust = new Set<(carte: string, etat: EtatRust) => void>();
  private abonnesBackend = new Set<(carte: string, etat: EtatBackend | null) => void>();
  private abonnesCouts = new Set<() => void>();
  private abonnesCode = new Set<(e: EvenementCode) => void>();
  private abonnesDocuments = new Set<(m: MessageDocument) => void>();
  private abonnesConnaissances = new Set<(m: MessageConnaissances) => void>();
  private abonnesMethodes = new Set<() => void>();
  private abonnesTravaux = new Set<(t: Travail) => void>();
  private abonnesMontrer = new Set<(m: MontrerFichier) => void>();
  private abonnesEcritures = new Set<(e: Ecriture) => void>();
  /** Annoncées depuis cette connexion ? */
  private recettesRecues?: boolean;
  private abonnesRecettes = new Set<(executions: Execution[]) => void>();
  private abonnesFlux = new Set<() => void>();
  private pendingPresence: PresenceState | null = null;
  readonly actor: Actor;
  private readonly arreterNom: () => void;
  private readonly arreterEcrits: () => void;

  constructor(
    readonly projectId: string,
    actor: Actor,
    /** Le billet d'un essai : le moteur agit alors au nom de l'agent. */
    private readonly essai?: string,
  ) {
    // La personne peut changer de nom : ce qui le montre suit.
    const [qui, setQui] = createStore<Actor>({ ...actor });
    this.actor = qui;
    this.arreterNom = surNom((name) => {
      if (this.essai) return;
      setQui({ name });
      if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify({ type: "hello", actor: this.actor }));
    });
    // Coupée, la page n'enverra rien : le moteur n'a rien à attendre.
    this.arreterEcrits = joindreEcrits(() => {
      const n = this.doc.oplogVersion().get(this.doc.peerIdStr);
      return n && this.ws?.readyState === WebSocket.OPEN ? `${this.projectId} ${this.doc.peerIdStr} ${n}` : "";
    });
    const [state, setState] = createStore<ProjectJSON>(emptyProject());
    this.state = state;
    this.setState = setState;
    // Stryker disable next-line StringLiteral: connect() fixe aussitôt l'état.
    [this.status, this.setStatus] = createSignal<Status>("connecting");
    [this.readOnly, this.setReadOnly] = createSignal(false);
    [this.ready, this.setReady] = createSignal(false);
    [this.peers, this.setPeers] = createSignal<Record<string, Peer>>({});
    [this.closedReason, this.setClosedReason] = createSignal<string | null>(null);

    [this.executions, this.setExecutions] = createSignal<Execution[]>([]);
    [this.montrees, this.setMontrees] = createSignal<VersionMontree[]>([]);
    [this.flux, this.setFlux] = createSignal<Recit[]>([]);
    [this.chat, this.setChat] = createSignal<ChatState>(emptyChat());

    this.undo = new Annulation(this.doc);
    this.doc.subscribe(() => this.refresh());
    this.doc.subscribeLocalUpdates((bytes) => {
      if (this.ws?.readyState === WebSocket.OPEN) this.envoyer(bytes);
      else this.unsentOffline = true;
    });
    this.connect();
  }

  /** Modifie le projet. Toute écriture passe par ici pour être validée et
   * envoyée. `message` la dit au journal ; les écritures rapprochées d'une même
   * `suite` (la frappe d'un texte) font une seule étape à annuler. */
  edit(fn: (doc: LoroDoc) => void, message?: string, suite?: string) {
    if (this.readOnly()) return;
    this.undo.geste(() => {
      fn(this.doc);
      this.doc.commit(message ? { message } : undefined);
    }, suite);
  }

  /** Ces éléments, posés par le moteur à la demande de l'humain, s'annulent
   * comme ses autres gestes. Attend qu'ils soient arrivés. `entre` : les versions
   * autour de tout ce qu'il a écrit avec eux ; `dehors` : ce qui n'est pas dans
   * le document. */
  async pose(ids: string[], entre: Partial<Versions> = {}, dehors?: Dehors) {
    const { avant, apres = [] } = entre;
    const la = () =>
      ids.every((id) => this.state.elements[id]) &&
      apres.every((v) => (this.doc.oplogVersion().get(v.peer) ?? 0) > v.counter);
    if (!la())
      await new Promise<void>((ok) => {
        const fin = this.doc.subscribe(() => {
          if (!la()) return;
          // Stryker disable next-line CallExpression: resté abonné, il rappellerait `ok` pour rien.
          fin();
          ok();
        });
      });
    this.undo.noter(() => {
      if (avant) return this.doc.applyDiff(this.doc.diff(apres, avant));
      for (const id of ids) if (this.doc.getMap("elements").get(id)) removeElement(this.doc, id);
    }, dehors);
  }

  /** Les éléments que ces écritures ont touchés. */
  touches(ecritures: Ecriture[]): string[] {
    const ids = new Set<string>();
    for (const e of ecritures) {
      for (const [conteneur, diff] of this.doc.diff(e.avant, e.apres)) {
        const chemin = this.doc.getPathToContainer(conteneur);
        if (chemin?.[0] !== "elements") continue;
        if (chemin.length > 1) ids.add(String(chemin[1]));
        else for (const id of Object.keys((diff as { updated: object }).updated)) ids.add(id);
      }
    }
    return [...ids];
  }

  /** Annule ce que des agents ont écrit, la plus récente d'abord ; Ctrl+Z le remet. */
  annulerEcritures(ecritures: Ecriture[]) {
    // Celles qui se suivent s'annulent d'un bloc : un élément déplacé puis
    // supprimé, recréé à part, ne retrouverait pas sa place.
    const blocs: Versions[] = [];
    for (const { avant, apres } of ecritures) {
      const dernier = blocs.at(-1);
      if (dernier && JSON.stringify(dernier.apres) === JSON.stringify(avant)) dernier.apres = apres;
      else blocs.push({ avant, apres });
    }
    this.edit((d) => {
      for (const b of blocs.reverse()) d.applyDiff(d.diff(b.apres, b.avant));
    }, tr("écriture d'un agent annulée"));
  }

  /** Reçoit ce que les agents écrivent ; rend de quoi se désabonner. */
  surEcritures(f: (e: Ecriture) => void): () => void {
    this.abonnesEcritures.add(f);
    return () => this.abonnesEcritures.delete(f);
  }

  /** Reçoit les événements du bus des cartes ; rend de quoi se désabonner. */
  surBus(f: (m: MessageBus) => void): () => void {
    this.abonnesBus.add(f);
    return () => this.abonnesBus.delete(f);
  }

  /** Reçoit l'état des recettes à chaque changement ; rend de quoi se désabonner. */
  surRecettes(f: (executions: Execution[]) => void): () => void {
    this.abonnesRecettes.add(f);
    return () => this.abonnesRecettes.delete(f);
  }

  /** Reçoit ce qui change dans le code, les versions et Git (docs/code.md § 5) ; rend de quoi se désabonner. */
  surCode(f: (e: EvenementCode) => void): () => void {
    this.abonnesCode.add(f);
    return () => this.abonnesCode.delete(f);
  }

  /** Reçoit l'avancement des documents de bureau (docs/fichier.md § 6) ; rend de quoi se désabonner. */
  surDocument(f: (m: MessageDocument) => void): () => void {
    this.abonnesDocuments.add(f);
    return () => this.abonnesDocuments.delete(f);
  }

  /** Reçoit l'état de l'index et de la mémoire (docs/connaissances.md § 7) ; rend de quoi se désabonner. */
  surConnaissances(f: (m: MessageConnaissances) => void): () => void {
    this.abonnesConnaissances.add(f);
    return () => this.abonnesConnaissances.delete(f);
  }

  /** Prévient quand les méthodes sont à relire (docs/methodes.md § 7) ; rend de quoi se désabonner. */
  surMethodes(f: () => void): () => void {
    this.abonnesMethodes.add(f);
    return () => this.abonnesMethodes.delete(f);
  }

  /** Reçoit chaque étape des travaux d'images (docs/images.md § 5) ; rend de quoi se désabonner. */
  surTravail(f: (t: Travail) => void): () => void {
    this.abonnesTravaux.add(f);
    return () => this.abonnesTravaux.delete(f);
  }

  /** Reçoit les fichiers que des agents montrent (docs/fichier.md § 4) ; rend de quoi se désabonner. */
  surMontrer(f: (m: MontrerFichier) => void): () => void {
    this.abonnesMontrer.add(f);
    return () => this.abonnesMontrer.delete(f);
  }

  /** Prévient quand les coûts sont à relire (docs/couts.md) ; rend de quoi se désabonner. */
  surCouts(f: () => void): () => void {
    this.abonnesCouts.add(f);
    return () => this.abonnesCouts.delete(f);
  }

  /** Attend la fin de cette exécution d'un flux, annoncée par le moteur. */
  finDuFlux(id: string): Promise<void> {
    return new Promise((ok) => {
      const voir = () => {
        const r = this.flux().find((e) => e.id === id);
        if (!r || enCours(r)) return;
        this.abonnesFlux.delete(voir);
        ok();
      };
      this.abonnesFlux.add(voir);
      voir();
    });
  }

  /** Reçoit les fichiers changés sur le disque ; rend de quoi se désabonner. */
  surFichiers(f: (changements: FichiersCarte[]) => void): () => void {
    this.abonnesFichiers.add(f);
    return () => this.abonnesFichiers.delete(f);
  }

  /** Reçoit l'état des modules Rust des cartes ; rend de quoi se désabonner. */
  surRust(f: (carte: string, etat: EtatRust) => void): () => void {
    this.abonnesRust.add(f);
    return () => this.abonnesRust.delete(f);
  }

  /** Reçoit l'état des back-ends des cartes ; rend de quoi se désabonner. */
  surBackend(f: (carte: string, etat: EtatBackend | null) => void): () => void {
    this.abonnesBackend.add(f);
    return () => this.abonnesBackend.delete(f);
  }

  /** Partage la présence (limité à ~20 envois par seconde). */
  presence(state: PresenceState) {
    this.pendingPresence = { ...(this.pendingPresence ?? {}), ...state };
    if (this.presenceTimer !== undefined) return;
    this.presenceTimer = window.setTimeout(() => {
      this.presenceTimer = undefined;
      this.sendPresence();
    }, 50);
  }

  /** Écrit dans un canal (`"fil"` ou id), avec du contexte et des images (déjà envoyées) facultatifs. Renvoie `false` (rien n'est envoyé) si la connexion est coupée. */
  say(text: string, channel: string, context?: ContextItem[], images?: ImageRef[], facon?: Facon): boolean {
    return this.sendChat({
      type: "say",
      channel,
      text,
      ...(context?.length ? { context } : {}),
      ...(images?.length ? { images } : {}),
      ...(facon?.corriger ? { now: true } : {}),
      ...(facon?.plan ? { plan: true } : {}),
    });
  }

  /** Repart de ce message dans un nouveau fil, avec ce qui s'est dit avant. */
  fork(message: string): boolean {
    return this.sendChat({ type: "fork", message });
  }

  /** Ouvre un fil où travaillent ces agents (ids). Le nom est facultatif. */
  openChannel(members: string[], name = "", settings: ReglagesDuFil = {}): boolean {
    return this.sendChat({
      type: "openChannel",
      members,
      ...(name ? { name } : {}),
      ...(Object.keys(settings).length > 0 ? { settings } : {}),
    });
  }

  /** Range un fil (ce qui y travaille s'arrête), ou le rouvre. */
  closeChannel(channel: string, closed: boolean): boolean {
    return this.sendChat({ type: "closeChannel", channel, closed });
  }

  /** Arrête un agent, ou tous si `agentId` est absent ; dans un fil, ou dans
   * tous si `thread` est absent. */
  stop(agentId?: string, thread?: string): boolean {
    // Absents, JSON les omet.
    return this.sendChat({ type: "stop", agentId, thread });
  }

  /** Bouton « Notifier l'agent » : `""` l'agent par défaut, un id, ou `"tous"`. */
  notify(cible: string): boolean {
    return this.sendChat(messageNotifier(cible));
  }

  /** Donne l'avis de l'humain sur un aperçu : le moteur l'écrit dans le fil,
   * pour l'agent concerné (docs/apercu.md § 5). `variante` : celle qu'il garde ; `bug` :
   * les tests l'ont laissé passer. */
  avis(recette: string, choix: ChoixAvis, texte = "", images: ImageRef[] = [], variante: string | null = null, bug = false): boolean {
    return this.sendChat({ type: "avis", recette, choix, texte, images, variante, bug });
  }

  /** Répond à une demande d'autorisation (`null` : refuser). */
  permit(requestId: string, optionId: string | null): boolean {
    return this.sendChat({ type: "permit", requestId, optionId });
  }

  private sendChat(msg: ChatClientMsg): boolean {
    if (this.ws?.readyState !== WebSocket.OPEN || this.readOnly()) return false;
    this.ws.send(JSON.stringify(msg));
    return true;
  }

  private sendPresence() {
    if (this.ws?.readyState === WebSocket.OPEN && this.pendingPresence) {
      this.ws.send(JSON.stringify({ type: "presence", state: this.pendingPresence }));
    }
  }

  close() {
    this.closed = true;
    this.arreterNom();
    this.arreterEcrits();
    this.ws?.close();
  }

  private envoyer(maj: Uint8Array) {
    this.enRoute++;
    this.ws!.send(frame(TAG_UPDATE, maj));
  }

  private refresh() {
    this.setState(reconcile(this.doc.toJSON() as ProjectJSON));
  }

  private connect() {
    if (this.closed) return;
    this.setStatus("connecting");
    const ws = new WebSocket(wsUrl(this.projectId) + (this.essai ? `&essai=${this.essai}` : ""));
    ws.binaryType = "arraybuffer";
    this.ws = ws;

    ws.onopen = () => {
      ws.send(JSON.stringify({ type: "hello", actor: this.actor }));
    };
    ws.onmessage = (ev) => {
      if (typeof ev.data === "string") this.onControl(JSON.parse(ev.data) as ServerMsg);
      else this.onFrame(new Uint8Array(ev.data as ArrayBuffer));
    };
    ws.onclose = () => {
      this.ws = null;
      // Parties avec la liaison, peut-être : sans elles, le moteur mettrait de
      // côté tout ce que cette page écrit ensuite.
      if (this.enRoute) this.unsentOffline = true;
      this.enRoute = 0;
      this.setPeers(() => ({}));
      if (this.closed) return;
      this.setStatus("offline");
      window.setTimeout(() => this.connect(), this.retry);
      this.retry = Math.min(this.retry * 2, 5000);
    };
  }

  private onFrame(bytes: Uint8Array) {
    const body = bytes.subarray(1);
    if (bytes[0] === TAG_UPDATE) {
      this.doc.import(body);
    } else if (bytes[0] === TAG_SNAPSHOT) {
      this.doc.import(body);
      // Faites hors ligne ou perdues en route : on envoie ce que le serveur n'a pas.
      if (this.unsentOffline && this.ws) {
        // Stryker disable next-line BooleanLiteral: la somme de contrôle ne change pas le résultat.
        const serverVV: VersionVector = decodeImportBlobMeta(body, false).partialEndVersionVector;
        this.unsentOffline = false;
        if (this.doc.oplogVersion().compare(serverVV) !== 0) this.envoyer(this.doc.export({ mode: "update", from: serverVV }));
      }
      // Le moteur n'annonce rien avant l'instantané quand rien n'a été lancé :
      // ce qu'on savait d'avant la coupure ne vaut plus.
      if (!this.recettesRecues) this.setExecutions([]);
      this.retry = 500;
      this.setReady(true);
      this.setStatus("online");
      // Ce qui a changé pendant une coupure n'a pas été annoncé.
      this.annoncerCode({ type: "code", fichiers: null, versions: true, git: true, propositions: true });
      this.annoncerCouts();
      this.sendPresence();
    }
  }

  private annoncerCouts() {
    for (const f of this.abonnesCouts) f();
  }

  private annoncerCode(e: EvenementCode) {
    for (const f of this.abonnesCode) f(e);
  }

  private onControl(msg: ServerMsg) {
    switch (msg.type) {
      case "welcome":
        this.setReadOnly(!!msg.readOnly);
        this.recettesRecues = false;
        this.setPeers(() => Object.fromEntries(msg.peers.map((p) => [p.actor.id, p])));
        break;
      case "presence":
        if (msg.peer.actor.id !== this.actor.id) {
          this.setPeers((p) => ({ ...p, [msg.peer.actor.id]: msg.peer }));
        }
        break;
      case "leave":
        this.setPeers((p) => {
          const { [msg.actorId]: _, ...rest } = p;
          return rest;
        });
        break;
      case "recu":
        this.enRoute--;
        break;
      case "error":
        console.error("Binome :", msg.message);
        break;
      case "bus":
        for (const f of this.abonnesBus) f({ evenement: msg.evenement, cartes: msg.cartes });
        break;
      case "fichiers":
        for (const f of this.abonnesFichiers) f(msg.changements);
        break;
      case "backend":
        for (const f of this.abonnesBackend) f(msg.carte, msg.etat);
        break;
      case "rust":
        for (const f of this.abonnesRust) f(msg.carte, msg.etat);
        break;
      case "ecriture":
        for (const f of this.abonnesEcritures) f(msg);
        break;
      case "code":
        this.annoncerCode(msg);
        break;
      case "document":
        for (const f of this.abonnesDocuments) f(msg);
        break;
      case "connaissances":
        for (const f of this.abonnesConnaissances) f(msg);
        break;
      case "methodes":
        for (const f of this.abonnesMethodes) f();
        break;
      case "imageTravail":
        for (const f of this.abonnesTravaux) f(msg.travail);
        break;
      case "montrerFichier":
        for (const f of this.abonnesMontrer) f(msg);
        break;
      case "costs":
        this.annoncerCouts();
        break;
      case "recettes":
        this.recettesRecues = true;
        this.setExecutions(msg.executions);
        for (const f of this.abonnesRecettes) f(msg.executions);
        break;
      case "montrees":
        this.setMontrees(msg.versions);
        break;
      case "flux":
        this.setFlux((l) => recevoir(l, msg));
        for (const f of [...this.abonnesFlux]) f();
        break;
      case "closed":
        this.setClosedReason(msg.reason);
        this.close();
        this.setStatus("closed");
        break;
      default:
        this.setChat((c) => applyChat(c, msg));
    }
  }
}

/** Trame binaire : un octet d'étiquette suivi de la charge Loro. */
export function frame(tag: number, body: Uint8Array): Uint8Array {
  const out = new Uint8Array(body.length + 1);
  out[0] = tag;
  out.set(body, 1);
  return out;
}
