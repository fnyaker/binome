// La palette (docs/reperes.md § 1) : Ctrl+K, un champ, et tout ce qu'on peut
// faire, ouvrir ou retrouver. Ce qu'elle propose vient d'actions.ts ; le
// classement, de palette.ts.

import { For, Show, createEffect, createMemo, createResource, createSignal, createUniqueId, onCleanup, onMount } from "solid-js";

import { type Entree, actionsOffertes, lieuxOfferts, offrir, projetOffert } from "../actions";
import { type Settings, type Theme, api } from "../api";
import { type Resultat, SOURCES, creerChercheur, morceaux, placeDe } from "../connaissances";
import { connaissancesApi } from "../connaissancesApi";
import { liaisonDe, ouvrirSource, raisonFermee } from "../liaisonCode";
import { moi } from "../moi";
import { classer, depart, entreesReglages, ligneVers, lireMemoire, lireSaisie, noterUsage, poidsDe, veutPalette } from "../palette";
import { avecTouches, combinaisonsPour, regles, suivreRegles, touchesVues } from "../raccourcis";
import { retours } from "../retours";
import { rubriquesApplication } from "../rubriques";
import { champActif } from "../saisie";
import { applyTheme, cachedTheme } from "../settings";
import type { ProjectSync } from "../sync";
import { ariaDe } from "../touches";
import { dite } from "../touches-dites";
import Icone from "./Icone";
import Modal from "./Modal";
import "../palette.css";
import { tr, trn } from "../langues/langue";

/** Ce que montre un groupe : la suite se trouve en écrivant un mot de plus. */
const MAX = { actions: 6, lieux: 8, contenu: 8 };
/** Une lettre seule trouve tout le projet. */
const CONTENU_DES = 2;

const [ouverte, setOuverte] = createSignal(false);
export const ouvrirPalette = () => setOuverte(true);

/** Les rubriques et les réglages de l'application, ceux que cet appareil peut voir. */
export const reglagesApplication = (ouvrir: (nom: string) => void): Entree[] =>
  entreesReglages("reglages", tr("Réglages"), rubriquesApplication(moi().proprietaire), ouvrir);

/** Le bouton « Chercher », avec son raccourci. */
export function BoutonPalette(props: { court?: boolean }) {
  return (
    <button
      classList={{ "palette-bouton": !props.court, icon: props.court }}
      aria-label={tr("Chercher et agir")}
      aria-keyshortcuts={ariaDe(combinaisonsPour("palette")[0] ?? "")}
      title={avecTouches(tr("Chercher et agir"), "palette")}
      onClick={ouvrirPalette}
    >
      <Icone nom="recherche" taille={props.court ? 22 : 16} />
      <Show when={!props.court}>
        <span>{tr("Chercher")}</span>
        <kbd>{touchesVues("palette")}</kbd>
      </Show>
    </button>
  );
}

export default function Palette(props: { projet: string | null; onProjet: (id: string) => void }) {
  suivreRegles();
  const onKey = (e: KeyboardEvent) => {
    if (!veutPalette(e, regles(), champActif())) return;
    // Une autre fenêtre est ouverte : la palette mènerait ailleurs, derrière elle.
    if (!ouverte() && document.querySelector('[role="dialog"]')) return;
    e.preventDefault();
    if (ouverte()) fermer?.();
    else ouvrirPalette();
  };
  let fermer: (() => void) | undefined;
  const [echec, setEchec] = createSignal<string | null>(null);
  const theme = (t: Theme) => ({
    si: () => cachedTheme() !== t,
    agir: async () => {
      const avant = cachedTheme();
      applyTheme(t);
      try {
        await api.saveSettings({ ...(await api.settings()), theme: t });
      } catch (e) {
        applyTheme(avant);
        setEchec(tr("Le thème ne s'enregistre pas : {erreur}", { erreur: (e as Error).message }));
      }
    },
  });
  offrir({ gestes: { themeEncre: theme("encre"), themePapier: theme("papier"), themeSysteme: theme("system") } });
  onMount(() => window.addEventListener("keydown", onKey));
  onCleanup(() => window.removeEventListener("keydown", onKey));
  return (
    <>
      <Show when={ouverte()}>
        <Fenetre projet={props.projet} onProjet={props.onProjet} surFermeture={(f) => (fermer = f)} onClose={() => setOuverte(false)} />
      </Show>
      <Show when={echec()}>
        {(t) => (
          <div class="closed-banner palette-echec" role="alert">
            {t()}
            <button class="icon" aria-label={tr("Fermer l'avis")} onClick={() => setEchec(null)}>
              <Icone nom="fermer" taille={14} />
            </button>
          </div>
        )}
      </Show>
    </>
  );
}

