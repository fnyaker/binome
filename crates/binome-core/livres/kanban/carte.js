// Kanban : une tâche est une clé d'état « tache:<id> » (voir l'aide du modèle).
// Les règles des colonnes (réveiller un agent, donner aux agents libres) sont
// appliquées par le moteur, qui écrit « prise » et « resultat ».
const zone = document.getElementById("colonnes");
const annonce = document.getElementById("annonce");
const colonnes = binome.parametres.lire("colonnes");
let ouverte = null;
let glisse = null;
/** Une tâche est sous le doigt ou la souris, qui bougera peut-être. */
let tenue = false;

const element = (sorte, proprietes = {}, ...enfants) => {
  const e = Object.assign(document.createElement(sorte), proprietes);
  e.append(...enfants);
  return e;
};

function toutes() {
  const connues = new Set(colonnes.map((c) => c.id));
  return Object.entries(binome.etat.lire())
    .filter(([cle, t]) => cle.startsWith("tache:") && t && typeof t === "object")
    // Une tâche d'une colonne disparue reste visible dans la première.
    .map(([cle, t]) => ({ ...t, cle, colonne: connues.has(t.colonne) ? t.colonne : colonnes[0]?.id }))
    .sort((a, b) => (a.ordre ?? 0) - (b.ordre ?? 0) || a.cle.localeCompare(b.cle));
}
const dans = (colonne, sauf) => toutes().filter((t) => t.colonne === colonne && t.cle !== sauf);

function ecrire(cle, champs) {
  const avant = binome.etat.lire(cle) ?? {};
  return binome.etat.ecrire(cle, { ...avant, ...champs });
}

/** Place une tâche dans une colonne, avant la tâche de rang `rang`. */
function placer(cle, colonne, rang) {
  const liste = dans(colonne, cle);
  const avant = liste[rang - 1]?.ordre;
  const apres = liste[rang]?.ordre;
  const ordre =
    avant === undefined ? (apres ?? 1) - 1 : apres === undefined ? avant + 1 : (avant + apres) / 2;
  void ecrire(cle, { colonne, ordre });
  const { titre } = binome.etat.lire(cle);
  const nom = colonnes.find((c) => c.id === colonne)?.nom;
  annonce.textContent = binome.texte("« {titre} » dans « {nom} », place {n}.", { titre, nom, n: Math.min(rang, liste.length) + 1 });
}

function ajouter(colonne, titre) {
  const cle = `tache:${Math.random().toString(36).slice(2, 10)}`;
  const derniere = dans(colonne).at(-1);
  void ecrire(cle, { titre, detail: "", colonne, ordre: (derniere?.ordre ?? 0) + 1 });
}

const versTache = (cle) => zone.querySelector(`[data-cle="${CSS.escape(cle)}"]`)?.focus();

function clavier(e, t) {
  if (e.target !== e.currentTarget) return;
  if (e.key === "Enter") {
    e.preventDefault();
    ouverte = t.cle;
    return dessiner();
  }
  const i = colonnes.findIndex((c) => c.id === t.colonne);
  const rang = dans(t.colonne).findIndex((x) => x.cle === t.cle);
  const vers = { ArrowLeft: [i - 1, 0], ArrowRight: [i + 1, 0], ArrowUp: [i, rang - 1], ArrowDown: [i, rang + 1] }[e.key];
  if (!vers || !colonnes[vers[0]] || vers[1] < 0) return;
  e.preventDefault();
  placer(t.cle, colonnes[vers[0]].id, vers[1]);
  dessiner();
  versTache(t.cle);
}

