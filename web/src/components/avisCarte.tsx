// Ce que les cartes Code et Fichier ont en commun autour de leur contenu : la
// ligne d'avis en haut, et les touches qui ne vont pas au canevas.

import { Show, createEffect, createSignal, onCleanup } from "solid-js";

import { actionDe, regles } from "../raccourcis";
import Icone from "./Icone";
import { tr } from "../langues/langue";

/** Le temps de lire un avis et d'annuler. */
const AVIS_MS = 12_000;

interface Avis {
  texte: string;
  erreur?: boolean;
  geste?: { libelle: string; agir: () => void };
}

export function creerAvis() {
  const [avis, setAvis] = createSignal<Avis | null>(null);
  // Une bonne nouvelle s'efface seule ; une erreur attend d'être lue.
  createEffect(() => {
    if (!avis() || avis()!.erreur) return;
    const t = setTimeout(() => setAvis(null), AVIS_MS);
    onCleanup(() => clearTimeout(t));
  });
  return {
    avis,
    /** Une ligne en haut de la carte : ce qui vient de se passer. */
    dire: (texte: string, geste?: Avis["geste"]) => setAvis({ texte, geste }),
    echouer: (e: unknown) => setAvis({ texte: (e as Error).message, erreur: true }),
    effacer: () => setAvis(null),
    /** Un nouvel essai : l'échec d'avant ne vaut plus. */
    reessayer: () => setAvis((a) => (a?.erreur ? null : a)),
  };
}

export function AvisCarte(props: { a: ReturnType<typeof creerAvis> }) {
  const { avis, effacer } = props.a;
  return (
    <Show when={avis()}>
      {(a) => (
        <p class="code-avis" classList={{ erreur: a().erreur }} role={a().erreur ? "alert" : "status"}>
          <span>{a().texte}</span>
          <Show when={a().geste}>
            {(g) => (
              <button
                class="court"
                onClick={() => {
                  const { agir } = g();
                  effacer();
                  agir();
                }}
              >
                {g().libelle}
              </button>
            )}
          </Show>
          <button class="icon" aria-label={tr("Fermer l'avis")} onClick={effacer}>
            <Icone nom="fermer" taille={14} />
          </button>
        </p>
      )}
    </Show>
  );
}

/** Ce que la carte sait faire d'une touche ne va pas au canevas. */
export function retenirTouche(e: KeyboardEvent) {
  const action = actionDe(e, regles());
  // Échap a fermé quelque chose dans la carte : elle reste agrandie.
  const pris = e.key === "Escape" && e.defaultPrevented;
  // pas-un-texte : le début du nom des touches fléchées
  const duCanevas = ["Delete", "Backspace"].includes(e.key) || e.key.startsWith("Arrow") || action === "toutChoisir" || action === "dupliquer" || action === "supprimer";
  if (pris || duCanevas) e.stopPropagation();
}

/** Comme dans une carte ordinaire : la molette fait défiler, Ctrl et la molette zooment le canevas. */
export const retenirMolette = (e: WheelEvent) => {
  if (!e.ctrlKey) e.stopPropagation();
};
