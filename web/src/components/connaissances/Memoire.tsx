// L'onglet « Mémoire » : les courtes notes que tout le monde lit dans le projet
// (docs/connaissances.md § 4).

import { For, Show, createEffect, createMemo, createSignal, createUniqueId, onMount } from "solid-js";

import { champGarde } from "../../brouillons";
import { type Souvenir, TITRE_MAX, refusNote, reste, souvenirs } from "../../connaissances";
import { ilYA } from "../../quand";
import * as S from "../../schema";
import type { ProjectSync } from "../../sync";
import Icone from "../Icone";
import type { creerAvis } from "../avisCarte";
import { Bouton, Rien } from "../fichier/Outils";
import { defilerVers } from "../fichier/defiler";
import { tr } from "../../langues/langue";

export default function Memoire(props: {
  sync: ProjectSync;
  avis: ReturnType<typeof creerAvis>;
  /** Une note à montrer ; `n` change à chaque demande. */
  viser: { n: number; id: string } | null;
}) {
  const { sync, avis } = props;
  const notes = createMemo(() => souvenirs(sync.state.memoire));
  const seule = () => sync.readOnly();

  const brouillon = `memoire.${sync.projectId}`;
  const [titre, setTitre] = champGarde(`${brouillon}.titre`);
  const [texte, setTexte] = champGarde(`${brouillon}.texte`);
  // Une note commencée avant de quitter la carte se retrouve ouverte.
  const [nouvelle, setNouvelle] = createSignal(!!(titre() || texte()));
  const [corrigee, setCorrigee] = createSignal<string | null>(null);
  let boite!: HTMLDivElement;
  let liste: HTMLUListElement | undefined;
  const ligne = (id: string) => liste?.querySelector<HTMLElement>(`[data-note="${CSS.escape(id)}"]`);

  const signee = () => ({ auteur: sync.actor.name, quand: new Date().toISOString() });
  /** Une note telle qu'elle était : son auteur et sa date aussi. */
  const remettre = ({ id, ...n }: Souvenir) => sync.edit((d) => S.ecrireNote(d, id, n), tr("note « {titre} » remise", { titre: n.titre }));
  const fermerNouvelle = () => {
    setTitre("");
    setTexte("");
    setNouvelle(false);
    boite.querySelector<HTMLElement>(".conn-memoire-tete button")?.focus({ preventScroll: true });
  };
  const ajouter = (n: { titre: string; texte: string }) => {
    sync.edit((d) => S.ecrireNote(d, S.newId(), { ...n, ...signee(), epingle: false }), tr("note « {titre} » ajoutée à la mémoire", { titre: n.titre }));
    fermerNouvelle();
  };
  const finirCorrection = (id: string) => {
    setCorrigee(null);
    ligne(id)?.focus({ preventScroll: true });
  };
  const corriger = (avant: Souvenir, n: { titre: string; texte: string }) => {
    if (n.titre !== avant.titre || n.texte !== avant.texte) {
      sync.edit((d) => S.ecrireNote(d, avant.id, { ...n, ...signee(), epingle: avant.epingle }), tr("note « {titre} » corrigée", { titre: n.titre }));
      avis.dire(tr("« {titre} » est corrigée.", { titre: n.titre }), { libelle: tr("Annuler||un geste"), agir: () => remettre(avant) });
    }
    finirCorrection(avant.id);
  };
  const epingler = ({ id, ...n }: Souvenir) =>
    sync.edit((d) => S.ecrireNote(d, id, { ...n, epingle: !n.epingle }), n.epingle ? tr("note « {titre} » détachée", { titre: n.titre }) : tr("note « {titre} » épinglée", { titre: n.titre }));
  const oublier = (n: Souvenir) => {
    sync.edit((d) => S.oublierNote(d, n.id), tr("note « {titre} » oubliée", { titre: n.titre }));
    avis.dire(tr("« {titre} » est oubliée.", { titre: n.titre }), { libelle: tr("Annuler||un geste"), agir: () => remettre(n) });
  };

  createEffect(() => {
    const v = props.viser;
    if (!v) return;
    requestAnimationFrame(() => {
      const e = ligne(v.id);
      if (!e) return;
      defilerVers(liste!, e, "proche");
      e.classList.add("visee");
      e.focus({ preventScroll: true });
      e.addEventListener("animationend", () => e.classList.remove("visee"), { once: true });
    });
  });

  return (
    <div class="conn-corps conn-memoire" ref={boite}>
      <div class="conn-memoire-tete">
        <p>{tr("Ce que tous les agents du projet lisent : décisions, conventions, vocabulaire.")}</p>
        <Show when={!seule() && !nouvelle()}>
          <button class="court" onClick={() => setNouvelle(true)}>
            <Icone nom="plus" taille={14} />
            {tr("Nouvelle note")}
          </button>
        </Show>
      </div>
      <Show when={nouvelle() && !seule()}>
        <Saisie
          nom={tr("Nouvelle note")}
          titre={titre()}
          texte={texte()}
          deja={notes().length}
          onTitre={setTitre}
          onTexte={setTexte}
          onGarder={ajouter}
          onAnnuler={fermerNouvelle}
        />
      </Show>
      <Show
        when={notes().length > 0}
        fallback={
          <Show when={!nouvelle()}>
            <Rien icone="idee" titre={tr("La mémoire est vide.")}>
              <p>{tr("Écris une première note, par exemple « Les cotes sont en millimètres ». Les agents en écrivent aussi, signées de leur nom.")}</p>
            </Rien>
          </Show>
        }
      >
        <ul class="conn-notes" role="list" ref={liste}>
          {/* Par id : une note changée ailleurs garde sa ligne, et ce qu'on y corrige. */}
          <For each={notes().map((n) => n.id)}>
            {(id) => {
              let connue = notes().find((n) => n.id === id)!;
              const n = () => (connue = notes().find((x) => x.id === id) ?? connue);
              return (
                <li class="conn-note" data-note={id} tabindex="-1">
                  <Show when={corrigee() !== id} fallback={<Correction n={n()} onGarder={(c) => corriger(n(), c)} onAnnuler={() => finirCorrection(id)} />}>
                    <div class="conn-note-tete">
                      <strong>{n().titre}</strong>
                      <Show when={!seule()}>
                        <span class="conn-note-gestes">
                          <Bouton nom="epingle" libelle={tr("Épingler {titre}", { titre: n().titre })} actif={n().epingle} onClick={() => epingler(n())} />
                          <Bouton nom="crayon" libelle={tr("Corriger {titre}", { titre: n().titre })} onClick={() => setCorrigee(id)} />
                          <Bouton nom="supprimer" libelle={tr("Oublier {titre}", { titre: n().titre })} onClick={() => oublier(n())} />
                        </span>
                      </Show>
                    </div>
                    <p>{n().texte}</p>
                    <span class="conn-note-pied">
                      {n().auteur}, {ilYA(n().quand, Date.now())}
                      <Show when={n().epingle}>{" "}{tr("· épinglée, les agents n'y touchent pas")}</Show>
                    </span>
                  </Show>
                </li>
              );
            }}
          </For>
        </ul>
      </Show>
    </div>
  );
}