function saisir(e, t, li) {
  if (e.button !== 0 || ouverte === t.cle) return;
  const cadre = li.getBoundingClientRect();
  const depart = { x: e.clientX, y: e.clientY };
  let vers = null;
  tenue = true;
  li.setPointerCapture(e.pointerId);
  const bouger = (m) => {
    const [dx, dy] = [m.clientX - depart.x, m.clientY - depart.y];
    if (!glisse && Math.hypot(dx, dy) < 5) return;
    glisse = t.cle;
    li.classList.add("prise");
    Object.assign(li.style, { width: `${cadre.width}px`, boxSizing: "border-box", left: `${cadre.left + dx}px`, top: `${cadre.top + dy}px` });
    const sous = document.elementFromPoint(m.clientX, m.clientY)?.closest(".colonne");
    for (const c of zone.children) c.classList.toggle("cible", c === sous);
    vers = null;
    if (sous) {
      const autres = [...sous.querySelectorAll(".tache:not(.prise)")];
      const rang = autres.findIndex((a) => {
        const r = a.getBoundingClientRect();
        return m.clientY < r.top + r.height / 2;
      });
      vers = { colonne: sous.dataset.colonne, rang: rang < 0 ? autres.length : rang };
    }
  };
  const finir = (m) => {
    for (const [nom, f] of ecoutes) li.removeEventListener(nom, f);
    const bougee = glisse;
    glisse = null;
    tenue = false;
    if (bougee && vers && m.type === "pointerup") placer(t.cle, vers.colonne, vers.rang);
    else if (!bougee && m.type === "pointerup") ouverte = t.cle;
    dessiner();
  };
  const ecoutes = [["pointermove", bouger], ["pointerup", finir], ["pointercancel", finir]];
  for (const [nom, f] of ecoutes) li.addEventListener(nom, f);
}

/** Qui tient la tâche : vrai seulement dans la colonne où il l'a prise. */
const prise = (t) => (t.prise?.colonne === t.colonne ? t.prise : null);
const SUIVI = {
  encours: (nom) => binome.texte("{nom} y travaille", { nom }),
  attente: (nom) => binome.texte("{nom} s'est arrêté sans la rendre. Réponds-lui, ou déplace la tâche pour la lui reprendre.", { nom }),
  bloquee: (nom) => binome.texte("{nom} est bloqué. Remets la tâche dans la file quand c'est réglé.", { nom }),
  faite: (nom) => binome.texte("Finie par {nom}", { nom }),
};
const aUneFile = colonnes.some((c) => c.regle === "file");

function formulaire(t) {
  const titre = element("input", { value: t.titre ?? "" });
  titre.setAttribute("aria-label", binome.texte("Titre"));
  const detail = element("textarea", { value: t.detail ?? "", rows: 4, placeholder: binome.texte("Détail") });
  detail.setAttribute("aria-label", binome.texte("Détail"));
  const role = element("input", { value: t.role ?? "", placeholder: binome.texte("Rôle voulu (vide : celui de la colonne)") });
  role.setAttribute("aria-label", binome.texte("Rôle voulu"));
  const fermer = () => {
    ouverte = null;
    dessiner();
  };
  const f = element(
    "form",
    {
      onsubmit: (e) => {
        e.preventDefault();
        void ecrire(t.cle, { titre: titre.value.trim() || t.titre, detail: detail.value.trim(), ...(aUneFile ? { role: role.value.trim() } : {}) });
        fermer();
      },
    },
    titre,
    detail,
    ...(aUneFile ? [role] : []),
    ...(t.resultat?.texte ? [element("p", { className: "resultat", textContent: binome.texte("{nom} : {texte}", t.resultat) })] : []),
    element(
      "div",
      {},
      element("button", { type: "submit", textContent: binome.texte("Enregistrer") }),
      element("button", { type: "button", textContent: binome.texte("Annuler"), onclick: fermer }),
      element("button", {
        type: "button",
        className: "danger",
        textContent: binome.texte("Supprimer"),
        onclick: () => {
          void binome.etat.ecrire(t.cle, null);
          fermer();
        },
      }),
    ),
  );
  queueMicrotask(() => titre.focus());
  return f;
}

function carteDe(t) {
  const li = element("li", { className: "tache", tabIndex: 0 });
  li.dataset.cle = t.cle;
  if (ouverte === t.cle) {
    li.append(formulaire(t));
    return li;
  }
  li.append(element("p", { textContent: t.titre ?? "" }));
  if (t.detail) li.append(element("p", { className: "detail", textContent: t.detail }));
  if (t.role) li.append(element("p", { className: "suivi", textContent: binome.texte("Pour : {role}", { role: t.role }) }));
  const p = prise(t);
  const suivi = p && SUIVI[p.statut]?.(p.nom);
  if (suivi) li.append(element("p", { className: `suivi ${p.statut}`, textContent: suivi }));
  if (t.resultat?.texte) li.append(element("p", { className: "resultat court", textContent: binome.texte("{nom} : {texte}", t.resultat) }));
  const dit = suivi ? `${t.titre}. ${suivi}` : t.titre;
  li.setAttribute("aria-label", binome.texte("{tache}. Entrée pour modifier, flèches pour déplacer.", { tache: dit }));
  li.onkeydown = (e) => clavier(e, t);
  li.onpointerdown = (e) => saisir(e, t, li);
  return li;
}

