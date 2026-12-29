// Les fils du projet (docs/fils.md) : leur liste, dans la barre latérale et
// sous le nom du fil affiché, celui qu'on regarde, et la fenêtre d'un nouveau.

import { For, Show, createEffect, createMemo, createSignal, on } from "solid-js";

import "../fils.css";

import type { Discovery, ProjectAgent, Role } from "../api";
import { actorColor } from "../api";
import { type Channel, FIL, type ReglagesDuFil, dejaLus, defaultChannelName, unreadCounts } from "../chat";
import { type EtatFil, PRINCIPAL, etatDes, nonLusEnTout, nouveauDe, quoiDansLeFil, ranger } from "../fils";
import { pageVisible } from "../onglet";
import { optionOf } from "../settings";
import type { ProjectSync } from "../sync";
import { Choix } from "./Champs";
import Icone from "./Icone";
import Ligne, { Groupe } from "./Ligne";
import Modal from "./Modal";
import { tr, trn } from "../langues/langue";

/** Le fil qu'on regarde, et ce qui n'est pas lu dans les autres. */
export function creerFils(sync: ProjectSync, visible: () => boolean) {
  const chat = () => sync.chat();
  const channels = createMemo(() => chat().channels);
  const [choisi, choisir] = createSignal(FIL);
  const fil = createMemo<Channel | undefined>(() => channels().find((c) => c.id === choisi()));
  // Un fil qui disparaît ramène au principal.
  const courant = createMemo(() => fil()?.id ?? FIL);

  // Combien de messages déjà montrés par fil, tenu dans cet onglet.
  const [vus, setVus] = createSignal<Record<string, number>>({});
  const total = (id: string) => dejaLus(chat().messages, id);
  // Mémo : `chat()` change à chaque message, l'historique ne se charge qu'une fois.
  const charge = createMemo(() => chat().loaded);
  createEffect(
    on(charge, (c) => c && setVus(Object.fromEntries([FIL, ...channels().map((x) => x.id)].map((id) => [id, total(id)])))),
  );
  createEffect(() => {
    const id = courant();
    const n = visible() && pageVisible() && charge() ? total(id) : -1;
    if (n >= 0) setVus((v) => (v[id] === n ? v : { ...v, [id]: n }));
  });
  const nonLus = createMemo(() => unreadCounts(chat().messages, vus(), sync.actor.id));
  const enTout = createMemo(() => nonLusEnTout(channels(), nonLus()));

  // Dès que le moteur annonce le fil demandé, on y va.
  const [connus, setConnus] = createSignal<ReadonlySet<string> | null>(null);
  createEffect(() => {
    const avant = connus();
    const neuf = avant && nouveauDe(channels(), avant, sync.actor.id);
    if (!neuf) return;
    setConnus(null);
    choisir(neuf.id);
  });
  /** `false` : la connexion est coupée, rien n'est parti. */
  const ouvrir = (membres: string[], nom: string, reglages: ReglagesDuFil): boolean => {
    setConnus(new Set(channels().map((c) => c.id)));
    return sync.openChannel(membres, nom, reglages);
  };
  /** Repart de ce message dans un nouveau fil ; `false` : hors ligne. */
  const repartir = (message: string): boolean => {
    setConnus(new Set(channels().map((c) => c.id)));
    return sync.fork(message);
  };
  const rangs = createMemo(() => ranger(channels()));
  return { courant, fil, choisir, nonLus, enTout, ouvrir, repartir, rangs };
}
export type Fils = ReturnType<typeof creerFils>;

const MOTS: Record<EtatFil, string> = { accord: tr("Attend ton accord"), travaille: tr("Au travail"), panne: tr("Arrêté sur une erreur"), repos: "" };

function Marque(props: { etat: EtatFil }) {
  return (
    <Show when={props.etat !== "repos"}>
      <span class="fil-marque" classList={{ battement: props.etat === "travaille" }} data-etat={props.etat} role="img" aria-label={MOTS[props.etat]} title={MOTS[props.etat]} />
    </Show>
  );
}

