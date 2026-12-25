// Annuler et rétablir : ses propres changements, ceux des autres jamais. Le
// gestionnaire de Loro ne suit que ce que ce navigateur a écrit ; ce que
// l'humain fait faire au moteur (poser un modèle, déposer un fichier) se range
// ici, à sa place parmi le reste.

import { type LoroDoc, UndoManager } from "loro-crdt";

const FUSION_MS = 800;
const ETAPES = 300;

/** Une étape faite par le moteur. `sommet` : l'étape de Loro juste dessous. */
interface Pas {
  sommet: number;
  agir: () => void;
}

export class Annulation {
  private loro: UndoManager;
  private numero = 0;
  /** Annuler ou rétablir est en cours : ce n'est pas un nouveau geste. */
  private enCours?: boolean;
  private passes: Pas[] = [];
  private futurs: Pas[] = [];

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
  noter(defaire: () => void) {
    this.passes.push({ sommet: this.sommet(true), agir: defaire });
    this.futurs = [];
    this.loro.clearRedo();
    this.separer();
  }

  /** Le geste suivant est une étape à part, pas la suite de la précédente. */
  separer() {
    this.loro.setMergeInterval(0);
  }

  /** Après une écriture : les suivantes, rapprochées, font une seule étape. */
  ecrit() {
    this.loro.setMergeInterval(FUSION_MS);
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

  canUndo = () => this.loro.canUndo() || this.passes.length > 0;
  canRedo = () => this.loro.canRedo() || this.futurs.length > 0;
  undo = () => this.avancer(this.passes, this.futurs, true);
  redo = () => this.avancer(this.futurs, this.passes, false);

  private sommet(annuler: boolean): number {
    return ((annuler ? this.loro.topUndoValue() : this.loro.topRedoValue()) as number | undefined) ?? 0;
  }

  private avancer(de: Pas[], vers: Pas[], annuler: boolean): boolean {
    this.enCours = true;
    try {
      const pas = de.at(-1);
      if (!pas || this.sommet(annuler) > pas.sommet) return annuler ? this.loro.undo() : this.loro.redo();
      de.pop();
      const avant = this.doc.frontiers();
      this.loro.pause();
      pas.agir();
      this.doc.commit();
      this.loro.resume();
      const apres = this.doc.frontiers();
      vers.push({ sommet: this.sommet(!annuler), agir: () => this.doc.applyDiff(this.doc.diff(apres, avant)) });
      return true;
    } finally {
      this.enCours = false;
    }
  }
}