function Correction(props: { n: Souvenir; onGarder: (n: { titre: string; texte: string }) => void; onAnnuler: () => void }) {
  // Un agent peut la changer pendant ce temps : la saisie reste.
  const [titre, setTitre] = createSignal(props.n.titre);
  const [texte, setTexte] = createSignal(props.n.texte);
  return (
    <Saisie
      nom={tr("Corriger {titre}", { titre: props.n.titre })}
      titre={titre()}
      texte={texte()}
      onTitre={setTitre}
      onTexte={setTexte}
      onGarder={props.onGarder}
      onAnnuler={props.onAnnuler}
    />
  );
}

/** Le titre et le texte d'une note ; Ctrl+Entrée la garde, Échap abandonne. */
function Saisie(props: {
  nom: string;
  titre: string;
  texte: string;
  /** Pour une nouvelle note : combien il y en a déjà. */
  deja?: number;
  onTitre: (t: string) => void;
  onTexte: (t: string) => void;
  onGarder: (n: { titre: string; texte: string }) => void;
  onAnnuler: () => void;
}) {
  const id = createUniqueId();
  const [refus, setRefus] = createSignal<string | null>(null);
  let champ!: HTMLInputElement;
  onMount(() => champ.focus({ preventScroll: true }));
  const garder = () => {
    setRefus(refusNote(props.titre, props.texte, props.deja));
    if (!refus()) props.onGarder({ titre: props.titre.trim(), texte: props.texte.trim() });
  };
  return (
    <form
      class="conn-saisie"
      aria-label={props.nom}
      onSubmit={(e) => (e.preventDefault(), garder())}
      on:keydown={(e: KeyboardEvent) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          props.onAnnuler();
        } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
          e.preventDefault();
          garder();
        }
      }}
    >
      <label for={`${id}-titre`}>{tr("Titre")}</label>
      <input ref={champ} id={`${id}-titre`} maxLength={TITRE_MAX} value={props.titre} onInput={(e) => (setRefus(null), props.onTitre(e.currentTarget.value))} />
      <label for={`${id}-texte`}>{tr("À retenir")}</label>
      <textarea id={`${id}-texte`} rows={4} value={props.texte} onInput={(e) => (setRefus(null), props.onTexte(e.currentTarget.value))} />
      <div class="conn-saisie-pied">
        <Show when={refus()}>
          <span class="error small" role="alert">
            {refus()}
          </span>
        </Show>
        <Show when={!refus() && reste(props.texte) !== null}>
          <span class="muted small mono">{reste(props.texte)! >= 0 ? tr("reste {nombre}", { nombre: reste(props.texte) }) : tr("{nombre} de trop", { nombre: -reste(props.texte)! })}</span>
        </Show>
        <button class="court" type="button" onClick={props.onAnnuler}>{tr("Annuler")}</button>
        <button class="court primary" type="submit" title={tr("Garder (Ctrl+Entrée)")}>{tr("Garder")}</button>
      </div>
    </form>
  );
}
