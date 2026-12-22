// Le micro de la conversation vocale (docs/conversation-vocale.md) : mélange en
// mono, 16 bits, par blocs d'environ 60 ms. Tout le reste est dans le moteur.
registerProcessor(
  "micro",
  class extends AudioWorkletProcessor {
    bloc = new Int16Array(Math.round(sampleRate * 0.06));
    n = 0;

    process([canaux]) {
      const longueur = canaux[0]?.length ?? 0;
      const taille = this.bloc.length;
      for (let i = 0; i < longueur; i++) {
        let v = 0;
        for (const c of canaux) v += c[i] / canaux.length;
        this.bloc[this.n++] = Math.max(-1, Math.min(1, v)) * 32767;
        if (this.n === taille) {
          this.port.postMessage(this.bloc.buffer, [this.bloc.buffer]);
          this.bloc = new Int16Array(taille);
          this.n = 0;
        }
      }
      return true;
    }
  },
);