interface Groupe {
  nom: string;
  entrees: Entree[];
}

function Fenetre(props: {
  projet: string | null;
  onProjet: (id: string) => void;
  surFermeture: (fermer: () => void) => void;
  onClose: () => void;
}) {
  const base = createUniqueId();
  const maintenant = Date.now();
  const memoire = lireMemoire();
  const poids = poidsDe(memoire, maintenant);
  const sync = projetOffert();
  const [reglages] = createResource<Settings | null>(() => api.settings().catch(() => null));
  const [projets] = createResource(() => api.listProjects().catch(() => []));
  const [saisie, setSaisie] = createSignal("");
  const lue = createMemo(() => lireSaisie(saisie()));

  const actions = createMemo(() => actionsOffertes(reglages() ?? null));
  const lieux = createMemo(() => [
    ...lieuxOfferts(),
    ...(projets() ?? []).map(
      (p): Entree => ({
        cle: `projet:${p.id}`,
        nom: p.name,
        icone: "dossier",
        detail: p.archived ? tr("Projet archivé") : tr("Projet"),
        ici: p.id === props.projet,
        agir: () => props.onProjet(p.id),
      }),
    ),
  ]);

  // ---- Dans le contenu -------------------------------------------------------

  const contenu = sync ? creerContenu(sync, () => (lue().actionsSeules ? "" : lue().texte)) : null;

  // ---- Ce qui s'affiche ------------------------------------------------------

  const groupes = createMemo((): Groupe[] => {
    const { texte, actionsSeules } = lue();
    if (actionsSeules) return [{ nom: tr("Actions"), entrees: classer(actions(), texte, poids) }];
    if (!texte) {
      const d = depart(actions(), lieux(), memoire, maintenant);
      return [
        { nom: tr("Ouverts récemment"), entrees: d.lieux },
        { nom: tr("Actions"), entrees: d.actions },
      ];
    }
    const ou = classer(lieux(), texte, poids).slice(0, MAX.lieux);
    return [
      { nom: tr("Actions"), entrees: classer(actions(), texte, poids).slice(0, MAX.actions) },
      { nom: tr("Aller à"), entrees: ou },
      {
        nom: tr("Dans le contenu"),
        // Déjà trouvé par son nom, juste au-dessus.
        entrees: (contenu?.entrees() ?? []).filter((c) => !ou.some((l) => contenu!.meme(c.cle, l.cle))).slice(0, MAX.contenu),
      },
    ];
  });
  const visibles = createMemo(() => groupes().filter((g) => g.entrees.length > 0));
  const lignes = createMemo(() => visibles().flatMap((g) => g.entrees));
  // Choisie par sa clé : des résultats qui arrivent dessous ne la bougent pas.
  const [choisie, setChoisie] = createSignal<string | null>(null);
  const rang = createMemo(() => Math.max(0, lignes().findIndex((l) => l.cle === choisie())));
  const idLigne = (i: number) => `${base}-l${i}`;
  let liste!: HTMLDivElement;
  createEffect(() => {
    if (rang() === 0) liste.scrollTop = 0;
    else document.getElementById(idLigne(rang()))?.scrollIntoView({ block: "nearest" });
  });

  const [refus, setRefus] = createSignal<string | null>(null);
  const agir = (e: Entree) => {
    const r = contenu?.resultat(e.cle);
    if (r) {
      const raison = raisonFermee(sync!, r);
      if (raison) return void setRefus(raison);
    } else noterUsage(e.cle, Date.now());
    props.onClose();
    // Sur téléphone, la fenêtre a son entrée dans l'historique : elle part d'abord.
    retours.apres(e.agir);
  };
  const touche = (e: KeyboardEvent) => {
    if (e.isComposing) return;
    if (e.key === "Enter") {
      e.preventDefault();
      const l = lignes()[rang()];
      // Une frappe plus rapide que la réponse n'ouvre pas le résultat d'avant.
      if (l && !(contenu?.occupe() && contenu.resultat(l.cle))) agir(l);
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const vers = ligneVers(rang(), e.key, lignes().length);
    if (vers === null) return;
    e.preventDefault();
    setChoisie(lignes()[vers].cle);
  };

  const enCours = () => !!contenu?.occupe() || projets.loading;
  const Ligne = (p: { e: Entree }) => {
    const i = createMemo(() => lignes().indexOf(p.e));
    const r = () => contenu?.resultat(p.e.cle);
    return (
      <div
        id={idLigne(i())}
        role="option"
        class="palette-ligne"
        aria-selected={rang() === i()}
        // La souris choisit quand elle bouge, pas quand la liste passe sous elle.
        onPointerMove={() => setChoisie(p.e.cle)}
        // Le champ garde le focus.
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => agir(p.e)}
      >
        <Icone nom={p.e.icone} />
        <span class="palette-nom">{p.e.nom}</span>
        <Show when={p.e.detail}>
          <span class="palette-detail">{p.e.detail}</span>
        </Show>
        <Show when={p.e.touches}>
          <kbd>{dite(p.e.touches!)}</kbd>
        </Show>
        <Show when={r()}>
          {(r) => (
            <span class="palette-extrait">
              <For each={morceaux(r().extrait, r().marques)}>{(m) => (m.marque ? <mark>{m.texte}</mark> : <>{m.texte}</>)}</For>
            </span>
          )}
        </Show>
      </div>
    );
  };

  return (
    <Modal
      title={tr("Chercher et agir")}
      onClose={props.onClose}
      tete={(fermer) => {
        props.surFermeture(fermer);
        return (
          <div class="palette-tete">
            <Icone nom="recherche" taille={20} />
            <input
              autofocus
              type="text"
              role="combobox"
              aria-label={tr("Chercher ou agir")}
              aria-expanded="true"
              aria-controls={`${base}-liste`}
              aria-autocomplete="list"
              aria-activedescendant={lignes().length > 0 ? idLigne(rang()) : undefined}
              placeholder={sync ? tr("Une action, une carte, un mot") : tr("Une action, un projet")}
              autocomplete="off"
              autocapitalize="off"
              spellcheck={false}
              enterkeyhint="go"
              value={saisie()}
              onInput={(e) => {
                setSaisie(e.currentTarget.value);
                setChoisie(null);
                setRefus(null);
              }}
              onKeyDown={touche}
            />
            <button class="icon" title={tr("Fermer (Échap)")} aria-label={tr("Fermer")} onClick={fermer}>
              <Icone nom="fermer" />
            </button>
          </div>
        );
      }}
    >
      <div class="palette">
        <div ref={liste} class="palette-liste" id={`${base}-liste`} role="listbox" aria-label={tr("Résultats")} aria-busy={enCours()}>
          <For each={[tr("Ouverts récemment"), tr("Actions"), tr("Aller à"), tr("Dans le contenu")]}>
            {(nom) => {
              const entrees = createMemo(() => visibles().find((g) => g.nom === nom)?.entrees ?? []);
              const parCle = createMemo(() => new Map(entrees().map((e) => [e.cle, e])));
              return (
                <Show when={entrees().length > 0}>
                  <div role="group" aria-label={nom}>
                    <div class="etiquette palette-groupe" aria-hidden="true">
                      {nom}
                    </div>
                    {/* Par clé : le projet qui change ne remplace pas la ligne sous le doigt. */}
                    <For each={[...parCle().keys()]}>
                      {(cle) => {
                        const e = createMemo((avant: Entree) => parCle().get(cle) ?? avant, parCle().get(cle)!);
                        return <Ligne e={e()} />;
                      }}
                    </For>
                  </div>
                </Show>
              );
            }}
          </For>
        </div>
        <Show when={lignes().length === 0 && lue().texte && !enCours()}>
          <p class="palette-rien">{tr("Rien trouvé pour « {texte} ».", { texte: lue().texte })}</p>
        </Show>
        <Show when={refus() ?? contenu?.echec()}>
          {(t) => (
            <p class="palette-avis error" role="alert">
              {t()}
            </p>
          )}
        </Show>
        <Show when={contenu?.eteinte() && lue().texte && !lue().actionsSeules}>
          <p class="palette-avis">
            {tr("La recherche dans le contenu est éteinte.")}
            <button
              class="small"
              onClick={() => {
                props.onClose();
                retours.apres(() => liaisonDe(sync!).regler(tr("Recherche dans le projet")));
              }}
            >{tr("Ouvrir le réglage")}</button>
          </p>
        </Show>
        <div class="palette-pied">
          <span role="status">{enCours() ? tr("Recherche…") : lue().texte ? trn(lignes().length, "{n} résultat", "{n} résultats") : ""}</span>
          <span class="palette-aide">
            <kbd>{tr("Entrée||touche")}</kbd> {tr("ouvrir")} <kbd>&gt;</kbd> {tr("actions seules")}
          </span>
        </div>
      </div>
    </Modal>
  );
}

