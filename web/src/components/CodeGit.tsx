// L'onglet « Git » de la carte Code (docs/code.md § 1 et 4) : ce qui a changé
// depuis le dernier commit, le message, commiter, récupérer, pousser. Rien ne se lit avant
// qu'on ouvre l'onglet : le moteur peut avoir un conteneur à lancer.

import { For, Match, Show, Switch, createMemo, createSignal, onCleanup } from "solid-js";

import { champGarde } from "../brouillons";
import { type Commit, type EtatGit, GENRES, PROJET_CHANGE, bilanCommit, bilanRecuperer, demandeFusion, diverge, pousserPossible, recuperable, situation } from "../code";
import { FIL } from "../chat";
import { ilYA } from "../quand";
import { Genre, LignesChangees } from "./CodeChangements";
import { Echec } from "./CodeDifference";
import { sourceGit } from "./CodeFichier";
import { Nom } from "./CodeFichiers";
import type { ContexteCode } from "./CodeVue";
import Icone from "./Icone";
import { tr, trn } from "../langues/langue";

const NOUVELLE = " nouvelle";

export default function CodeGit(props: { ctx: ContexteCode }) {
  const { ctx } = props;
  const projet = ctx.sync.projectId;
  const [git, setGit] = createSignal<EtatGit | null>(ctx.dernierGit.lire());
  const [erreur, setErreur] = createSignal<string | null>(null);
  /** Ce qui est en cours, pour le dire sur son bouton. */
  const [occupe, setOccupe] = createSignal<"" | "depot" | "branche" | "commit" | "pousser" | "regarder" | "recuperer">("");
  let demande = 0;
  const poser = (g: EtatGit) => {
    ctx.dernierGit.poser(g);
    setGit(g);
  };
  const lire = async () => {
    const n = ++demande;
    try {
      const g = await ctx.api.git();
      if (n !== demande) return;
      setErreur(null);
      poser(g);
    } catch (e) {
      if (n === demande) setErreur((e as Error).message);
    }
  };
  void lire();
  // Des fichiers changés changent aussi la liste ; une rafale se lit une fois.
  let minuteur: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(minuteur));
  onCleanup(
    ctx.sync.surCode((e) => {
      if (!e.git && !e.versions && e.fichiers?.length === 0) return;
      clearTimeout(minuteur);
      minuteur = setTimeout(lire, 400);
    }),
  );
  const faire = async (quoi: ReturnType<typeof occupe>, f: () => Promise<EtatGit>, dit?: string | (() => string)) => {
    if (occupe()) return false;
    setOccupe(quoi);
    demande++;
    try {
      poser(await f());
      if (dit) ctx.dire(typeof dit === "string" ? dit : dit());
      return true;
    } catch (e) {
      ctx.echouer(e);
      return false;
    } finally {
      setOccupe("");
    }
  };

  // ---- Commiter -------------------------------------------------------------------

  const [message, setMessage] = champGarde(`commit.${projet}`);
  const [nom, setNom] = champGarde(`commit.nom.${projet}`);
  const [email, setEmail] = champGarde(`commit.email.${projet}`);
  /** Tout est pris d'office : on garde ce que l'humain écarte. */
  const [exclus, setExclus] = createSignal<ReadonlySet<string>>(new Set());
  const fichiers = () => git()?.fichiers ?? [];
  const choisis = createMemo(() => fichiers().flatMap((f) => (exclus().has(f.chemin) ? [] : [f.chemin])));
  /** L'humain veut signer autrement. */
  const [autre, setAutre] = createSignal(false);
  const [pourLeProjet, setPourLeProjet] = createSignal(false);
  const demandeIdentite = () => autre() || !git()?.identite;
  const identite = () => (demandeIdentite() ? { nom: nom(), email: email() } : git()!.identite!);
  const changerIdentite = () => {
    setNom(git()!.identite!.nom);
    setEmail(git()!.identite!.email);
    setAutre(true);
  };
  const manque = () => bilanCommit(fichiers(), choisis(), message(), identite());
  const [insiste, setInsiste] = createSignal(false);
  const commiter = async () => {
    if (manque()) return setInsiste(true);
    const l = choisis();
    const dit = trn(l.length, "{n} fichier dans un nouveau commit.", "{n} fichiers dans un nouveau commit.");
    const { nom, email } = identite();
    const donnee = demandeIdentite() ? { nom: nom.trim(), email: email.trim(), projet: pourLeProjet() } : undefined;
    if (await faire("commit", () => ctx.api.commiter(message().trim(), l, donnee), dit)) {
      if (donnee) window.dispatchEvent(new Event(PROJET_CHANGE));
      setMessage("");
      setInsiste(false);
      setAutre(false);
      setExclus(new Set<string>());
    }
  };

  // ---- Pousser --------------------------------------------------------------------

  const [adresse, setAdresse] = champGarde(`pousser.${projet}`);
  const [demandeAdresse, setDemandeAdresse] = createSignal(false);
  const pousser = async () => {
    if (!git()!.distant && !demandeAdresse()) return setDemandeAdresse(true);
    const a = git()!.distant ? undefined : adresse().trim();
    if (a === "") return;
    const dit = tr("« {branche} » est poussée.", { branche: git()!.branche });
    if (await faire("pousser", () => ctx.api.pousser(a), dit)) {
      setDemandeAdresse(false);
      setAdresse("");
    }
  };

  // ---- Récupérer ------------------------------------------------------------------

  const recuperer = (regarder: boolean) => {
    let neufs = 0;
    return faire(
      regarder ? "regarder" : "recuperer",
      async () => {
        const r = await ctx.api.recuperer(regarder);
        neufs = r.neufs;
        return r.etat;
      },
      () => (regarder && neufs > 0 ? situation(git()!) : bilanRecuperer(neufs)),
    );
  };
  const [agent, setAgent] = createSignal("");
  const confier = () => {
    const a = ctx.agents().find((x) => x.id === agent()) ?? ctx.agents()[0];
    if (!ctx.sync.say(demandeFusion(a.name, git()!), FIL)) return ctx.echouer(new Error(tr("Binome ne répond pas : rien n'est parti.")));
    ctx.dire(tr("{nom} s'occupe de la fusion.", { nom: a.name }), { libelle: tr("Voir le fil"), agir: ctx.parler });
  };

  // ---- Branche --------------------------------------------------------------------

  const [neuve, setNeuve] = createSignal<string | null>(null);
  const creerBranche = async (e: Event) => {
    e.preventDefault();
    const n = neuve()!.trim();
    if (n && (await faire("branche", () => ctx.api.branche(n, true)))) setNeuve(null);
  };

  const affiche = (cle: string, chemin: string) => {
    const c = ctx.contenu();
    return c?.t === "diff" && c.source.cle === cle && c.chemin === chemin;
  };

  return (
    <div class="code-liste code-git">
      <Show when={erreur()}>
        <Echec texte={erreur()!} onReessayer={lire} />
      </Show>
      <Switch fallback={<Show when={!erreur()}>{<p class="code-attente">{tr("Lecture du dépôt…")}</p>}</Show>}>
        <Match when={git()?.etat === "erreur"}>
          <Echec texte={git()!.raison ?? tr("Git n'a pas répondu.")} onReessayer={lire} />
        </Match>
        <Match when={git()?.etat === "absent"}>
          <div class="code-vide vide">
            <p>{tr("Ce dossier n'a pas de dépôt Git.")}</p>
            <p class="small muted">{tr("Un dépôt garde l'histoire du projet, commit par commit, et permet de le pousser ailleurs.")}</p>
            <Show when={!ctx.seule()}>
              <button class="primary" disabled={!!occupe()} onClick={() => faire("depot", ctx.api.creerDepot)}>
                {occupe() === "depot" ? tr("Création…") : tr("Créer le dépôt")}
              </button>
            </Show>
          </div>
        </Match>
        <Match when={git()?.etat === "pret" && git()}>
          {(g) => (
            <>
              <div class="git-branche">
                <Icone nom="branche" taille={15} />
                <Show
                  when={neuve() === null}
                  fallback={
                    <form onSubmit={creerBranche}>
                      <input
                        class="mono"
                        aria-label={tr("Nom de la nouvelle branche")}
                        placeholder={tr("nouvelle-branche")}
                        spellcheck={false}
                        autocomplete="off"
                        ref={(el) => queueMicrotask(() => el.focus({ preventScroll: true }))}
                        value={neuve()!}
                        onInput={(e) => setNeuve(e.currentTarget.value.replace(/\s/g, "-"))}
                        on:keydown={(e: KeyboardEvent) => {
                          if (e.key !== "Escape") return;
                          e.stopPropagation();
                          setNeuve(null);
                        }}
                      />
                      <button class="court primary" type="submit" disabled={!neuve()!.trim() || !!occupe()}>{tr("Créer")}</button>
                      <button class="icon" type="button" aria-label={tr("Annuler")} title={tr("Annuler")} onClick={() => setNeuve(null)}>
                        <Icone nom="fermer" taille={14} />
                      </button>
                    </form>
                  }
                >
                  <Branches
                    g={g()}
                    bloque={ctx.seule() || !!occupe()}
                    onChange={(b) => {
                      if (b === NOUVELLE) setNeuve("");
                      else void faire("branche", () => ctx.api.branche(b, false));
                    }}
                  />
                </Show>
              </div>

              <div class="git-tete">
                <h4 class="etiquette">{tr("Depuis le dernier commit")}</h4>
                <Show when={fichiers().length > 1 && !ctx.seule()}>
                  <label class="small">
                    {tr("Tout")}
                    <input
                      type="checkbox"
                      checked={choisis().length === fichiers().length}
                      onChange={(e) => setExclus(new Set(e.currentTarget.checked ? [] : fichiers().map((f) => f.chemin)))}
                    />
                  </label>
                </Show>
              </div>
              <Show when={fichiers().length > 0} fallback={<p class="code-attente">{tr("Rien n'a changé.")}</p>}>
                <For each={fichiers()}>
                  {(f) => (
                    <div class="git-fichier">
                      <Show when={!ctx.seule()}>
                        <input
                          type="checkbox"
                          aria-label={tr("Prendre {chemin} dans le commit", { chemin: f.chemin })}
                          checked={!exclus().has(f.chemin)}
                          onChange={(e) => {
                            const s = new Set(exclus());
                            if (e.currentTarget.checked) s.delete(f.chemin);
                            else s.add(f.chemin);
                            setExclus(s);
                          }}
                        />
                      </Show>
                      <button
                        class="code-ligne"
                        classList={{ actif: affiche("git", f.chemin) }}
                        title={f.de ? tr("{avant} devenu {chemin}", { avant: f.de, chemin: f.chemin }) : tr("{chemin} : {genre}", { chemin: f.chemin, genre: GENRES[f.genre].mot })}
                        onClick={() => ctx.ouvrirDiff(f.chemin, sourceGit(ctx, f.chemin))}
                      >
                        <Nom chemin={f.chemin} />
                        <Genre genre={f.genre} />
                      </button>
                    </div>
                  )}
                </For>
              </Show>
              <Show when={fichiers().length > 0 && !ctx.seule()}>
                <form
                  class="git-commit"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void commiter();
                  }}
                >
                  <textarea
                    aria-label={tr("Message du commit")}
                    placeholder={tr("Ce que change ce commit")}
                    rows={2}
                    value={message()}
                    onInput={(e) => setMessage(e.currentTarget.value)}
                    on:keydown={(e: KeyboardEvent) => {
                      if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey)) return;
                      e.preventDefault();
                      void commiter();
                    }}
                  />
                  <Show when={g().identite && !autre()}>
                    <p class="git-signe small muted">
                      <span title={g().identite!.email}>{tr("Signé {nom} ({email})", { nom: g().identite!.nom, email: g().identite!.email })}</span>
                      <button class="petit" type="button" onClick={changerIdentite}>{tr("Changer")}</button>
                    </p>
                  </Show>
                  <Show when={demandeIdentite()}>
                    <p class="small muted">
                      {g().identite
                        ? tr("Signer autrement : Binome le garde, sans toucher à la configuration de Git.")
                        : tr("Git ne sait pas encore qui tu es : Binome le garde, sans toucher à la configuration de Git.")}
                    </p>
                    <input aria-label={tr("Ton nom")} placeholder={tr("Ton nom")} autocomplete="name" value={nom()} onInput={(e) => setNom(e.currentTarget.value)} />
                    <input
                      aria-label={tr("Ton adresse")}
                      type="email"
                      placeholder={tr("toi@exemple.fr")}
                      autocomplete="email"
                      value={email()}
                      onInput={(e) => setEmail(e.currentTarget.value)}
                    />
                    <label class="git-portee small">
                      <input type="checkbox" checked={pourLeProjet()} onChange={(e) => setPourLeProjet(e.currentTarget.checked)} />
                      {tr("Pour ce projet seulement")}
                    </label>
                  </Show>
                  <Show when={insiste() && manque()}>
                    <p class="error small" role="alert">
                      {manque()}
                    </p>
                  </Show>
                  <button class="primary" type="submit" disabled={!!occupe()}>
                    {occupe() === "commit" ? tr("Commit en cours…") : trn(choisis().length, "Commiter {n} fichier", "Commiter {n} fichiers")}
                  </button>
                </form>
              </Show>

              <div class="git-pousser">
                <span class="small muted" title={g().distant?.adresse}>
                  {situation(g())}
                </span>
                <Show when={!ctx.seule() && recuperable(g())}>
                  <button
                    class="icon"
                    aria-label={tr("Regarder s'il y a du neuf à récupérer")}
                    title={tr("Regarder s'il y a du neuf à récupérer")}
                    aria-busy={occupe() === "regarder"}
                    disabled={!!occupe()}
                    onClick={() => recuperer(true)}
                  >
                    <Icone nom="recharger" taille={15} />
                  </button>
                  <Show when={!diverge(g())}>
                    <button class="court" classList={{ primary: g().retard > 0 }} disabled={!!occupe()} onClick={() => recuperer(false)}>
                      {occupe() === "recuperer" ? tr("Récupération…") : tr("Récupérer")}
                    </button>
                  </Show>
                </Show>
                <Show when={!ctx.seule() && pousserPossible(g()) && !diverge(g()) && !demandeAdresse()}>
                  <button class="court" disabled={!!occupe()} onClick={pousser}>
                    {occupe() === "pousser" ? tr("Envoi…") : tr("Pousser")}
                  </button>
                </Show>
              </div>
              <Show when={diverge(g()) && !ctx.seule()}>
                <div class="git-divergence small">
                  <p>{tr("Les deux ont avancé depuis leur dernier point commun : il faut les fusionner avant de récupérer ou de pousser. Rien n'a changé dans tes fichiers.")}</p>
                  <Show when={ctx.agents().length > 0} fallback={<p class="muted">{tr("Ajoute un agent au projet pour la lui confier.")}</p>}>
                    <div class="git-divergence-gestes">
                      <Show when={ctx.agents().length > 1}>
                        <select aria-label={tr("Agent qui fusionne")} value={agent()} onChange={(e) => setAgent(e.currentTarget.value)}>
                          <For each={ctx.agents()}>{(a) => <option value={a.id}>{a.name}</option>}</For>
                        </select>
                      </Show>
                      <button class="court primary" onClick={confier}>
                        {ctx.agents().length > 1 ? tr("Confier la fusion à cet agent") : tr("Confier la fusion à {nom}", { nom: ctx.agents()[0].name })}
                      </button>
                    </div>
                  </Show>
                </div>
              </Show>
              <Show when={demandeAdresse() && !g().distant}>
                <form
                  class="git-adresse"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void pousser();
                  }}
                >
                  <label>
                    <span class="small">{tr("Où pousser")}</span>
                    <input
                      class="mono"
                      placeholder={tr("git@exemple.fr:moi/projet.git")}
                      spellcheck={false}
                      autocomplete="off"
                      ref={(el) => queueMicrotask(() => el.focus({ preventScroll: true }))}
                      value={adresse()}
                      onInput={(e) => setAdresse(e.currentTarget.value)}
                    />
                  </label>
                  <button class="court" type="button" onClick={() => setDemandeAdresse(false)}>{tr("Annuler")}</button>
                  <button class="court primary" type="submit" disabled={!adresse().trim() || !!occupe()}>
                    {occupe() === "pousser" ? tr("Envoi…") : tr("Pousser")}
                  </button>
                </form>
              </Show>

              <Show when={g().commits.length > 0}>
                <h4 class="etiquette">{tr("Derniers commits")}</h4>
                <For each={g().commits}>
                  {(c) => <UnCommit ctx={ctx} c={c} distant={!!g().distant} affiche={(x) => affiche(`c${c.id}`, x)} />}
                </For>
              </Show>
            </>
          )}
        </Match>
      </Switch>
    </div>
  );
}