/** Une colonne sans tâche dit quoi faire : la première d'un tableau vide, et
 * celle qui réveille un agent. */
function conseil(c, i, total) {
  if (c.regle === "file") return binome.texte("Ajoute des tâches ici : chaque agent libre en prend une, de haut en bas.");
  if (total === 0 && i === 0) return binome.texte("Écris une première tâche ci-dessous, puis glisse-la de colonne en colonne.");
  if (c.regle === "agent") return binome.texte("Glisse une tâche ici pour la confier à l'agent.");
  return "";
}

function dessiner() {
  // Redessinée, la tâche tenue échapperait à la main : « finir » le fera.
  if (tenue) return;
  if (colonnes.length === 0) {
    zone.replaceChildren(element("p", { className: "vide", textContent: binome.texte("Aucune colonne : ajoutes-en dans les réglages de la carte.") }));
    return;
  }
  const total = toutes().length;
  const defilement = new Map([...zone.children].map((c) => [c.dataset.colonne, c.querySelector(".taches")?.scrollTop ?? 0]));
  // Une saisie en cours dans « Ajouter » survit à un changement venu d'ailleurs.
  const saisies = new Map([...zone.querySelectorAll(".ajout input")].map((i) => [i.name, i.value]));
  const active = document.activeElement?.closest?.(".ajout input")?.name;
  const tache = document.activeElement?.closest?.(".tache")?.dataset.cle;
  zone.replaceChildren(
    ...colonnes.map((c, i) => {
      const liste = dans(c.id);
      const aide = liste.length === 0 ? conseil(c, i, total) : "";
      const champ = element("input", { name: c.id, placeholder: binome.texte("Ajouter une tâche"), value: saisies.get(c.id) ?? "" });
      champ.setAttribute("aria-label", binome.texte("Ajouter une tâche dans « {nom} »", { nom: c.nom }));
      const s = element(
        "section",
        { className: "colonne" },
        element("h2", {}, c.nom, element("span", { textContent: String(liste.length) })),
        ...(c.regle === "agent"
          ? [element("p", { className: "regle", textContent: c.agent ? binome.texte("Réveille {agent}", { agent: c.agent }) : binome.texte("Réveille l'agent") })]
          : []),
        ...(c.regle === "file"
          ? [element("p", { className: "regle", textContent: c.role ? binome.texte("Donne aux agents libres : {role}", { role: c.role }) : binome.texte("Donne aux agents libres") })]
          : []),
        ...(aide ? [element("p", { className: "conseil", textContent: aide })] : []),
        element("ul", { className: "taches" }, ...liste.map(carteDe)),
        element(
          "form",
          {
            className: "ajout",
            onsubmit: (e) => {
              e.preventDefault();
              const titre = champ.value.trim();
              if (!titre) return;
              champ.value = "";
              ajouter(c.id, titre);
              dessiner();
              zone.querySelector(`.ajout input[name="${CSS.escape(c.id)}"]`)?.focus();
            },
          },
          champ,
        ),
      );
      s.dataset.colonne = c.id;
      s.setAttribute("aria-label", c.nom);
      return s;
    }),
  );
  for (const c of zone.children) c.querySelector(".taches").scrollTop = defilement.get(c.dataset.colonne) ?? 0;
  if (tache && !ouverte) versTache(tache);
  if (active) zone.querySelector(`.ajout input[name="${CSS.escape(active)}"]`)?.focus();
}

// Pendant qu'une tâche est ouverte, un changement venu d'ailleurs attend la
// fin de la saisie : le formulaire ne se vide pas sous les doigts.
binome.etat.surChangement(() => {
  if (!ouverte) dessiner();
});
dessiner();
