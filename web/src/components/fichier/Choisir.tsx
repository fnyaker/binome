// Une carte Fichier sans fichier (docs/fichier.md § 1) : les derniers changés
// du projet, et une recherche par nom.

import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";

import { dossierDe, nomDe } from "../../code";
import { estImage } from "../../image";
import type { CodeApi } from "../../codeApi";
import type { FichierApi } from "../../fichierApi";
import { ilYA } from "../../quand";
import type { ProjectSync } from "../../sync";
import { Echec } from "../CodeDifference";
import Icone from "../Icone";
import { Rien } from "./Outils";
import { tr } from "../../langues/langue";

const CALME_MS = 200;

export default function Choisir(props: {
  sync: ProjectSync;
  code: CodeApi;
  api: FichierApi;
  /** Le fichier montré jusque-là ; absent : la carte n'en a pas encore. */
  onRetour?: () => void;
  /** Ne propose que des images (docs/images.md). */
  images?: boolean;
  onChoisir: (chemin: string) => void;
}) {
  const [recents, setRecents] = createSignal<{ chemin: string; quand: string }[] | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const chercher = props.images ? tr("Chercher une image du projet") : tr("Chercher un fichier du projet");
  /** La liste vide, avec ou sans recherche. */
  const rien = (q: string) => {
    if (q) return props.images ? tr("Aucune image ne s'appelle « {q} ».", { q }) : tr("Aucun fichier ne s'appelle « {q} ».", { q });
    return props.images ? tr("Aucune image récente.") : tr("Aucun fichier récent.");
  };
  const quoiFaire = (q: string) => {
    if (q)
      return props.images
        ? tr("Vérifie le nom, ou efface la recherche pour voir les images récentes.")
        : tr("Vérifie le nom, ou efface la recherche pour voir les fichiers récents.");
    return props.images
      ? tr("Cherche-la par son nom, ou dépose une image sur le canevas : elle entre dans le projet.")
      : tr("Ce que les agents et toi changez s'affichera ici. Tu peux aussi déposer un fichier sur le canevas.");
  };
  const garder = (chemin: string) => !props.images || estImage(chemin);
  const [q, setQ] = createSignal("");
  const [trouves, setTrouves] = createSignal<string[] | null>(null);
  const seule = () => props.sync.readOnly();
  const lire = async () => {
    setErreur(null);
    try {
      setRecents((await props.api.recents()).filter((r) => garder(r.chemin)));
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  onMount(lire);
  onCleanup(props.sync.surCode(() => void lire()));
  const [essai, setEssai] = createSignal(0);
  createEffect(
    on([q, essai], ([texte]) => {
      const mot = texte.trim();
      setErreur(null);
      if (!mot) return setTrouves(null);
      let perime = false;
      const t = setTimeout(async () => {
        try {
          const r = await props.code.chercher(mot, false);
          if (!perime) setTrouves(r.noms.filter(garder));
        } catch (e) {
          if (!perime) setErreur((e as Error).message);
        }
      }, CALME_MS);
      onCleanup(() => {
        perime = true;
        clearTimeout(t);
      });
    }, { defer: true }),
  );
  const liste = createMemo((): { chemin: string; quand?: string }[] => (q().trim() ? (trouves()?.map((chemin) => ({ chemin })) ?? []) : (recents() ?? [])));

  let boite!: HTMLDivElement;
  let champ!: HTMLInputElement;
  // Rouvert pour changer de fichier : on tape tout de suite.
  onMount(() => props.onRetour && champ.focus({ preventScroll: true }));
  const lignes = () => [...boite.querySelectorAll<HTMLElement>("button.code-ligne")];
  const touche = (e: KeyboardEvent) => {
    if (e.key === "Enter" && e.target === champ) {
      const premier = q().trim() && trouves()?.[0];
      if (premier) props.onChoisir(premier);
      return;
    }
    if (e.key === "Escape") {
      if (q()) setQ("");
      else if (props.onRetour) props.onRetour();
      else return;
      return e.preventDefault();
    }
    const pas = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!pas) return;
    e.preventDefault();
    const l = lignes();
    const i = l.indexOf(document.activeElement as HTMLElement) + pas;
    (i < 0 ? champ : l[Math.min(i, l.length - 1)])?.focus();
  };

  return (
    <Show
      when={!seule()}
      fallback={
        <Rien icone="document" titre={tr("Cette carte n'a pas de fichier.")}>
          <p>{tr("Le projet est en lecture seule : personne ne peut en choisir un d'ici.")}</p>
        </Rien>
      }
    >
      <div class="fichier-choisir" ref={(e) => {
        boite = e;
        e.addEventListener("keydown", touche);
      }}>
        <div class="code-recherche">
          <span class="code-champ">
            <Icone nom="recherche" taille={14} />
            <input
              ref={champ}
              type="search"
              aria-label={chercher}
              placeholder={chercher}
              value={q()}
              onInput={(e) => setQ(e.currentTarget.value)}
            />
          </span>
          <Show when={props.onRetour}>
            {(retour) => (
              <button class="court" onClick={() => retour()()}>{tr("Annuler")}</button>
            )}
          </Show>
        </div>
        <div class="code-liste">
          <Show when={erreur()}>{(e) => <Echec texte={e()} onReessayer={() => (q().trim() ? setEssai((n) => n + 1) : void lire())} />}</Show>
          <Show when={!q().trim() && liste().length > 0}>
            <h4 class="etiquette">{tr("Changés récemment")}</h4>
          </Show>
          <For each={liste()}>
            {(r) => (
              <button class="code-ligne" title={r.chemin} onClick={() => props.onChoisir(r.chemin)}>
                <Icone nom="document" taille={15} />
                <span class="code-nom">{nomDe(r.chemin)}</span>
                <span class="code-dossier">
                  <bdi>{dossierDe(r.chemin)}</bdi>
                </span>
                <Show when={r.quand}>{(d) => <time class="code-mention" datetime={d()}>{ilYA(d(), Date.now())}</time>}</Show>
              </button>
            )}
          </For>
          <Show when={!erreur() && liste().length === 0}>
            <Show when={q().trim() ? trouves() : recents()} fallback={<p class="code-attente">{q().trim() ? tr("Recherche…") : tr("Chargement…")}</p>}>
              <Rien icone="document" titre={rien(q().trim())}>
                <p>{quoiFaire(q().trim())}</p>
              </Rien>
            </Show>
          </Show>
        </div>
      </div>
    </Show>
  );
}
