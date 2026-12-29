// Entre la carte et le logiciel : comment l'ouvrir, l'entendre et lui demander
// d'enregistrer. Celui-ci suit ce que WordCraft, GridCraft et DeckCraft offrent à
// la page qui les porte ; `photocraft/pont.js` en est un autre.
const Pont = {
  /** Avant de charger le logiciel. */
  preparer() {},
  /** `pret()`, `rate(raison)`, `enregistrer(detail)`, `modifie(oui)`, et
   * `manque(raison)` : demandé, l'enregistrement n'est pas venu. */
  brancher(canvas, { pret, rate, enregistrer, modifie }) {
    const sur = (nom, f) => canvas.addEventListener(`${APPLI.id}:${nom}`, (e) => f(e.detail ?? {}));
    sur("ready", pret);
    sur("failed", (d) => rate(d.error ?? d.message ?? binome.texte("raison inconnue")));
    sur("save", enregistrer);
    sur("dirty", (d) => modifie(!!d.dirty));
  },
  ouvrir: (canvas, name, bytes) => canvas.dispatchEvent(new CustomEvent(`${APPLI.id}:open`, { detail: { name, bytes: bytes.buffer } })),
  enregistrer: () => window[APPLI.id].execute("file.save", {}),
};