/** La recherche des connaissances, au fil de la frappe. */
function creerContenu(sync: ProjectSync, question: () => string) {
  const [resultats, setResultats] = createSignal<Resultat[]>([]);
  const [occupe, setOccupe] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);
  const api = connaissancesApi(sync.projectId);
  // Éteinte, elle ne se demande pas ; sans réponse, la recherche dira pourquoi.
  const [etat, { mutate, refetch }] = createResource(() => api.etat().catch(() => null));
  // Le réglage peut changer pendant que la palette est ouverte.
  onCleanup(sync.surConnaissances((m) => void mutate(m.etat)));
  const eteinte = () => etat.latest?.actif === false;
  const chercheur = creerChercheur({
    chercher: api.chercher,
    debut: () => setOccupe(true),
    fin: (r) => {
      setResultats(r.resultats);
      setEchec(null);
      setOccupe(false);
    },
    echec: (texte) => {
      setResultats([]);
      setEchec(texte);
      // Éteinte à l'instant, peut-être.
      void refetch();
      setOccupe(false);
    },
  });
  onCleanup(chercheur.arreter);
  createEffect(() => {
    if (question().length >= CONTENU_DES && !eteinte()) return chercheur.demander(question(), []);
    chercheur.arreter();
    setResultats([]);
    setOccupe(false);
    setEchec(null);
  });
  const cle = (r: Resultat) => `contenu:${r.ref}`;
  const parCle = createMemo(() => new Map(resultats().map((r) => [cle(r), r])));
  const entrees = createMemo(() =>
    resultats().map((r): Entree => ({
      cle: cle(r),
      nom: r.titre || r.ref,
      icone: SOURCES.find((s) => s.type === r.type)?.icone ?? "document",
      detail: placeDe(r, sync.state, sync.chat()),
      agir: () => ouvrirSource(sync, r),
    })),
  );
  const resultat = (c: string) => parCle().get(c);
  /** Ce résultat est cet endroit, ou la tuile du sous-canevas où il mène. */
  const meme = (c: string, lieu: string) => {
    const { cible } = resultat(c)!;
    return !!cible && [cible, sync.state.elements[cible]?.target].some((id) => id && lieu.endsWith(`/${id}`));
  };
  return { entrees, occupe, echec, eteinte, resultat, meme };
}