function Branches(props: { g: EtatGit; bloque: boolean; onChange: (b: string) => void }) {
  const ici = () => props.g.branche ?? "";
  // Un dépôt tout neuf a une branche sans commit, donc pas encore listée.
  const toutes = () => [...new Set([ici(), ...props.g.branches])];
  return (
    <select
      class="mono"
      aria-label={tr("Branche")}
      disabled={props.bloque}
      onChange={(e) => {
        const b = e.currentTarget.value;
        // Refusée ou annulée, la liste remontre la branche où l'on est.
        e.currentTarget.value = ici();
        if (b !== ici()) props.onChange(b);
      }}
    >
      <For each={toutes()}>
        {(b) => (
          <option value={b} selected={b === ici()}>
            {b || tr("(aucune branche)")}
          </option>
        )}
      </For>
      <option value={NOUVELLE}>{tr("Nouvelle branche…")}</option>
    </select>
  );
}

function UnCommit(props: { ctx: ContexteCode; c: Commit; distant: boolean; affiche: (chemin: string) => boolean }) {
  const { ctx } = props;
  const [ouvert, setOuvert] = createSignal(false);
  const [detail, setDetail] = createSignal<Awaited<ReturnType<typeof ctx.api.commit>> | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const lire = async () => {
    setErreur(null);
    try {
      setDetail(await ctx.api.commit(props.c.id));
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  const corps = () => detail()?.message.split("\n").slice(1).join("\n").trim();
  return (
    <div class="code-version" classList={{ ouverte: ouvert() }}>
      <button
        class="code-ligne haute"
        aria-expanded={ouvert()}
        onClick={() => {
          setOuvert((o) => !o);
          if (ouvert() && !detail()) void lire();
        }}
      >
        <span class="code-auteur">{props.c.titre}</span>
        <span class="code-version-quoi small">
          <span class="code-nom">
            {props.c.auteur}, {ilYA(props.c.quand, Date.now())}
          </span>
          <Show when={props.distant && !props.c.pousse}>
            <span class="code-mention">{tr("À pousser")}</span>
          </Show>
        </span>
      </button>
      <Show when={ouvert()}>
        <Show when={erreur()}>
          <Echec texte={erreur()!} onReessayer={lire} />
        </Show>
        <Show when={detail()} fallback={<Show when={!erreur()}>{<p class="code-attente">{tr("Chargement…")}</p>}</Show>}>
          {(d) => (
            <>
              <Show when={corps()}>
                <p class="code-reponse small">{corps()}</p>
              </Show>
              <LignesChangees
                l={d().fichiers}
                actif={props.affiche}
                onOuvrir={(f) =>
                  ctx.ouvrirDiff(f.chemin, {
                    cle: `c${props.c.id}`,
                    titre: props.c.titre,
                    lire: () => ctx.api.paireCommit(props.c.id, f.chemin),
                  })
                }
              />
            </>
          )}
        </Show>
      </Show>
    </div>
  );
}
