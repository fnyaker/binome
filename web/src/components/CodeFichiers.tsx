// L'onglet « Fichiers » de la carte Code (docs/code.md § 1) : l'arbre, dossier
// par dossier, et la recherche par nom et dans le texte.

import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, untrack } from "solid-js";

import { type RangArbre, allerArbre, arbre, dossierDe, extrait, nomDe } from "../code";
import { doigt } from "../ecran";
import { phraseReserve } from "../reserves";
import type { ContexteCode } from "./CodeVue";
import Icone from "./Icone";
import { tr } from "../langues/langue";

/** Le calme attendu avant de chercher. */
const CALME_MS = 250;

interface Trouve {
  q: string;
  casse: boolean;
  noms: string[];
  /** Les lignes trouvées, par fichier. */
  fichiers: { chemin: string; lignes: { ligne: number; texte: string }[] }[];
  tronque: boolean;
}

export default function CodeFichiers(props: { ctx: ContexteCode; recherche: (el: HTMLInputElement) => void }) {
  const { ctx } = props;
  const [erreur, setErreur] = createSignal<string | null>(null);
  const lire = async () => {
    setErreur(null);
    try {
      await ctx.lireDossier("");
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  onMount(lire);
  const rangs = createMemo(() => arbre(ctx.contenus(), ctx.ouverts()));
  const parChemin = createMemo(() => new Map(rangs().map((r) => [r.entree.chemin, r])));
  const lu = () => !!ctx.contenus()[""];
  const vide = () => lu() && rangs().length === 0;

  // ---- Chercher -----------------------------------------------------------------

  const [q, setQ] = createSignal("");
  const [casse, setCasse] = createSignal(false);
  const [trouve, setTrouve] = createSignal<Trouve | null>(null);
  const [essai, setEssai] = createSignal(0);
  const [cherche, setCherche] = createSignal(false);
  createEffect(
    on([q, casse, essai], ([texte, c]) => {
      const mot = texte.trim();
      setErreur(null);
      if (!mot) return setTrouve(null);
      let perime = false;
      setCherche(true);
      const t = setTimeout(async () => {
        try {
          const r = await ctx.api.chercher(mot, c);
          if (perime) return;
          const fichiers: Trouve["fichiers"] = [];
          for (const { chemin, ligne, texte } of r.lignes) {
            const f = fichiers.find((f) => f.chemin === chemin);
            if (f) f.lignes.push({ ligne, texte });
            else fichiers.push({ chemin, lignes: [{ ligne, texte }] });
          }
          setTrouve({ q: mot, casse: c, noms: r.noms, fichiers, tronque: r.tronque });
        } catch (e) {
          if (!perime) setErreur((e as Error).message);
        }
        if (!perime) setCherche(false);
      }, CALME_MS);
      onCleanup(() => {
        perime = true;
        setCherche(false);
        clearTimeout(t);
      });
    }),
  );
  const rien = () => trouve()?.noms.length === 0 && trouve()?.fichiers.length === 0;

  // ---- L'arbre au clavier : une seule ligne prend le focus ------------------------

  let liste: HTMLDivElement | undefined;
  const [courant, setCourant] = createSignal<string | null>(null);
  const ouvert = () => ctx.contenu()?.chemin ?? null;
  /** La ligne où Tab entre dans l'arbre. */
  const entree = createMemo(() => {
    const la = (c: string | null) => rangs().some((r) => r.entree.chemin === c);
    return la(courant()) ? courant() : la(ouvert()) ? ouvert() : (rangs()[0]?.entree.chemin ?? null);
  });
  const ligneDe = (chemin: string) => liste?.querySelector<HTMLElement>(`[data-chemin="${CSS.escape(chemin)}"]`);
  // Le fichier que l'agent vient d'ouvrir se voit dans l'arbre.
  createEffect(on([ouvert, rangs], ([c]) => c && ligneDe(c)?.scrollIntoView({ block: "nearest" })));
  const agir = (r: RangArbre) => {
    setCourant(r.entree.chemin);
    if (r.entree.dossier) ctx.basculer(r.entree.chemin);
    else ctx.ouvrirFichier(r.entree.chemin);
  };
  const touche = (e: KeyboardEvent, r: RangArbre) => {
    if (e.ctrlKey || e.metaKey || e.altKey || e.target !== e.currentTarget) return;
    const { chemin, dossier, ecriture } = r.entree;
    if (e.key === "Enter" || e.key === " ") agir(r);
    else if (e.key === "F2" && ecriture && !ctx.seule() && !racine(chemin)) ctx.saisir({ t: "renommer", depart: chemin });
    else if (e.key === "Delete" && ecriture && !dossier && !ctx.seule()) ctx.supprimer(chemin);
    else {
      const va = allerArbre(rangs(), chemin, e.key);
      if (!va) return;
      if ("basculer" in va) ctx.basculer(va.basculer);
      else {
        setCourant(va.aller);
        ligneDe(va.aller)?.focus();
      }
    }
    e.preventDefault();
  };
  /** Un dossier supplémentaire : son nom vient des réglages. */
  const racine = (chemin: string) => dossierDe(chemin) === "/dossiers";
  const enAttente = () => ctx.brouillons.liste();

  return (
    <>
      <div class="code-recherche">
        <span class="code-champ">
          <Icone nom="recherche" taille={14} />
          <input
            ref={props.recherche}
            type="search"
            aria-label={tr("Chercher un fichier ou un texte")}
            placeholder={doigt() ? tr("Chercher") : tr("Chercher (Ctrl+P)")}
            value={q()}
            onInput={(e) => setQ(e.currentTarget.value)}
            on:keydown={(e: KeyboardEvent) => {
              if (e.key === "Escape" && q()) {
                e.stopPropagation();
                setQ("");
              } else if (e.key === "Enter" && trouve()) {
                const t = trouve()!;
                const ligne = t.fichiers[0]?.lignes[0].ligne;
                if (t.noms[0]) ctx.ouvrirFichier(t.noms[0]);
                else if (ligne) ctx.ouvrirFichier(t.fichiers[0].chemin, { de: ligne, a: ligne });
              }
            }}
          />
          <Show when={q()}>
            <button
              class="icon mono"
              aria-label={tr("Respecter les majuscules")}
              title={tr("Respecter les majuscules")}
              aria-pressed={casse()}
              onClick={() => setCasse((c) => !c)}
            >{tr("Aa")}</button>
          </Show>
        </span>
        <Show when={!ctx.seule()}>
          <button
            class="icon"
            aria-label={tr("Nouveau fichier")}
            title={tr("Nouveau fichier")}
            onClick={() => ctx.saisir({ t: "creer", depart: "" })}
          >
            <Icone nom="plus" taille={16} />
          </button>
        </Show>
      </div>
      <Show when={erreur()}>
        <div class="code-erreur" role="alert">
          <p class="small">{erreur()}</p>
          <button class="court" onClick={() => (q().trim() ? setEssai((n) => n + 1) : lire())}>{tr("Réessayer")}</button>
        </div>
      </Show>
      <Show
        when={!q().trim()}
        fallback={
          <div class="code-liste" aria-busy={cherche()}>
            <Show when={trouve()} fallback={<p class="code-attente">{erreur() ? "" : tr("Recherche…")}</p>}>
              {(t) => (
                <>
                  <Show when={rien()}>
                    <p class="code-attente">{tr("Rien ne contient « {q} ».", { q: t().q })}</p>
                  </Show>
                  <Show when={t().noms.length > 0}>
                    <h4 class="etiquette">{tr("Fichiers")}</h4>
                    <For each={t().noms}>
                      {(c) => (
                        <button class="code-ligne" classList={{ actif: ouvert() === c }} title={c} onClick={() => ctx.ouvrirFichier(c)}>
                          <Icone nom="document" taille={14} />
                          <Nom chemin={c} />
                        </button>
                      )}
                    </For>
                  </Show>
                  <Show when={t().fichiers.length > 0}>
                    <h4 class="etiquette">{tr("Dans le texte")}</h4>
                    <For each={t().fichiers}>
                      {(f) => (
                        <div role="group" aria-label={f.chemin}>
                          <div class="code-trouve small" title={f.chemin}>
                            <Nom chemin={f.chemin} />
                          </div>
                          <For each={f.lignes}>
                            {(l) => (
                              <button
                                class="code-ligne trouvee mono"
                                onClick={() => ctx.ouvrirFichier(f.chemin, { de: l.ligne, a: l.ligne })}
                              >
                                <span class="code-num">{l.ligne}</span>
                                <span class="code-extrait">
                                  <For each={extrait(l.texte, t().q, t().casse)}>
                                    {(m, i) => (i() % 2 ? <mark>{m}</mark> : <>{m}</>)}
                                  </For>
                                </span>
                              </button>
                            )}
                          </For>
                        </div>
                      )}
                    </For>
                  </Show>
                  <Show when={t().tronque}>
                    <p class="code-attente">{tr("Seuls les premiers résultats se montrent. Précise ta recherche.")}</p>
                  </Show>
                </>
              )}
            </Show>
          </div>
        }
      >
        <Show when={enAttente().length > 0}>
          <div class="code-attendent">
            <h4 class="etiquette">{tr("Pas enregistrés")}</h4>
            <For each={enAttente()}>
              {(c) => (
                <button class="code-ligne" classList={{ actif: ouvert() === c }} title={c} onClick={() => ctx.ouvrirFichier(c)}>
                  <span class="code-point" aria-hidden="true" />
                  <Nom chemin={c} />
                </button>
              )}
            </For>
          </div>
        </Show>
        <Show when={!vide()} fallback={<Vide ctx={ctx} />}>
          <Show when={lu()} fallback={<p class="code-attente">{erreur() ? "" : tr("Chargement…")}</p>}>
            <div class="code-liste" role="tree" aria-label={tr("Fichiers du projet")} ref={liste}>
              {/* Par chemin : une ligne relue garde le focus. */}
              <For each={rangs().map((r) => r.entree.chemin)}>
                {(chemin) => {
                  const r = () => parChemin().get(chemin)!;
                  const e = untrack(r).entree;
                  const nouveau = () => ctx.brouillons.lire(e.chemin);
                  return (
                    <div
                      role="treeitem"
                      class="code-ligne"
                      classList={{ actif: ouvert() === e.chemin }}
                      style={{ "--niveau": r().niveau - 1 }}
                      data-chemin={e.chemin}
                      aria-level={r().niveau}
                      aria-expanded={e.dossier ? r().ouvert : undefined}
                      aria-selected={ouvert() === e.chemin}
                      tabindex={entree() === e.chemin ? 0 : -1}
                      onClick={() => agir(r())}
                      onFocus={() => setCourant(e.chemin)}
                      on:keydown={(x: KeyboardEvent) => touche(x, r())}
                    >
                      <Show when={e.dossier} fallback={<Icone nom={e.sorte === "image" ? "image" : "document"} taille={14} />}>
                        <span class="code-chevron" classList={{ ouvert: r().ouvert }}>
                          <Icone nom="chevron" taille={14} />
                        </span>
                      </Show>
                      <span class="code-nom">{e.nom}</span>
                      <Show when={nouveau()}>
                        <span class="code-point" role="img" aria-label={tr("Pas enregistré")} title={tr("Pas enregistré")} />
                      </Show>
                      <Show when={ctx.reserves().find((x) => x.chemin === e.chemin)}>
                        {(x) => (
                          <span class="code-reserve" role="img" aria-label={phraseReserve(x())} title={phraseReserve(x())}>
                            <Icone nom="cadenas" taille={13} />
                          </span>
                        )}
                      </Show>
                      <Show when={e.dossier && racine(e.chemin)}>
                        <span class="code-mention">{e.ecriture ? tr("partagé") : tr("lecture seule")}</span>
                      </Show>
                      <Show when={e.dossier && e.ecriture && !ctx.seule()}>
                        <span class="code-gestes">
                          <button
                            class="icon"
                            tabindex="-1"
                            aria-label={tr("Nouveau fichier dans {nom}", { nom: e.nom })}
                            title={tr("Nouveau fichier ici")}
                            onClick={(x) => (x.stopPropagation(), ctx.saisir({ t: "creer", depart: `${e.chemin}/` }))}
                          >
                            <Icone nom="plus" taille={14} />
                          </button>
                          <Show when={!racine(e.chemin)}>
                            <button
                              class="icon"
                              tabindex="-1"
                              aria-label={tr("Renommer {nom}", { nom: e.nom })}
                              title={tr("Renommer (F2)")}
                              onClick={(x) => (x.stopPropagation(), ctx.saisir({ t: "renommer", depart: e.chemin }))}
                            >
                              <Icone nom="crayon" taille={14} />
                            </button>
                          </Show>
                        </span>
                      </Show>
                    </div>
                  );
                }}
              </For>
              <Show when={ctx.tronques().size > 0}>
                <p class="code-attente">{tr("Un dossier a trop de fichiers pour les montrer tous. Passe par la recherche.")}</p>
              </Show>
            </div>
          </Show>
        </Show>
      </Show>
    </>
  );
}

/** Un fichier par son nom, puis son dossier, en retrait. */
export function Nom(props: { chemin: string }) {
  return (
    <>
      <span class="code-nom">{nomDe(props.chemin)}</span>
      <Show when={dossierDe(props.chemin)}>
        {/* Coupé par le début : c'est la fin d'un chemin qui le distingue. */}
        <span class="code-dossier">
          <bdi>{dossierDe(props.chemin)}</bdi>
        </span>
      </Show>
    </>
  );
}

function Vide(props: { ctx: ContexteCode }) {
  return (
    <div class="code-vide vide">
      <p>{tr("Ce dossier est vide.")}</p>
      <Show when={!props.ctx.seule()}>
        <Show when={props.ctx.agents().length > 0}>
          <button class="primary" onClick={() => props.ctx.parler()}>{tr("Demander à un agent")}</button>
        </Show>
        <button onClick={() => props.ctx.saisir({ t: "creer", depart: "" })}>{tr("Créer un fichier")}</button>
      </Show>
    </div>
  );
}
