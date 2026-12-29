// Une page HTML du projet (docs/fichier.md § 1) : sur l'origine des cartes,
// isolée et sans réseau, comme le code d'une carte.

import { Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import { dossierDe, nomDe } from "../../code";
import type { ContexteFichier } from "./contexte";
import { Attente } from "./Image";
import { tr } from "../../langues/langue";

/** Un agent écrit la page, son style et son script d'affilée : un seul rechargement. */
const CALME_MS = 300;

export default function VuePage(props: { f: ContexteFichier }) {
  const { f } = props;
  const [page, setPage] = createSignal<{ n: number; adresse: string } | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  let tour = 0;
  const lire = async () => {
    const n = ++tour;
    setErreur(null);
    try {
      const { adresse } = await f.api.pageHtml(f.chemin, f.source());
      if (n === tour) setPage({ n, adresse });
    } catch (e) {
      if (n === tour) setErreur((e as Error).message);
    }
  };
  onMount(lire);
  let minuteur: ReturnType<typeof setTimeout> | undefined;
  const bientot = () => {
    clearTimeout(minuteur);
    minuteur = setTimeout(() => void lire(), CALME_MS);
  };
  createEffect(on(() => f.infos().empreinte, bientot, { defer: true }));
  // Son style ou son image a changé : elle se recharge aussi.
  const dossier = dossierDe(f.chemin);
  const voisin = (c: string) => c !== f.chemin && (dossier === "" ? !c.startsWith("/") : c.startsWith(`${dossier}/`));
  onCleanup(f.sync.surCode((e) => !f.source() && e.fichiers?.some(voisin) && bientot()));
  onCleanup(() => {
    tour = -1;
    clearTimeout(minuteur);
  });
  return (
    <Show when={page()} keyed fallback={<Attente erreur={erreur()} onReessayer={lire} />}>
      {(p) => (
        <iframe
          class="fichier-page"
          title={tr("Page {nomDe}", { nomDe: nomDe(f.chemin) })}
          sandbox="allow-scripts allow-forms"
          referrerpolicy="no-referrer"
          src={p.adresse}
        />
      )}
    </Show>
  );
}
