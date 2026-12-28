// Le banc d'essai : l'autre côté des sujets de la carte essayée. Le moteur
// écrit `SUJETS`, { publie, ecoute }, avant ce code.
const par = (id) => document.getElementById(id);
const { publie, ecoute } = SUJETS;

const montrerErreur = () => {
  const e = binome.etat.lire("erreur");
  par("erreur").hidden = !e;
  par("erreur").textContent = e ?? "";
};
binome.etat.surChangement(montrerErreur);
montrerErreur();

par("envoi").hidden = ecoute.length === 0;
par("recu").hidden = publie.length === 0;
par("muette").hidden = ecoute.length + publie.length > 0;
for (const nom of ecoute) par("sujet").append(new Option(nom, nom));

const dire = (texte, refus) => {
  par("reponse").textContent = texte;
  par("reponse").classList.toggle("refus", !!refus);
};
async function envoyer(action, bilan) {
  try {
    dire(bilan(await action(par("sujet").value, JSON.parse(par("donnee").value))));
  } catch (e) {
    dire(e instanceof SyntaxError ? binome.texte("La donnée n'est pas du JSON.") : e.message, true);
  }
}
par("envoi").onsubmit = (e) => {
  e.preventDefault();
  envoyer(binome.emettre, () => binome.texte("Émis."));
};
par("appeler").onclick = () => envoyer(binome.appeler, (r) => binome.texte("Réponse : {donnee}", { donnee: JSON.stringify(r) }));

for (const nom of publie) {
  binome.repondre(nom, () => JSON.parse(par("retour").value));
  binome.ecouter(nom, (donnees) => {
    par("rien").hidden = true;
    const li = document.createElement("li");
    li.textContent = binome.texte("{nom} : {donnee}", { nom, donnee: JSON.stringify(donnees) });
    par("evenements").prepend(li);
    while (par("evenements").childElementCount > 50) par("evenements").lastElementChild.remove();
  });
}
