// Idées : chacune est une clé d'état « idee:<id> » (voir l'aide du modèle).
// La conversation vocale en ajoute en mode « Noter ».
const TRIS = [
  { id: "nouvelle", nom: binome.texte("À trier"), vide: binome.texte("Écris une idée ci-dessus, ou dis-la à voix haute avec « Converser », mode Noter.") },
  { id: "garder", nom: binome.texte("Gardées"), geste: binome.texte("Garder"), vide: binome.texte("Les idées à garder arrivent ici ; tu peux ensuite les confier à l'agent.") },
  { id: "plus-tard", nom: binome.texte("Plus tard"), geste: binome.texte("Plus tard"), vide: binome.texte("Les idées à revoir plus tard attendent ici.") },
  { id: "ecartee", nom: binome.texte("Écartées"), geste: binome.texte("Écarter"), vide: binome.texte("Les idées écartées restent ici jusqu'à ce que tu les effaces.") },
];
const zone = document.getElementById("idees");
const filtres = document.getElementById("filtres");
const vide = document.getElementById("vide");
const saisie = document.getElementById("saisie");
let montre = "nouvelle";

const element = (sorte, proprietes = {}, ...enfants) => {
  const e = Object.assign(document.createElement(sorte), proprietes);
  e.append(...enfants);
  return e;
};
const bouton = (textContent, onclick, className = "small") => element("button", { type: "button", textContent, onclick, className });

const toutes = () =>
  Object.entries(binome.etat.lire())
    .filter(([cle, i]) => cle.startsWith("idee:") && i && typeof i.texte === "string")
    .map(([cle, i]) => ({ ...i, cle, tri: TRIS.some((t) => t.id === i.tri) ? i.tri : "nouvelle" }))
    .sort((a, b) => String(b.le).localeCompare(String(a.le)) || b.cle.localeCompare(a.cle));

const trier = (i, tri) => binome.etat.ecrire(i.cle, { ...binome.etat.lire(i.cle), tri });

function ligne(i) {
  const li = element("li", { className: i.tri }, element("p", { textContent: i.texte }));
  li.dataset.cle = i.cle;
  if (i.brut) li.append(element("details", {}, element("summary", { textContent: binome.texte("Texte exact") }), element("p", { textContent: i.brut })));
  const actions = element("div", { className: "actions" });
  for (const t of TRIS) if (t.geste && t.id !== i.tri) actions.append(bouton(t.geste, () => trier(i, t.id)));
  if (i.tri === "garder")
    actions.append(
      bouton(
        i.confiee ? binome.texte("Confiée à l'agent") : binome.texte("Confier à l'agent"),
        async (e) => {
          const b = e.currentTarget;
          b.disabled = true;
          try {
            await binome.demander(binome.texte("J'ai gardé cette idée : « {idee} ». Ajoute-la au plan ou au kanban du projet, sans la réaliser.", { idee: i.texte }));
            await binome.etat.ecrire(i.cle, { ...binome.etat.lire(i.cle), confiee: true });
          } catch (erreur) {
            b.disabled = false;
            b.after(element("span", { className: "refus", textContent: erreur.message }));
          }
        },
        "small primary",
      ),
    );
  if (i.tri === "garder" && i.confiee) actions.lastElementChild.disabled = true;
  if (i.tri === "ecartee") actions.append(bouton(binome.texte("Effacer"), () => binome.etat.ecrire(i.cle, null), "small danger"));
  li.append(actions);
  return li;
}

function dessiner() {
  const liste = toutes();
  filtres.replaceChildren(
    ...TRIS.map((t) => {
      const b = bouton(`${t.nom} (${liste.filter((i) => i.tri === t.id).length})`, () => {
        montre = t.id;
        dessiner();
        filtres.querySelector("[aria-pressed=true]").focus();
      });
      b.setAttribute("aria-pressed", String(t.id === montre));
      return b;
    }),
  );
  const visibles = liste.filter((i) => i.tri === montre);
  zone.replaceChildren(...visibles.map(ligne));
  vide.textContent = visibles.length ? "" : TRIS.find((t) => t.id === montre).vide;
  vide.hidden = visibles.length > 0;
}

document.getElementById("ajout").onsubmit = (e) => {
  e.preventDefault();
  const texte = saisie.value.trim();
  if (!texte) return;
  saisie.value = "";
  montre = "nouvelle";
  void binome.etat.ecrire(`idee:${Math.random().toString(36).slice(2, 10)}`, { texte, tri: "nouvelle", le: new Date().toISOString() });
};
binome.etat.surChangement(dessiner);
dessiner();
