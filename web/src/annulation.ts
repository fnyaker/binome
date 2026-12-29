// Annuler et rétablir : ses propres changements, ceux des autres jamais. Le
// gestionnaire de Loro ne suit que ce que ce navigateur a écrit ; ce que
// l'humain fait faire au moteur (poser un modèle, déposer un fichier) se range
// ici, à sa place parmi le reste.

import { type LoroDoc, UndoManager } from "loro-crdt";
import { createSignal } from "solid-js";
import { tr } from "./langues/langue";

/** Deux écritures d'une même suite, plus rapprochées, font une étape. */
const FUSION_MS = 800;
const ETAPES = 300;

/** Une étape faite par le moteur. `sommet` : l'étape de Loro juste dessous, ou,
 * sans `agir`, celle qu'elle accompagne. */
interface Pas {
  sommet: number;
  agir?: () => void;
  dehors?: Dehors;
}

/** Ce qui change hors du document (des agents), à défaire ou refaire avec lui. */
export type Dehors = (annuler: boolean) => void;

export class Annulation {
  private loro: UndoManager;
  private numero = 0;
  /** Annuler ou rétablir est en cours : ce n'est pas un nouveau geste. */
  private enCours?: boolean;
  private passes: Pas[] = [];
  private futurs: Pas[] = [];
  /** La saisie en cours (un texte, une flèche tenue) ; tout autre geste la finit. */
  private suite?: string;
  private change = createSignal(undefined, { equals: false });

  constructor(private doc: LoroDoc) {
    this.loro = new UndoManager(doc, {
      mergeInterval: FUSION_MS,
      maxUndoSteps: ETAPES,
      onPush: () => {
        // Un nouveau geste : plus rien à rétablir.
        if (!this.enCours) this.futurs = [];
        return { value: ++this.numero, cursors: [] };
      },
    });
  }

  /** Range ce que le moteur vient de faire pour l'humain ; `defaire` le retire du document. */
  noter(defaire: () => void, dehors?: Dehors) {
    this.passes.push({ sommet: this.sommet(true), agir: defaire, dehors });
    this.futurs = [];
    this.loro.clearRedo();
    this.suite = undefined;
    this.dire();
  }

  /** Attache au geste qui vient d'être fait ce qui a changé avec lui hors du document. */
  joindre(dehors: Dehors) {
    this.passes.push({ sommet: this.sommet(true), dehors });
  }

  /** Fait un geste : une étape à part, sauf s'il continue la même `suite` que
   * le précédent, de près. `ecrire` le valide dans le document. */
  geste(ecrire: () => void, suite?: string) {
    this.loro.setMergeInterval(suite && suite === this.suite ? FUSION_MS : 0);
    this.suite = suite;
    ecrire();
    this.dire();
  }

  /** Ce qui s'écrit d'ici à `degrouper` (un glissement) s'annule d'un coup. */
  grouper() {
    // Le geste d'avant a pu finir sans le dire (fenêtre quittée).
    this.degrouper();
    this.loro.groupStart();
  }
  degrouper() {
    this.loro.groupEnd();
  }

  /** Y a-t-il de quoi annuler, rétablir ? Un signal : les boutons le suivent. */
  canUndo = () => (this.change[0](), this.loro.canUndo() || this.passes.length > 0);
  canRedo = () => (this.change[0](), this.loro.canRedo() || this.futurs.length > 0);
  undo = () => this.avancer(this.passes, this.futurs, true);
  redo = () => this.avancer(this.futurs, this.passes, false);

  private dire = () => this.change[1](undefined);

  private sommet(annuler: boolean): number {
    return ((annuler ? this.loro.topUndoValue() : this.loro.topRedoValue()) as number | undefined) ?? 0;
  }

  private avancer(de: Pas[], vers: Pas[], annuler: boolean): boolean {
    this.enCours = true;
    this.suite = undefined;
    try {
      // Dit au journal. Rien à faire : le message irait au geste suivant.
      if (annuler ? this.canUndo() : this.canRedo())
        this.doc.setNextCommitMessage(annuler ? tr("annulation") : tr("rétablissement"));
      const pas = de.at(-1);
      if (!pas || this.sommet(annuler) > pas.sommet) return annuler ? this.loro.undo() : this.loro.redo();
      de.pop();
      if (!pas.agir) {
        const fait = annuler ? this.loro.undo() : this.loro.redo();
        vers.push({ sommet: this.sommet(!annuler), dehors: pas.dehors });
        pas.dehors!(annuler);
        return fait;
      }
      const avant = this.doc.frontiers();
      this.loro.pause();
      pas.agir();
      this.doc.commit();
      this.loro.resume();
      const apres = this.doc.frontiers();
      vers.push({ sommet: this.sommet(!annuler), agir: () => this.doc.applyDiff(this.doc.diff(apres, avant)), dehors: pas.dehors });
      pas.dehors?.(annuler);
      return true;
    } finally {
      this.enCours = false;
      this.dire();
    }
  }
}
