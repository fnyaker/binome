// Un formulaire PDF rempli dans la carte (docs/fichier.md § 1). Les réponses
// restent dans ce navigateur jusqu'à l'enregistrement : un rechargement, ou le
// PDF réécrit par un agent, n'en perd pas.

import type { PDFDocumentProxy } from "pdfjs-dist";
import { Show, createSignal } from "solid-js";

import { type Reponses, formulaireGarde, garderFormulaire, reposables } from "../../formulaire";
import type { ContexteFichier } from "./contexte";
import { tr } from "../../langues/langue";

export function creerFormulaire(f: ContexteFichier, possible: boolean, rouvrir: () => void) {
  const projet = f.sync.projectId;
  const [rempli, setRempli] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  let doc: PDFDocumentProxy | undefined;
  let base = "";
  const garder = (reponses: Reponses | null) => {
    if (!garderFormulaire(projet, f.chemin, reponses && { base, reponses }))
      f.dire(tr("Ce navigateur n'a plus de place : enregistre le formulaire avant de fermer la page."));
  };

  return {
    possible,
    rempli,
    occupe,
    /** Un PDF s'ouvre : ce qui n'était pas enregistré s'y repose. */
    async poser(d: PDFDocumentProxy, empreinte: string) {
      const g = possible ? formulaireGarde(projet, f.chemin) : null;
      const champs = g ? [...((await d.getFieldObjects()) ?? new Map<string, object[]>()).values()].flat() : [];
      const r = reposables(g?.reponses ?? {}, champs.map((c) => (c as { id: string }).id));
      for (const [id, v] of Object.entries(r)) d.annotationStorage.setValue(id, v);
      [doc, base] = [d, empreinte];
      const reste = Object.keys(r).length > 0;
      setRempli(reste);
      if (!g || g.base === empreinte) return;
      garder(reste ? r : null);
      f.dire(
        reste
          ? tr("Le PDF a changé : tes réponses y sont reposées. Relis avant d'enregistrer.")
          : tr("Le PDF a changé : il n'a plus les champs que tu remplissais."),
      );
    },
    /** pdf.js redessine un champ avec ce que dit le fichier : la réponse d'abord. */
    remettre(page: HTMLElement) {
      if (!possible || !doc) return;
      for (const e of page.querySelectorAll<HTMLInputElement>(".textWidgetAnnotation :is(input, textarea)")) {
        const v = (doc.annotationStorage.getRawValue(e.dataset.elementId!) as { value?: unknown } | undefined)?.value;
        if (typeof v === "string") e.value = v;
      }
    },
    saisie(e: Event) {
      if (!possible || !doc || !(e.target as Element).closest(".annotationLayer")) return;
      const reponses = Object.fromEntries(doc.annotationStorage) as Reponses;
      // Un champ de l'ancien PDF qui perd le focus : rien n'est rempli ici.
      if (Object.keys(reponses).length === 0) return;
      setRempli(true);
      garder(reponses);
    },
    async enregistrer() {
      if (!doc || occupe()) return;
      setOccupe(true);
      try {
        const octets = await doc.saveDocument();
        await f.api.remplacer(f.chemin, new Blob([octets], { type: "application/pdf" }), base);
        garder(null);
        setRempli(false);
        f.dire(tr("Formulaire enregistré."));
      } catch (e) {
        f.echouer(e);
      }
      setOccupe(false);
    },
    effacer() {
      const avant = formulaireGarde(projet, f.chemin);
      garder(null);
      rouvrir();
      f.dire(tr("Réponses effacées."), {
        libelle: tr("Annuler||un geste"),
        agir: () => {
          garder(avant?.reponses ?? null);
          rouvrir();
        },
      });
    },
  };
}

export function AvisFormulaire(props: { formulaire: ReturnType<typeof creerFormulaire> }) {
  const { formulaire } = props;
  return (
    <Show when={formulaire.rempli()}>
      <div class="code-avis attention" role="status">
        <span>{tr("Tes réponses ne sont pas enregistrées dans le PDF.")}</span>
        <span class="code-avis-gestes">
          <button class="court" disabled={formulaire.occupe()} onClick={formulaire.effacer}>{tr("Effacer mes réponses")}</button>
          <button class="court primary" title={tr("Enregistrer (Ctrl+S)")} disabled={formulaire.occupe()} onClick={() => void formulaire.enregistrer()}>
            {formulaire.occupe() ? tr("Un instant…") : tr("Enregistrer")}
          </button>
        </span>
      </div>
    </Show>
  );
}
