// La carte Navigateur (docs/navigateur.md) : le vrai navigateur que pilotent
// les agents, en direct. L'humain peut prendre la main, puis la rendre.

import { For, type JSX, Show, createSignal, onCleanup, onMount } from "solid-js";

import { TAILLES } from "../apercu";
import { nomInstance } from "../fils";
import {
  type EtatNavigateurs,
  type Geste,
  dire,
  gesteClavier,
  parDefaut,
  pointDansLaPage,
  suivre,
  urlNavigateur,
} from "../navigateur";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import ActionsCarte from "./ActionsCarte";
import Icone from "./Icone";
import "../navigateur.css";
import { tr } from "../langues/langue";

/** La souris bouge plus vite que la page ne se redessine. */
const MOUVEMENT_MS = 40;

export default function NavigateurVue(props: {
  sync: ProjectSync;
  agents: AgentNomme[];
  onReglages: () => void;
  /** Comme pour les autres cartes : voir CarteVue. */
  entete: (actions: JSX.Element) => JSX.Element;
  onSupprimer?: () => void;
  repliees?: boolean;
  agrandie?: boolean;
  onAgrandir?: () => void;
  onPleinEcran?: () => void;
}) {
  const [etat, setEtat] = createSignal<EtatNavigateurs | null>(null);
  const [liee, setLiee] = createSignal(true);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [choisi, setChoisi] = createSignal<string | null>(null);
  /** L'adresse en cours de saisie ; `null` : celle de la page. */
  const [saisie, setSaisie] = createSignal<string | null>(null);
  let toile: HTMLCanvasElement | undefined;
  let clavier: HTMLTextAreaElement | undefined;

  const vu = () => etat()?.vu ?? null;
  const humain = () => vu()?.humain ?? false;
  const nomDe = (id: string) => nomInstance(props.agents, props.sync.chat().channels, id);
  const agent = () => choisi() ?? parDefaut(props.agents, vu()?.agent ?? null);

  const lien = suivre(urlNavigateur(props.sync.projectId), {
    etat: setEtat,
    erreur: setErreur,
    liee: setLiee,
    image: (i) => void dessiner(i),
  });
  onCleanup(() => lien.fermer());
  const faire = (g: Geste) => {
    setErreur(null);
    lien.dire(g);
  };

  /** Seule la dernière image compte : une image lente ne passe pas devant. */
  let derniere = 0;
  const dessiner = async (i: Blob) => {
    const rang = ++derniere;
    const image = await createImageBitmap(i).catch(() => null);
    if (!image) return;
    if (toile && rang === derniere) {
      if (toile.width !== image.width) toile.width = image.width;
      if (toile.height !== image.height) toile.height = image.height;
      toile.getContext("2d")?.drawImage(image, 0, 0);
    }
    image.close();
  };

  const sans = (e: Event) => e.stopPropagation();
  const regarder = (id: string) => {
    setChoisi(id);
    setSaisie(null);
    faire({ type: "voir", agent: id });
  };
  const aller = (e: Event) => {
    e.preventDefault();
    const adresse = (saisie() ?? vu()?.adresse ?? "").trim();
    if (!adresse) return;
    faire({ type: "aller", agent: agent(), adresse });
    setSaisie(null);
  };
  const main = (prendre: boolean) => {
    faire({ type: "main", prendre, nom: props.sync.actor.name });
    if (prendre) clavier?.focus();
  };

  const point = (e: MouseEvent) => {
    const v = vu();
    if (!humain() || !v || !toile) return null;
    return pointDansLaPage(toile.getBoundingClientRect(), v.taille, e.clientX, e.clientY);
  };
  const appuyer = (e: PointerEvent, genre: "appuie" | "relache") => {
    if (!humain()) return;
    e.stopPropagation();
    if (e.button !== 0) return;
    const p = point(e);
    if (p) lien.dire({ type: "souris", genre, ...p, clics: clics(e, genre) });
  };
  /** Deux appuis proches font un double clic. */
  let dernier = { quand: 0, x: 0, y: 0, nombre: 0 };
  const clics = (e: PointerEvent, genre: "appuie" | "relache") => {
    if (genre === "relache") return dernier.nombre;
    const proche =
      e.timeStamp - dernier.quand < 400 && Math.hypot(e.clientX - dernier.x, e.clientY - dernier.y) < 8;
    dernier = { quand: e.timeStamp, x: e.clientX, y: e.clientY, nombre: proche ? dernier.nombre + 1 : 1 };
    return dernier.nombre;
  };
  let bouge = 0;
  const bouger = (e: PointerEvent) => {
    if (e.timeStamp - bouge < MOUVEMENT_MS) return;
    bouge = e.timeStamp;
    const p = point(e);
    if (p) lien.dire({ type: "souris", genre: "bouge", ...p });
  };
  const rouler = (e: WheelEvent) => {
    // Pincer (Ctrl) zoome le canevas.
    const p = e.ctrlKey || e.metaKey ? null : point(e);
    if (!p) return;
    // La molette fait défiler la page, pas le canevas.
    e.preventDefault();
    e.stopPropagation();
    lien.dire({ type: "souris", genre: "roule", ...p, dx: e.deltaX, dy: e.deltaY });
  };
  onMount(() => clavier!.addEventListener("wheel", rouler, { passive: false }));
  const taper = (e: KeyboardEvent) => {
    e.stopPropagation();
    if (!humain()) return;
    const nom = gesteClavier(e);
    if (nom === null) return;
    e.preventDefault();
    if (nom === "sortir") clavier?.blur();
    else lien.dire({ type: "touche", nom });
  };
  /** Ce qui s'est composé ou collé dans le champ part d'un bloc. */
  const verser = (compose: boolean) => {
    if (compose || !clavier?.value) return;
    lien.dire({ type: "texte", texte: clavier.value });
    clavier.value = "";
  };

  return (
    <>
      {props.entete(
        <ActionsCarte
          onReglages={props.onReglages}
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div class="carte-corps navigateur" classList={{ humain: humain() }}>
        <div class="carte-marques" onPointerDown={sans}>
          <span class="carte-marque" classList={{ danger: !liee() || vu()?.injoignable }} role="status">
            {liee() ? dire(vu(), nomDe(vu()?.agent ?? "")) : tr("Reconnexion…")}
          </span>
          <Show when={(etat()?.ouverts.length ?? 0) > 1}>
            <select
              class="navigateur-agents"
              aria-label={tr("Navigateur montré")}
              value={vu()?.agent ?? ""}
              onChange={(e) => regarder(e.currentTarget.value)}
            >
              <For each={etat()!.ouverts}>{(id) => <option value={id}>{nomDe(id)}</option>}</For>
            </select>
          </Show>
          <span class="navigateur-commandes">
            <Show when={vu()}>
              <button class="carte-marque" aria-pressed={humain() ? "true" : "false"} onClick={() => main(!humain())}>
                {humain() ? tr("Rendre la main") : tr("Prendre la main")}
              </button>
              <button
                class="carte-marque"
                title={tr("Ferme ce navigateur et oublie ses cookies et ses connexions")}
                onClick={() => faire({ type: "fermer" })}
              >{tr("Fermer")}</button>
            </Show>
          </span>
        </div>

        <form class="navigateur-barre" onPointerDown={sans} onSubmit={aller}>
          <Show
            when={vu()}
            fallback={
              <select aria-label={tr("Pour quel agent")} value={agent()} onChange={(e) => setChoisi(e.currentTarget.value)}>
                <For each={props.agents}>{(a) => <option value={a.id}>{a.name}</option>}</For>
              </select>
            }
          >
            <button type="button" class="icon" disabled={!humain()} onClick={() => faire({ type: "retour" })} aria-label={tr("Page précédente")} title={tr("Page précédente")}>
              <Icone nom="retour" taille={16} />
            </button>
            <button type="button" class="icon" disabled={!humain()} onClick={() => faire({ type: "avancer" })} aria-label={tr("Page suivante")} title={tr("Page suivante")}>
              <Icone nom="avancer" taille={16} />
            </button>
            <button type="button" class="icon" disabled={!humain()} onClick={() => faire({ type: "recharger" })} aria-label={tr("Recharger la page")} title={tr("Recharger la page")}>
              <Icone nom="recharger" taille={16} />
            </button>
          </Show>
          <input
            type="text"
            inputmode="url"
            autocapitalize="off"
            spellcheck={false}
            aria-label={tr("Adresse")}
            placeholder={tr("exemple.fr ou localhost:5173")}
            value={saisie() ?? vu()?.adresse ?? ""}
            onInput={(e) => setSaisie(e.currentTarget.value)}
          />
          <button class="small" title={tr("Aller à cette adresse autorise ce site et te donne la main")}>{tr("Aller")}</button>
          <Show when={vu()}>
            <select
              aria-label={tr("Taille de l'écran")}
              disabled={!humain()}
              value={vu()!.taille.nom}
              onChange={(e) => faire({ type: "taille", nom: e.currentTarget.value })}
            >
              <For each={TAILLES}>{(t) => <option value={t.id}>{t.libelle}</option>}</For>
            </select>
          </Show>
        </form>

        <Show when={(vu()?.onglets.length ?? 0) > 1}>
          <div class="navigateur-onglets" role="group" aria-label={tr("Onglets")} onPointerDown={sans}>
            <For each={vu()!.onglets}>
              {(o) => (
                <span>
                  <button
                    class="small"
                    aria-pressed={o.actif ? "true" : "false"}
                    disabled={!humain()}
                    title={o.titre}
                    onClick={() => faire({ type: "onglet", id: o.id })}
                  >
                    {o.titre || tr("Sans titre")}
                  </button>
                  <button
                    class="icon"
                    disabled={!humain()}
                    aria-label={tr("Fermer l'onglet {titre}", { titre: o.titre })}
                    onClick={() => faire({ type: "fermerOnglet", id: o.id })}
                  >
                    <Icone nom="fermer" taille={16} />
                  </button>
                </span>
              )}
            </For>
          </div>
        </Show>

        <Show when={erreur()}>
          <p class="carte-erreurs small" role="alert">
            {erreur()}
          </p>
        </Show>
        <Show when={vu()?.question != null}>
          <div class="navigateur-avis" role="alertdialog" aria-label={tr("Question de la page")} onPointerDown={sans}>
            <span>{tr("La page demande : « {question} »", { question: vu()!.question })}</span>
            <button class="small primary" onClick={() => faire({ type: "repondre", accepter: true })}>{tr("Accepter")}</button>
            <button class="small" onClick={() => faire({ type: "repondre", accepter: false })}>{tr("Refuser")}</button>
          </div>
        </Show>
        <Show when={(vu()?.bloques.length ?? 0) > 0}>
          <div class="navigateur-avis" onPointerDown={sans}>
            <span class="small muted" title={vu()!.bloques.join(", ")}>{tr("Bloqués par tes règles réseau : {bloques}", { bloques: vu()!.bloques.join(", ") })}</span>
            <button class="small" onClick={() => faire({ type: "autoriser", domaines: vu()!.bloques })}>{tr("Autoriser et recharger")}</button>
          </div>
        </Show>

        <div class="navigateur-scene">
          <Show when={etat() && !vu()}>
            <div class="carte-figee">
              <p>{tr("Aucun navigateur n'est ouvert.")}</p>
              <p class="small">{tr("Demande à un agent d'essayer un site, ou donne une adresse ci-dessus. Tu verras ici ce qu'il fait, et tu pourras prendre la main.")}</p>
            </div>
          </Show>
          <canvas ref={toile} hidden={!vu()} role="img" aria-label={tr("Page : {valeur}", { valeur: vu()?.titre || vu()?.adresse || "" })} />
          <textarea
            ref={clavier}
            class="navigateur-mains"
            hidden={!vu()}
            readOnly={!humain()}
            tabIndex={humain() ? 0 : -1}
            autocapitalize="off"
            autocomplete="off"
            spellcheck={false}
            aria-label={tr("Clavier et souris dans la page (Maj+Échap pour en sortir)")}
            onPointerDown={(e) => appuyer(e, "appuie")}
            onPointerUp={(e) => appuyer(e, "relache")}
            onPointerMove={bouger}
            onKeyDown={taper}
            onInput={(e) => verser(e.isComposing)}
            onCompositionEnd={() => verser(false)}
          />
        </div>
      </div>
    </>
  );
}