/** Tous les fils : les ouverts en arbre, puis ceux des flux, puis les fermés. */
export function ListeFils(props: { fils: Fils; sync: ProjectSync; agents: ProjectAgent[]; onChoisir?: () => void }) {
  const chat = () => props.sync.chat();
  const Rang = (p: { id: string; nom: string; membres: string[]; rang?: number }) => {
    const etat = () => etatDes(chat(), [p.id]);
    const quoi = () => quoiDansLeFil(props.agents, chat(), p.id);
    const nonLus = () => props.fils.nonLus()[p.id] ?? 0;
    const actif = () => props.fils.courant() === p.id;
    return (
      <li style={{ "--rang": Math.min(p.rang ?? 0, 4) }}>
        <button
          class="link fil-rang"
          classList={{ active: actif() }}
          aria-current={actif() ? "true" : undefined}
          data-channel={p.id}
          title={p.nom}
          onClick={() => {
            props.fils.choisir(p.id);
            props.onChoisir?.();
          }}
        >
          <Show when={p.membres.length > 0}>
            <span class="fil-membres" aria-hidden="true">
              <For each={p.membres.slice(0, 3)}>{(id) => <span class="dot agent" style={{ background: actorColor(id) }} />}</For>
            </span>
          </Show>
          <span class="fil-texte">
            <span class="fil-nom">{p.nom}</span>
            <Show when={quoi()}>{(q) => <span class="fil-quoi">{q()}</span>}</Show>
          </span>
          <Marque etat={etat()} />
          <Show when={nonLus() > 0 && !actif()}>
            <span class="badge" aria-label={trn(nonLus(), "{n} non lu", "{n} non lus")}>{nonLus()}</span>
          </Show>
        </button>
      </li>
    );
  };
  // Par id : un état qui change ne recrée pas les lignes.
  const parId = createMemo(() => new Map(chat().channels.map((c) => [c.id, c])));
  const rang = createMemo(() => new Map(props.fils.rangs().ouverts.map((o) => [o.fil.id, o.rang])));
  const Rangs = (p: { ids: string[] }) => (
    <For each={p.ids}>
      {(id) => <Show when={parId().get(id)}>{(c) => <Rang id={id} nom={c().name} membres={c().members} rang={rang().get(id)} />}</Show>}
    </For>
  );
  const Replies = (p: { nom: string; ids: string[] }) => (
    <Show when={p.ids.length > 0}>
      <li>
        <details class="fils-replies" open={p.ids.includes(props.fils.courant())}>
          <summary>
            <Icone nom="chevron" taille={14} />
            {p.nom} ({p.ids.length})
            <Marque etat={etatDes(chat(), p.ids)} />
          </summary>
          <ul>
            <Rangs ids={p.ids} />
          </ul>
        </details>
      </li>
    </Show>
  );
  return (
    <ul class="fils">
      <Rang id={FIL} nom={PRINCIPAL()} membres={[]} />
      <Rangs ids={props.fils.rangs().ouverts.map((o) => o.fil.id)} />
      <Replies nom={tr("Flux et tournois")} ids={props.fils.rangs().autres.map((c) => c.id)} />
      <Replies nom={tr("Fermés")} ids={props.fils.rangs().fermes.map((c) => c.id)} />
    </ul>
  );
}

const COMME = "";

