// Une table (docs/fichier.md § 1) : un CSV, un TSV ou les feuilles d'un
// classeur, à trier et à filtrer. Les premières lignes d'abord, la suite sur
// demande.

import { For, Show, createEffect, createMemo, createSignal, on } from "solid-js";

import { lireCsv } from "../../bibliotheques/donnees";
import { liaisonDe } from "../../liaisonCode";
import { type Feuille, type Tri, TROP_GROS, basculerTri, deLignes, filtrer, ordonner } from "../../tableur";
import Icone from "../Icone";
import type { ContexteFichier } from "./contexte";
import { Attente } from "./Image";
import { BarreOutils, Rien, Telecharger } from "./Outils";
import { tr, trn } from "../../langues/langue";

/** Les lignes montrées d'un coup. */
const PAGE = 500;

export default function VueTable(props: { f: ContexteFichier }) {
  const { f } = props;
  const classeur = f.infos().vue === "classeur";
  const [feuille, setFeuille] = createSignal<Feuille | null>(null);
  const [feuilles, setFeuilles] = createSignal<string[]>([]);
  const [active, setActive] = createSignal<string | null>(null);
  const [tronque, setTronque] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const tropGros = () => !classeur && f.infos().taille > TROP_GROS;
  let tour = 0;
  const lire = async () => {
    const n = ++tour;
    setErreur(null);
    if (tropGros()) return;
    try {
      if (classeur) {
        const c = await f.api.classeur(f.chemin, active(), f.source());
        if (n !== tour) return;
        setFeuilles(c.feuilles);
        setTronque(c.tronque);
        setFeuille(deLignes(c.lignes));
        // Une feuille renommée ou retirée : la première prend sa place.
        setActive(c.feuille);
      } else {
        const texte = await (await f.api.octets(f.chemin, f.source())).text();
        if (n === tour) setFeuille(deLignes(lireCsv(texte).lignes));
      }
    } catch (e) {
      if (n === tour) setErreur((e as Error).message);
    }
  };
  createEffect(on(() => f.infos().empreinte, () => void lire()));

  const [q, setQ] = createSignal("");
  const [tri, setTri] = createSignal<Tri | null>(null);
  const [montrees, setMontrees] = createSignal(PAGE);
  const trouvees = createMemo(() => filtrer(feuille()?.lignes ?? [], q()));
  const lignes = createMemo(() => ordonner(trouvees(), tri()));
  let scene!: HTMLDivElement;
  const choisir = (nom: string) => {
    if (nom === active()) return;
    setActive(nom);
    setTri(null);
    setMontrees(PAGE);
    void lire().then(() => scene?.scrollTo(0, 0));
  };
  const enTableau = async () => {
    try {
      await liaisonDe(f.sync).modele("tableau", f.chemin, f.id);
    } catch (e) {
      f.echouer(e);
    }
  };
  const compte = () => {
    const [n, total] = [trouvees().length, feuille()!.lignes.length];
    return n === total ? trn(total, "{n} ligne||d'une table", "{n} lignes") : tr("{trouvees} sur {total}", { trouvees: n, total });
  };

  return (
    <Show
      when={!tropGros()}
      fallback={
        <Rien icone="document" titre={tr("Cette table est trop grosse pour s'ouvrir ici.")}>
          <Telecharger f={f} />
        </Rien>
      }
    >
      <BarreOutils f={f}>
        <span class="code-champ">
          <Icone nom="recherche" taille={14} />
          <input
            type="search"
            aria-label={tr("Filtrer les lignes")}
            placeholder={tr("Filtrer les lignes")}
            value={q()}
            onInput={(e) => (setQ(e.currentTarget.value), setMontrees(PAGE))}
            on:keydown={(e: KeyboardEvent) => {
              if (e.key !== "Escape" || !q()) return;
              e.preventDefault();
              setQ("");
            }}
          />
        </span>
        <Show when={feuille()}>
          <span class="fichier-detail" role="status">
            {compte()}
          </span>
        </Show>
        <Show when={!classeur && !f.source() && !f.seule()}>
          <button
            class="court"
            aria-label={tr("Modifier dans un Tableau")}
            title={tr("Ouvre ce fichier dans une carte Tableau, où ses cellules se modifient")}
            onClick={enTableau}
          >
            {f.etroit() ? tr("Modifier") : tr("Modifier dans un Tableau")}
          </button>
        </Show>
      </BarreOutils>
      <Show when={feuille()} fallback={<Attente erreur={erreur()} onReessayer={() => void lire()} />}>
        {(t) => (
          <>
            <Show when={erreur()}>{(e) => <p class="code-avis erreur" role="alert"><span>{e()}</span></p>}</Show>
            <Show
              when={t().noms.length > 0}
              fallback={
                <Rien icone="document" titre={classeur ? tr("Cette feuille est vide.") : tr("Cette table est vide.")}>
                  {null}
                </Rien>
              }
            >
              <div ref={scene} class="fichier-scene fichier-table" role="region" aria-label={tr("Table")} tabindex="0">
                <table>
                  <thead>
                    <tr>
                      <th class="fichier-rang" scope="col" aria-label={tr("Ligne||d'une table")} />
                      <For each={t().noms}>
                        {(nom, c) => {
                          const sens = () => (tri()?.colonne === c() ? tri()!.sens : 0);
                          return (
                            <th
                              scope="col"
                              classList={{ nombre: t().nombres[c()] }}
                              aria-sort={sens() === 1 ? "ascending" : sens() === -1 ? "descending" : "none"}
                            >
                              <button title={tr("Trier par {nom}", { nom })} onClick={() => setTri((x) => basculerTri(x, c()))}>
                                {nom}
                                <Show when={sens()}>
                                  <span class="fichier-tri" classList={{ descend: sens() === -1 }}>
                                    <Icone nom="chevron" taille={12} />
                                  </span>
                                </Show>
                              </button>
                            </th>
                          );
                        }}
                      </For>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={lignes().slice(0, montrees())}>
                      {(l) => (
                        <tr>
                          <td class="fichier-rang mono">{l.n}</td>
                          <For each={l.cellules}>{(v, c) => <td classList={{ nombre: t().nombres[c()] }}>{v}</td>}</For>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
                <Show when={lignes().length === 0 && q()}>
                  <p class="code-attente">{tr("Aucune ligne ne contient « {q} ».", { q: q().trim() })}</p>
                </Show>
                <Show when={lignes().length > montrees()}>
                  <p class="fichier-suite">
                    <span class="muted">{tr("{montrees} lignes montrées sur {total}.", { montrees: montrees(), total: lignes().length })}</span>
                    <button class="court" onClick={() => setMontrees((n) => n + PAGE)}>{tr("Montrer la suite")}</button>
                  </p>
                </Show>
              </div>
            </Show>
            <Show when={tronque()}>
              <p class="code-pied small">
                <span>{tr("Cette feuille est plus grande : seul son début se montre ici.")}</span>
                <span class="code-pied-gestes">
                  <Telecharger f={f} />
                </span>
              </p>
            </Show>
          </>
        )}
      </Show>
      <Show when={feuilles().length > 1}>
        <div class="fichier-feuilles" role="tablist" aria-label={tr("Feuilles")}>
          <For each={feuilles()}>
            {(nom, i) => (
              <button
                role="tab"
                aria-selected={active() === nom}
                tabindex={active() === nom ? 0 : -1}
                onClick={() => choisir(nom)}
                on:keydown={(e: KeyboardEvent) => {
                  const pas = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
                  if (!pas) return;
                  const l = feuilles();
                  const n = (i() + pas + l.length) % l.length;
                  choisir(l[n]);
                  (e.currentTarget as HTMLElement).parentElement!.querySelectorAll<HTMLElement>("[role=tab]")[n].focus();
                }}
              >
                {nom}
              </button>
            )}
          </For>
        </div>
      </Show>
    </Show>
  );
}
