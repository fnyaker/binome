// Idées : chacune est une clé d'état « idee:<id> » (voir l'aide du modèle).
// La conversation vocale en ajoute en mode « Noter ».
const TRIS = [
  { id: "nouvelle", nom: "À trier" },
  { id: "garder", nom: "Gardées", geste: "Garder" },
  { id: "plus-tard", nom: "Plus tard", geste: "Plus tard" },
  { id: "ecartee", nom: "Écartées", geste: "Écarter" },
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
  if (i.brut) li.append(element("details", {}, element("summary", { textContent: "Texte exact" }), element("p", { textContent: i.brut })));
  const actions = element("div", { className: "actions" });
  for (const t of TRIS) if (t.geste && t.id !== i.tri) actions.append(bouton(t.geste, () => trier(i, t.id)));
  if (i.tri === "garder")
    actions.append(
      bouton(
        "Confier à l'agent",
        (e) => {
          e.currentTarget.disabled = true;
          void binome.demander(`J'ai gardé cette idée : « ${i.texte} ». Ajoute-la au plan ou au kanban du projet, sans la réaliser.`);
        },
        "small primary",
      ),
    );
  if (i.tri === "ecartee") actions.append(bouton("Effacer", () => binome.etat.ecrire(i.cle, null), "small danger"));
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
  vide.textContent = visibles.length ? "" : "Rien ici.";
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
