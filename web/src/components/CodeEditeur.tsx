// Le texte d'un fichier dans CodeMirror (docs/code.md § 1 et 3). Ce qui change
// ailleurs (l'agent, un autre onglet) s'y pose sans bouger le curseur ni la vue,
// et reste marqué un instant.

import type { EditorView } from "@codemirror/view";
import { Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import { langueDe } from "../code";
import { type Constat, placer } from "../constats";
import { changements } from "../differences";
import type { Plage } from "../liaisonCode";
import { tr } from "../langues/langue";
import { PHRASES, chargerEditeur, chargerLangue } from "./editeurCode";

/** Ce qui vient de changer reste marqué ce temps-là. */
const MARQUE_MS = 4000;

export default function CodeEditeur(props: {
  chemin: string;
  /** Ce qui doit se lire à présent, d'où que vienne le changement. */
  texte: string;
  lectureSeule: boolean;
  onChange: (texte: string) => void;
  /** Les lignes choisies ; `null` : aucune. */
  onChoix: (p: Plage | null) => void;
  /** Des lignes à montrer ; `n` change à chaque demande. */
  viser?: { n: number; lignes?: Plage } | null;
  /** Les lignes à marquer : annotées. */
  reperes?: number[];
  /** Ce que le serveur de langage y trouve ; il se souligne. */
  constats?: Constat[];
  /** Reçoit l'éditeur, pour lui passer une touche. */
  ref?: (v: EditorView | null) => void;
}) {
  let hote!: HTMLDivElement;
  const [vue, setVue] = createSignal<EditorView | null>(null);
  const [echec, setEchec] = createSignal(false);
  let fini = false;
  onCleanup(() => {
    fini = true;
    props.ref?.(null);
    vue()?.destroy();
  });
  onMount(async () => {
    const prose = langueDe(props.chemin) === "markdown";
    const charge = await Promise.all([chargerEditeur(), chargerLangue(langueDe(props.chemin)), import("@codemirror/lint")]).catch(() => null);
    if (fini) return;
    if (!charge) return setEchec(true);
    const [{ EditorView, basicSetup, vue: cm, etat, commun }, langue, { setDiagnostics }] = charge;
    const dAilleurs = etat.Annotation.define<boolean>();
    const effacer = etat.StateEffect.define<null>();
    const marque = cm.Decoration.line({ class: "vient-de-changer" });
    const marques = etat.StateField.define({
      create: () => cm.Decoration.none,
      update(d, tr) {
        d = d.map(tr.changes);
        if (tr.effects.some((e) => e.is(effacer))) return cm.Decoration.none;
        if (!tr.annotation(dAilleurs)) return d;
        const debuts = new Set<number>();
        tr.changes.iterChangedRanges((_a, _b, de, a) => {
          for (let p = de; p <= Math.min(a, tr.state.doc.length); ) {
            const l = tr.state.doc.lineAt(p);
            // La ligne qui suit un ajout n'a pas changé.
            if (l.from < a || de === a) debuts.add(l.from);
            p = l.to + 1;
          }
        });
        return cm.Decoration.set([...debuts].sort((x, y) => x - y).map((p) => marque.range(p)));
      },
      provide: (f) => EditorView.decorations.from(f),
    });
    const poserReperes = etat.StateEffect.define<number[]>();
    const annotee = cm.Decoration.line({ class: "annotee" });
    const reperes = etat.StateField.define({
      create: () => cm.Decoration.none,
      update(d, tr) {
        const l = tr.effects.find((e) => e.is(poserReperes))?.value as number[] | undefined;
        if (!l) return d.map(tr.changes);
        const { doc } = tr.state;
        const la = [...new Set(l)].filter((n) => n >= 1 && n <= doc.lines).sort((x, y) => x - y);
        return cm.Decoration.set(la.map((n) => annotee.range(doc.line(n).from)));
      },
      provide: (f) => EditorView.decorations.from(f),
    });
    const seule = new etat.Compartment();
    const v = new EditorView({
      doc: props.texte,
      parent: hote,
      extensions: [
        basicSetup,
        langue ?? [],
        commun,
        marques,
        reperes,
        prose ? EditorView.lineWrapping : [],
        etat.EditorState.phrases.of(PHRASES),
        seule.of(etat.EditorState.readOnly.of(props.lectureSeule)),
        EditorView.contentAttributes.of({ "aria-label": tr("Texte de {chemin}", { chemin: props.chemin }), spellcheck: "false" }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged && !u.transactions.some((t) => t.annotation(dAilleurs))) props.onChange(u.state.doc.toString());
          if (u.docChanged || u.selectionSet) {
            const s = u.state.selection.main;
            const [de, a] = [u.state.doc.lineAt(s.from), u.state.doc.lineAt(s.to)];
            // Une sélection qui finit au début d'une ligne ne prend pas cette ligne.
            const fin = a.number > de.number && s.to === a.from ? a.number - 1 : a.number;
            props.onChoix(s.empty ? null : { de: de.number, a: fin });
          }
        }),
      ],
    });
    let minuteur: ReturnType<typeof setTimeout> | undefined;
    onNettoyer.push(() => clearTimeout(minuteur));
    setVue(v);
    props.ref?.(v);
    hote.dataset.pret = "";
    recevoir = (texte) => {
      const avant = v.state.doc.toString();
      if (texte === avant) return;
      v.dispatch({
        changes: changements(avant, texte),
        annotations: [dAilleurs.of(true), etat.Transaction.addToHistory.of(false)],
      });
      clearTimeout(minuteur);
      minuteur = setTimeout(() => v.dispatch({ effects: effacer.of(null) }), MARQUE_MS);
    };
    verrouiller = (oui) => v.dispatch({ effects: seule.reconfigure(etat.EditorState.readOnly.of(oui)) });
    aller = (p) => {
      const n = v.state.doc.lines;
      const [de, a] = [v.state.doc.line(Math.min(p.de, n)), v.state.doc.line(Math.min(p.a, n))];
      v.dispatch({
        selection: { anchor: de.from, head: a.to },
        effects: EditorView.scrollIntoView(de.from, { y: "center" }),
      });
    };
    reperer = (l) => v.dispatch({ effects: poserReperes.of(l) });
    souligner = (l) => v.dispatch(setDiagnostics(v.state, placer(l, v.state.doc.toString())));
    recevoir(props.texte);
    if (props.constats?.length) souligner(props.constats);
    reperer(props.reperes ?? []);
    if (props.viser?.lignes) aller(props.viser.lignes);
  });
  const onNettoyer: (() => void)[] = [];
  onCleanup(() => onNettoyer.forEach((f) => f()));
  let recevoir = (_texte: string) => {};
  let verrouiller = (_oui: boolean) => {};
  let aller = (_p: Plage) => {};
  let reperer = (_l: number[]) => {};
  let souligner = (_l: Constat[]) => {};
  createEffect(on(() => props.reperes, (l) => reperer(l ?? []), { defer: true }));
  createEffect(on(() => props.constats, (l) => souligner(l ?? []), { defer: true }));
  createEffect(on(() => props.texte, (t) => recevoir(t), { defer: true }));
  createEffect(on(() => props.lectureSeule, (oui) => verrouiller(oui), { defer: true }));
  createEffect(on(() => props.viser?.n, () => props.viser?.lignes && aller(props.viser.lignes), { defer: true }));
  return (
    <div class="code-editeur">
      <Show when={!vue()}>
        <Show when={echec()} fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
          <p class="code-attente" role="alert">
            {tr("L'éditeur ne s'est pas chargé. Recharge la page.")}
          </p>
        </Show>
      </Show>
      {/* À part : ce que Solid pose à côté effacerait l'éditeur. */}
      <div ref={hote} class="code-hote" />
    </div>
  );
}
