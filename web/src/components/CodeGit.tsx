// L'onglet « Git » de la carte Code (docs/code.md § 1 et 4) : ce qui a changé
// depuis le dernier commit, le message, commiter, pousser. Rien ne se lit avant
// qu'on ouvre l'onglet : le moteur peut avoir un conteneur à lancer.

import { For, Match, Show, Switch, createMemo, createSignal, onCleanup } from "solid-js";

import { champGarde } from "../brouillons";
import { type Commit, type EtatGit, GENRES, bilanCommit, pousserPossible, situation } from "../code";
import { compter } from "../mots";
import { ilYA } from "../quand";
import { Genre, LignesChangees } from "./CodeChangements";
import { Echec } from "./CodeDifference";
import { sourceGit } from "./CodeFichier";
import { Nom } from "./CodeFichiers";
import type { ContexteCode } from "./CodeVue";
import Icone from "./Icone";

const NOUVELLE = " nouvelle";

export default function CodeGit(props: { ctx: ContexteCode }) {
  const { ctx } = props;
  const projet = ctx.sync.projectId;
  const [git, setGit] = createSignal<EtatGit | null>(ctx.dernierGit.lire());
  const [erreur, setErreur] = createSignal<string | null>(null);
  /** Ce qui est en cours, pour le dire sur son bouton. */
  const [occupe, setOccupe] = createSignal<"" | "depot" | "branche" | "commit" | "pousser">("");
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
  const faire = async (quoi: ReturnType<typeof occupe>, f: () => Promise<EtatGit>, dit?: string) => {
    if (occupe()) return false;
    setOccupe(quoi);
    demande++;
    try {
      poser(await f());
      if (dit) ctx.dire(dit);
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
  const identite = () => git()?.identite ?? { nom: nom(), email: email() };
  const manque = () => bilanCommit(fichiers(), choisis(), message(), identite());
  const [insiste, setInsiste] = createSignal(false);
  const commiter = async () => {
    if (manque()) return setInsiste(true);
    const l = choisis();
    const dit = `${compter(l.length, "fichier")} dans un nouveau commit.`;
    const { nom, email } = identite();
    const donnee = git()!.identite ? undefined : { nom: nom.trim(), email: email.trim() };
    if (await faire("commit", () => ctx.api.commiter(message().trim(), l, donnee), dit)) {
      setMessage("");
      setInsiste(false);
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
    const dit = `« ${git()!.branche} » est poussée.`;
    if (await faire("pousser", () => ctx.api.pousser(a), dit)) {
      setDemandeAdresse(false);
      setAdresse("");
    }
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
      <Switch fallback={<Show when={!erreur()}>{<p class="code-attente">Lecture du dépôt…</p>}</Show>}>
        <Match when={git()?.etat === "erreur"}>
          <Echec texte={git()!.raison ?? "Git n'a pas répondu."} onReessayer={lire} />
        </Match>
        <Match when={git()?.etat === "absent"}>
          <div class="code-vide vide">
            <p>Ce dossier n'a pas de dépôt Git.</p>
            <p class="small muted">Un dépôt garde l'histoire du projet, commit par commit, et permet de le pousser ailleurs.</p>
            <Show when={!ctx.seule()}>
              <button class="primary" disabled={!!occupe()} onClick={() => faire("depot", ctx.api.creerDepot)}>
                {occupe() === "depot" ? "Création…" : "Créer le dépôt"}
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
                        aria-label="Nom de la nouvelle branche"
                        placeholder="nouvelle-branche"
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
                      <button class="court primary" type="submit" disabled={!neuve()!.trim() || !!occupe()}>
                        Créer
                      </button>
                      <button class="icon" type="button" aria-label="Annuler" title="Annuler" onClick={() => setNeuve(null)}>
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
                <h4 class="etiquette">Depuis le dernier commit</h4>
                <Show when={fichiers().length > 1 && !ctx.seule()}>
                  <label class="small">
                    Tout
                    <input
                      type="checkbox"
                      checked={choisis().length === fichiers().length}
                      onChange={(e) => setExclus(new Set(e.currentTarget.checked ? [] : fichiers().map((f) => f.chemin)))}
                    />
                  </label>
                </Show>
              </div>
              <Show when={fichiers().length > 0} fallback={<p class="code-attente">Rien n'a changé.</p>}>
                <For each={fichiers()}>
                  {(f) => (
                    <div class="git-fichier">
                      <Show when={!ctx.seule()}>
                        <input
                          type="checkbox"
                          aria-label={`Prendre ${f.chemin} dans le commit`}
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
                        title={f.de ? `${f.de} devenu ${f.chemin}` : `${f.chemin} : ${GENRES[f.genre].mot}`}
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
                    aria-label="Message du commit"
                    placeholder="Ce que change ce commit"
                    rows={2}
                    value={message()}
                    onInput={(e) => setMessage(e.currentTarget.value)}
                    on:keydown={(e: KeyboardEvent) => {
                      if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey)) return;
                      e.preventDefault();
                      void commiter();
                    }}
                  />
                  <Show when={!g().identite}>
                    <p class="small muted">Git ne sait pas encore qui tu es.</p>
                    <input aria-label="Ton nom" placeholder="Ton nom" autocomplete="name" value={nom()} onInput={(e) => setNom(e.currentTarget.value)} />
                    <input
                      aria-label="Ton adresse"
                      type="email"
                      placeholder="toi@exemple.fr"
                      autocomplete="email"
                      value={email()}
                      onInput={(e) => setEmail(e.currentTarget.value)}
                    />
                  </Show>
                  <Show when={insiste() && manque()}>
                    <p class="error small" role="alert">
                      {manque()}
                    </p>
                  </Show>
                  <button class="primary" type="submit" disabled={!!occupe()}>
                    {occupe() === "commit" ? "Commit en cours…" : `Commiter ${compter(choisis().length, "fichier")}`}
                  </button>
                </form>
              </Show>

              <div class="git-pousser">
                <span class="small muted" title={g().distant?.adresse}>
                  {situation(g())}
                </span>
                <Show when={!ctx.seule() && pousserPossible(g()) && !demandeAdresse()}>
                  <button class="court" disabled={!!occupe()} onClick={pousser}>
                    {occupe() === "pousser" ? "Envoi…" : "Pousser"}
                  </button>
                </Show>
              </div>
              <Show when={demandeAdresse() && !g().distant}>
                <form
                  class="git-adresse"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void pousser();
                  }}
                >
                  <label>
                    <span class="small">Où pousser</span>
                    <input
                      class="mono"
                      placeholder="git@exemple.fr:moi/projet.git"
                      spellcheck={false}
                      autocomplete="off"
                      ref={(el) => queueMicrotask(() => el.focus({ preventScroll: true }))}
                      value={adresse()}
                      onInput={(e) => setAdresse(e.currentTarget.value)}
                    />
                  </label>
                  <button class="court" type="button" onClick={() => setDemandeAdresse(false)}>
                    Annuler
                  </button>
                  <button class="court primary" type="submit" disabled={!adresse().trim() || !!occupe()}>
                    {occupe() === "pousser" ? "Envoi…" : "Pousser"}
                  </button>
                </form>
              </Show>

              <Show when={g().commits.length > 0}>
                <h4 class="etiquette">Derniers commits</h4>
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
      aria-label="Branche"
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
            {b || "(aucune branche)"}
          </option>
        )}
      </For>
      <option value={NOUVELLE}>Nouvelle branche…</option>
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
            <span class="code-mention">À pousser</span>
          </Show>
        </span>
      </button>
      <Show when={ouvert()}>
        <Show when={erreur()}>
          <Echec texte={erreur()!} onReessayer={lire} />
        </Show>
        <Show when={detail()} fallback={<Show when={!erreur()}>{<p class="code-attente">Chargement…</p>}</Show>}>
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
