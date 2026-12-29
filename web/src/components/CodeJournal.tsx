// La fin du journal d'un test (docs/code.md § 7) : ce qui précède son échec.

import { Show, createSignal, onMount } from "solid-js";

import BoutonCopier from "./BoutonCopier";
import { Echec, TeteContenu } from "./CodeDifference";
import type { ContexteEdition } from "./CodeVue";
import { tr } from "../langues/langue";

export default function CodeJournal(props: { ctx: ContexteEdition; nom: string; lire: () => Promise<string> }) {
  const [texte, setTexte] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  let cadre: HTMLPreElement | undefined;
  const lire = async () => {
    setErreur(null);
    try {
      setTexte(await props.lire());
      // L'échec est à la fin.
      if (cadre) cadre.scrollTop = cadre.scrollHeight;
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  onMount(lire);
  return (
    <>
      <TeteContenu ctx={props.ctx} chemin={props.nom} detail={tr("Fin du journal")}>
        <Show when={texte()}>{(t) => <BoutonCopier texte={t} libelle={tr("Copier le journal")} />}</Show>
      </TeteContenu>
      <Show
        when={texte() !== null}
        fallback={
          <Show when={erreur()} fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
            {(e) => <Echec texte={e()} onReessayer={lire} />}
          </Show>
        }
      >
        <pre class="code-journal" ref={cadre} tabindex="0" role="region" aria-label={tr("Journal de {nom}", { nom: props.nom })}>
          {texte() || tr("Ce journal est vide.")}
        </pre>
      </Show>
    </>
  );
}
