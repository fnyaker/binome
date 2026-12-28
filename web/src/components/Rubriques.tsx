import { For, type JSX, Show, createSignal, createUniqueId, onCleanup, onMount } from "solid-js";

import { doigt, etroite } from "../ecran";
import { type Retour, retours } from "../retours";
import { type Rubrique, type Trouvaille, chercher, voisine } from "../rubriques";
import Icone from "./Icone";

import "../reglages.css";
import { tr } from "../langues/langue";

/** Temps laissé à un panneau pour lire ses données et montrer un réglage. */
const PATIENCE = 2000;

/** Le corps d'une fenêtre de réglages : la liste des rubriques et la recherche
 * à gauche, la rubrique ouverte à droite, qui défile seule. En vue étroite, la
 * liste d'abord, puis la rubrique en pleine largeur (docs/theme.md). */
export default function Rubriques(props: {
  /** Le nom de la liste, pour un lecteur d'écran. */
  nom: string;
  rubriques: Rubrique[];
  /** À droite du titre du panneau : « Enregistré automatiquement. » */
  etat?: JSX.Element;
  /** Au-dessus du panneau : l'erreur du dernier enregistrement. */
  erreur?: JSX.Element;
  /** Le réglage, sinon la rubrique, à montrer en ouvrant. */
  depart?: string;
  /** `montrer` mène à un réglage d'une autre rubrique. */
  children: (id: string, montrer: (reglage: string) => void) => JSX.Element;
}) {
  const base = createUniqueId();
  const [active, setActive] = createSignal(props.rubriques[0].id);
  // En vue étroite seulement : la rubrique est ouverte par-dessus la liste.
  const [ouverte, setOuverte] = createSignal(false);
  const [saisie, setSaisie] = createSignal("");
  const trouves = () => chercher(props.rubriques, saisie());
  const rubrique = () => props.rubriques.find((r) => r.id === active())!;
  let panneau!: HTMLDivElement;
  let attente: ReturnType<typeof setTimeout> | undefined;
  // Sur téléphone, le bouton retour du navigateur ramène à la liste.
  let retour: Retour | null = null;
  onCleanup(() => {
    clearTimeout(attente);
    retour?.retirer();
  });

  const onglet = (id: string) => document.getElementById(`${base}-onglet-${id}`);
  const ouvrir = (id: string) => {
    clearTimeout(attente);
    setActive(id);
    if (etroite() && !ouverte()) retour = retours.ouvrir(aLaListe);
    setOuverte(true);
    panneau.scrollTop = 0;
    if (etroite()) panneau.focus({ preventScroll: true });
  };
  const aLaListe = () => {
    retour = null;
    setOuverte(false);
    onglet(active())?.focus();
  };
  const revenir = () => (retour ? retour.fermer() : aLaListe());

  /** Montre un réglage du panneau, dès que ses données l'y ont mis. */
  const montrer = (nom: string, fin = Date.now() + PATIENCE) => {
    const e = [...panneau.querySelectorAll<HTMLElement>("[data-reglage], [data-groupe]")].find(
      (x) => x.dataset.reglage === nom || x.dataset.groupe === nom,
    );
    if (!e) {
      if (Date.now() < fin) attente = setTimeout(() => montrer(nom, fin), 50);
      return;
    }
    e.scrollIntoView({ block: "center" });
    e.classList.add("trouve");
    e.addEventListener("animationend", () => e.classList.remove("trouve"), { once: true });
    // Au doigt, prendre le focus ouvrirait le clavier.
    if (!doigt()) e.querySelector<HTMLElement>("input, select, textarea, button")?.focus({ preventScroll: true });
  };
  const aller = (t: Trouvaille) => {
    setSaisie("");
    ouvrir(t.rubrique.id);
    if (t.reglage === null) onglet(t.rubrique.id)?.focus();
    else montrer(t.reglage);
  };
  const mener = (reglage: string | undefined) => {
    const rubrique = props.rubriques.find((r) => r.reglages.some((x) => x.nom === reglage));
    if (rubrique) aller({ rubrique, reglage: reglage! });
    return rubrique !== undefined;
  };
  onMount(() => {
    if (mener(props.depart)) return;
    const entiere = props.rubriques.find((r) => r.nom === props.depart);
    if (entiere) aller({ rubrique: entiere, reglage: null });
  });

  return (
    <div class="rubriques" data-ouverte={ouverte()}>
      <div class="rubriques-liste">
        <div class="rubriques-recherche">
          <Icone nom="recherche" taille={16} />
          <input
            type="search"
            aria-label={tr("Chercher un réglage")}
            placeholder={tr("Chercher un réglage")}
            value={saisie()}
            onInput={(e) => setSaisie(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && trouves().length > 0) {
                // La touche ne va pas au contrôle qui prend le focus.
                e.preventDefault();
                aller(trouves()[0]);
              }
              // Échap vide d'abord la recherche ; la fenêtre ne se ferme qu'ensuite.
              if (e.key !== "Escape" || saisie() === "") return;
              e.preventDefault();
              setSaisie("");
            }}
          />
        </div>
        <div class="rubriques-onglets" role="tablist" aria-orientation="vertical" aria-label={props.nom} hidden={saisie().trim() !== ""}>
          <For each={props.rubriques}>
            {(r) => (
              <button
                role="tab"
                id={`${base}-onglet-${r.id}`}
                data-rubrique={r.id}
                aria-selected={active() === r.id}
                aria-controls={`${base}-panneau`}
                tabindex={active() === r.id ? 0 : -1}
                onClick={() => ouvrir(r.id)}
                onKeyDown={(e) => {
                  const suivante = voisine(props.rubriques.map((x) => x.id), r.id, e.key);
                  if (suivante === null) return;
                  e.preventDefault();
                  // En vue étroite, la flèche parcourt la liste sans l'ouvrir.
                  setActive(suivante);
                  onglet(suivante)?.focus();
                }}
              >
                <Icone nom={r.icone} />
                <span>{r.nom}</span>
                <span class="rubrique-suite">
                  <Icone nom="chevron" taille={16} />
                </span>
              </button>
            )}
          </For>
        </div>
        <Show when={saisie().trim() !== ""}>
          <ul class="rubriques-trouves" aria-label={tr("Réglages trouvés")}>
            <For each={trouves()} fallback={<li class="muted small">{tr("Aucun réglage ne correspond à « {saisie} ».", { saisie: saisie().trim() })}</li>}>
              {(t) => (
                <li>
                  <button onClick={() => aller(t)}>
                    <Icone nom={t.rubrique.icone} />
                    <span>
                      {t.reglage ?? t.rubrique.nom}
                      <Show when={t.reglage}>
                        <small>{t.rubrique.nom}</small>
                      </Show>
                    </span>
                  </button>
                </li>
              )}
            </For>
          </ul>
        </Show>
      </div>
      <div
        ref={panneau}
        class="rubrique-panneau"
        id={`${base}-panneau`}
        role="tabpanel"
        aria-labelledby={`${base}-onglet-${active()}`}
        tabindex="-1"
        data-rubrique={active()}
      >
        <div class="rubrique-tete">
          <button class="icon rubrique-retour" title={tr("Retour aux rubriques")} aria-label={tr("Retour aux rubriques")} onClick={revenir}>
            <Icone nom="retour" />
          </button>
          <h3>{rubrique().nom}</h3>
          <span class="rubrique-etat" role="status">
            {rubrique().bouton ? "" : props.etat}
          </span>
        </div>
        <Show when={props.erreur}>
          <p class="error small rubrique-erreur" role="alert">
            {props.erreur}
          </p>
        </Show>
        <div class="rubrique-corps">
          <Show when={active()} keyed>
            {(id) => props.children(id, (reglage) => void mener(reglage))}
          </Show>
        </div>
      </div>
    </div>
  );
}
