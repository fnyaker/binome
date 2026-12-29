// La page appelle les fonctions que carte.rs rend avec binome::exporter!.
const limite = document.getElementById("limite");
const reponse = document.getElementById("reponse");
const nombre = new Intl.NumberFormat(binome.region);

binome.rust().then(
  (module) => {
    const calculer = () => {
      const n = Number(limite.value.replace(/\s/g, ""));
      if (!Number.isInteger(n) || n < 0 || n > 50_000_000) {
        reponse.textContent = binome.texte("Écris un nombre entier, de 0 à 50 millions.");
        return;
      }
      const debut = performance.now();
      const r = module.premiers({ limite: n });
      const duree = Math.round(performance.now() - debut);
      reponse.textContent = r.combien
        ? binome.accord(r.combien, "{n} nombre premier : {dernier} ({duree} ms).", "{n} nombres premiers, le plus grand est {dernier} ({duree} ms).", { dernier: nombre.format(r.dernier), duree })
        : binome.texte("Aucun nombre premier.");
    };
    limite.addEventListener("input", calculer);
    calculer();
  },
  (erreur) => {
    reponse.textContent = erreur.message;
  },
);