/** Ouvre un fil : qui y travaille, et ce que ses agents y ont de particulier. */
export function NouveauFil(props: {
  fils: Fils;
  agents: ProjectAgent[];
  roles: Role[];
  harness: Discovery["harnesses"];
  onOuvert: () => void;
  onFermer: () => void;
}) {
  // Un agent de passage n'a de travail que celui de son flux.
  const agents = () => props.agents.filter((a) => !a.spawnedBy);
  const [membres, setMembres] = createSignal<string[]>(agents().slice(0, 1).map((a) => a.id));
  const [nom, setNom] = createSignal("");
  const [role, setRole] = createSignal(COMME);
  const [effort, setEffort] = createSignal(COMME);
  const [dossier, setDossier] = createSignal(COMME);
  const [coupe, setCoupe] = createSignal(false);
  const choisis = () => agents().filter((a) => membres().includes(a.id));
  const basculer = (id: string) => setMembres((m) => (m.includes(id) ? m.filter((x) => x !== id) : [...m, id]));
  /** Les efforts que tous les agents choisis connaissent. */
  const efforts = createMemo(() => {
    const [premier, ...autres] = choisis().map((a) => {
      const h = props.harness.find((x) => x.id === a.harness);
      return (h && optionOf(h, "thought_level")?.values) ?? [];
    });
    return (premier ?? []).filter((v) => autres.every((l) => l.some((x) => x.value === v.value)));
  });
  const ouvrir = (e: Event) => {
    e.preventDefault();
    const reglages: ReglagesDuFil = {
      ...(role() && { role: role() }),
      ...(efforts().some((v) => v.value === effort()) && { effort: effort() }),
      ...(dossier() && { copy: dossier() === "copie" }),
    };
    const parti = props.fils.ouvrir(choisis().map((a) => a.id), nom().trim(), reglages);
    setCoupe(!parti);
    if (!parti) return;
    props.onFermer();
    props.onOuvert();
  };
  const id = "nouveau-fil";
  return (
    <Modal
      title={tr("Nouveau fil")}
      onClose={props.onFermer}
      pied={
        <>
          <Show when={coupe()}>
            <p class="pied-etat error small" role="alert">{tr("Hors ligne : le fil n'est pas ouvert.")}</p>
          </Show>
          <button onClick={props.onFermer}>{tr("Annuler")}</button>
          <button class="primary" type="submit" form={id} disabled={choisis().length === 0}>{tr("Ouvrir le fil")}</button>
        </>
      }
    >
      <form id={id} class="nouveau-fil" onSubmit={ouvrir}>
        <Groupe titre={tr("Agents")} aide={tr("Chacun y a son contexte à lui. Il peut travailler ailleurs en même temps.")}>
          <div class="nouveau-fil-agents">
            <For each={agents()}>
              {(a) => (
                <label class="channel-agent">
                  <input type="checkbox" checked={membres().includes(a.id)} onChange={() => basculer(a.id)} />
                  <span class="dot agent" aria-hidden="true" style={{ background: actorColor(a.id) }} />
                  <span>{a.name}</span>
                </label>
              )}
            </For>
          </div>
        </Groupe>
        <Groupe titre={tr("Dans ce fil")}>
          <Ligne nom={tr("Nom du fil")}>
            {(l) => (
              <input {...l} autofocus value={nom()} placeholder={defaultChannelName(choisis().map((a) => a.name)) || tr("Nom")} onInput={(e) => setNom(e.currentTarget.value)} />
            )}
          </Ligne>
          <Show when={props.roles.length > 0}>
            <Ligne nom={tr("Rôle")}>
              {(l) => (
                <Choix {...l} valeur={role()} options={[{ valeur: COMME, libelle: tr("Celui de l'agent") }, ...props.roles.map((r) => ({ valeur: r.id, libelle: r.name }))]} onChange={setRole} />
              )}
            </Ligne>
          </Show>
          <Show when={efforts().length > 0}>
            <Ligne nom={tr("Effort")}>
              {(l) => (
                <Choix
                  {...l}
                  valeur={efforts().some((v) => v.value === effort()) ? effort() : COMME}
                  options={[{ valeur: COMME, libelle: tr("Celui de l'agent") }, ...efforts().map((v) => ({ valeur: v.value, libelle: v.name }))]}
                  onChange={setEffort}
                />
              )}
            </Ligne>
          </Show>
          <Ligne nom={tr("Dossier de travail")}>
            {(l) => (
              <Choix
                {...l}
                valeur={dossier()}
                options={[
                  { valeur: COMME, libelle: tr("Celui de l'agent") },
                  { valeur: "fil", libelle: tr("Réuni au projet à chaque étape") },
                  { valeur: "copie", libelle: tr("Une copie à relire") },
                ]}
                onChange={setDossier}
              />
            )}
          </Ligne>
        </Groupe>
      </form>
    </Modal>
  );
}

/** Ce que dit un fil fermé, au-dessus de la saisie. */
export function FilFerme(props: { sync: ProjectSync; fil: Channel }) {
  return (
    <p class="small archived-banner fil-ferme" role="note">
      {tr("Fil fermé. Y écrire le rouvre.")}
      <button class="link small" onClick={() => props.sync.closeChannel(props.fil.id, false)}>{tr("Rouvrir")}</button>
    </p>
  );
}

/** Ce qu'un fil a de particulier, sous son nom : d'où il vient, ses réglages. */
export function particularites(fil: Channel, channels: Channel[], agents: ProjectAgent[], roles: Role[]): string {
  const par = agents.find((a) => a.id === fil.createdBy && fil.parent)?.name;
  const dou = channels.find((c) => c.id === fil.parent)?.name;
  const r = fil.settings ?? {};
  return [
    par && (dou ? tr("Ouvert par {par} dans « {dou} »", { par, dou }) : tr("Ouvert par {par}", { par })),
    r.role && (roles.find((x) => x.id === r.role)?.name ?? tr("Rôle retiré")),
    r.effort && tr("Effort {effort}", { effort: r.effort }),
    r.copy === true && tr("Copie à relire"),
    fil.members.length > 1 && trn(fil.members.length, "{n} agent", "{n} agents"),
  ]
    .filter(Boolean)
    .join(" · ");
}
