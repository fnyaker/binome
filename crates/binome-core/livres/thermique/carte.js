// Thermique : le calcul est dans le module Rust (carte.rs) ; la page place les
// sources, avance le temps et peint les températures.
const $ = (id) => document.getElementById(id);
const p = binome.parametres.lire();

/** Conductivité (W/mK), masse volumique (kg/m³), chaleur massique (J/kgK). */
const MATERIAUX = {
  aluminium: { nom: binome.texte("aluminium"), conductivite: 200, densite: 2700, capacite: 900 },
  cuivre: { nom: binome.texte("cuivre"), conductivite: 390, densite: 8930, capacite: 385 },
  acier: { nom: binome.texte("acier"), conductivite: 45, densite: 7850, capacite: 470 },
  // Deux faces de 35 µm de cuivre dans 1,6 mm de résine, dans le plan.
  fr4: { nom: binome.texte("circuit imprimé"), conductivite: 17, densite: 2100, capacite: 950 },
  plastique: { nom: binome.texte("plastique"), conductivite: 0.2, densite: 1240, capacite: 1500 },
};
const materiau = MATERIAUX[p.materiau] ?? MATERIAUX.aluminium;
const dixieme = new Intl.NumberFormat(binome.region, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
/** Dans un champ : la virgule en français, sans séparer les milliers. */
const nombre = (v) => (binome.langue === "fr" ? String(v).replace(".", ",") : String(v));
const DEPART = { nom: binome.texte("Source"), x: p.largeur / 2, y: p.hauteur / 2, cote: 10, puissance: 5 };

let module = null;
let grille = null;
let palette = [];
let marche = false;
let derniere = 0;
let temperatures = null;
let deplacee = null;
/** Ce que le module a reçu : un état qui ne change pas les sources n'y touche pas. */
let donnees = "";

/** Les sources de l'état, dans l'ordre de leur clé ; une valeur abîmée est ramenée dans la plaque. */
function sources() {
  const borne = (v, min, max, defaut) => (Number.isFinite(+v) ? Math.min(max, Math.max(min, +v)) : defaut);
  return Object.entries(binome.etat.lire())
    .filter(([c, s]) => c.startsWith("source:") && s && typeof s === "object")
    .sort(([a], [b]) => a.localeCompare(b, binome.langue, { numeric: true }))
    .map(([cle, s]) => ({
      cle,
      nom: String(s.nom ?? binome.texte("Source")),
      x: borne(s.x, 0, p.largeur, DEPART.x),
      y: borne(s.y, 0, p.hauteur, DEPART.y),
      cote: borne(s.cote, 0.1, Math.max(p.largeur, p.hauteur), DEPART.cote),
      puissance: borne(s.puissance, 0, 10000, 0),
    }));
}

const ranger = ({ cle, ...s }) => binome.etat.ecrire(cle, s);

function dire(texte) {
  $("erreur").hidden = !texte;
  $("erreur").textContent = texte;
}

function preparer(neuve) {
  if (!module) return;
  const plaque = {
    largeur: p.largeur,
    hauteur: p.hauteur,
    epaisseur: p.epaisseur,
    ambiante: p.ambiante,
    echange: p.echange,
    conductivite: materiau.conductivite,
    densite: materiau.densite,
    capacite: materiau.capacite,
    sources: sources().map(({ x, y, cote, puissance }) => ({ x, y, cote, puissance })),
  };
  const texte = JSON.stringify(plaque);
  if (!neuve && texte === donnees) return;
  donnees = texte;
  grille = module.preparer({ ...plaque, neuve });
  temperatures = module.avancer({ secondes: 0 });
  peindre();
}

/** Du froid au chaud : une seule teinte, de plus en plus contrastée avec le fond. */
function colorer() {
  const c = $("degrade").getContext("2d", { willReadFrequently: true });
  const degrade = c.createLinearGradient(0, 0, 256, 0);
  ["surface-2", "serie-2", "text"].forEach((jeton, i) => degrade.addColorStop(i / 2, binome.theme.couleur(jeton)));
  c.fillStyle = degrade;
  c.fillRect(0, 0, 256, 1);
  palette = new Uint32Array(c.getImageData(0, 0, 256, 1).data.buffer);
}

function peindre() {
  if (!temperatures) return;
  const toile = $("carte");
  const { colonnes, lignes } = grille;
  if (toile.width !== colonnes) toile.width = colonnes;
  if (toile.height !== lignes) toile.height = lignes;
  const m = module.mesurer(null);
  // L'échelle part de l'air ; dix degrés au moins, sinon le froid paraîtrait chaud.
  const etendue = Math.max(10, m.max - p.ambiante);
  const image = new ImageData(colonnes, lignes);
  const pixels = new Uint32Array(image.data.buffer);
  for (let i = 0; i < pixels.length; i++) {
    const part = (temperatures[i] - p.ambiante) / etendue;
    pixels[i] = palette[Math.max(0, Math.min(255, Math.round(part * 255)))];
  }
  toile.getContext("2d").putImageData(image, 0, 0);
  $("froide").textContent = `${dixieme.format(p.ambiante)} °C`;
  $("chaude").textContent = `${dixieme.format(p.ambiante + etendue)} °C`;
  const temps = m.temps < 90 ? `${dixieme.format(m.temps)} s` : `${dixieme.format(m.temps / 60)} min`;
  const lecture = binome.texte("{temps} · max {max} °C · moyenne {moyenne} °C", { temps, max: dixieme.format(m.max), moyenne: dixieme.format(m.moyenne) });
  $("lecture").textContent = m.stable && m.temps > 0 ? binome.texte("{lecture} · stable", { lecture }) : lecture;
  toile.setAttribute(
    "aria-label",
    binome.texte("Plaque en {materiau}, {lecture}, le plus chaud à {x} mm du bord gauche et {y} mm du haut.", { materiau: materiau.nom, lecture, x: Math.round(m.x), y: Math.round(m.y) }),
  );
  // Plus rien ne bouge : inutile de calculer encore.
  if (m.stable && marche) arreter();
}

function arreter() {
  marche = false;
  $("lancer").textContent = binome.texte("Lancer");
}

function tourner(maintenant) {
  if (!marche) return;
  // Après une pause de l'onglet, le temps ne saute pas.
  const secondes = Math.min(0.05, (maintenant - derniere) / 1000) * Number($("vitesse").value);
  derniere = maintenant;
  temperatures = module.avancer({ secondes });
  peindre();
  requestAnimationFrame(tourner);
}

/** Les poignées et la liste suivent l'état ; un champ en cours de saisie garde sa valeur. */
function montrer() {
  const liste = sources();
  $("aucune").hidden = liste.length > 0;
  accorder($("plaque"), ".source", liste, poignee, (b, s) => {
    b.style.left = `${(s.x / p.largeur) * 100}%`;
    b.style.top = `${(s.y / p.hauteur) * 100}%`;
    b.style.width = `${(s.cote / p.largeur) * 100}%`;
    b.style.height = `${(s.cote / p.hauteur) * 100}%`;
    b.setAttribute("aria-label", binome.texte("{nom}, {puissance} W, à {x} et {y} mm. Flèches pour la déplacer.", { nom: s.nom, puissance: nombre(s.puissance), x: Math.round(s.x), y: Math.round(s.y) }));
    b.querySelector("span").textContent = s.nom;
    cadrer(b, s);
  });
  accorder($("sources"), "li", liste, ligne, (li, s) => {
    for (const champ of li.querySelectorAll("input")) {
      if (champ !== document.activeElement) champ.value = champ.name === "nom" ? s.nom : nombre(s[champ.name]);
    }
    li.querySelector("button").setAttribute("aria-label", binome.texte("Retirer {nom}", { nom: s.nom }));
  });
}

/** Le carré à la taille vraie de la source, dans une zone à toucher plus grande. */
function cadrer(b, s) {
  const echelle = $("plaque").clientWidth / p.largeur;
  Object.assign(b.querySelector("i").style, { width: `${s.cote * echelle}px`, height: `${s.cote * echelle}px` });
}

/** Un élément par source, gardé d'une fois à l'autre : le focus reste. */
function accorder(parent, selecteur, liste, creer, mettre) {
  const la = new Map([...parent.querySelectorAll(selecteur)].map((e) => [e.dataset.cle, e]));
  for (const s of liste) {
    const e = la.get(s.cle) ?? creer(s.cle);
    la.delete(s.cle);
    e.dataset.cle = s.cle;
    if (!e.isConnected) parent.append(e);
    mettre(e, s);
  }
  for (const e of la.values()) e.remove();
}

const source = (cle) => sources().find((s) => s.cle === cle);

function deplacer(s, x, y) {
  const arrondi = (v, max) => Math.round(Math.min(max, Math.max(0, v)) * 2) / 2;
  return { ...s, x: arrondi(x, p.largeur), y: arrondi(y, p.hauteur) };
}

function poignee(cle) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "source";
  b.append(document.createElement("i"), document.createElement("span"));
  const sous = (e) => {
    const r = $("plaque").getBoundingClientRect();
    return deplacer(source(cle), ((e.clientX - r.left) / r.width) * p.largeur, ((e.clientY - r.top) / r.height) * p.hauteur);
  };
  b.addEventListener("pointerdown", (e) => b.setPointerCapture(e.pointerId));
  b.addEventListener("pointermove", (e) => {
    if (!b.hasPointerCapture(e.pointerId)) return;
    deplacee = sous(e);
    b.style.left = `${(deplacee.x / p.largeur) * 100}%`;
    b.style.top = `${(deplacee.y / p.hauteur) * 100}%`;
  });
  // Rangée une fois lâchée : un seul pas dans l'historique.
  b.addEventListener("pointerup", () => {
    if (deplacee) void ranger(deplacee);
    deplacee = null;
    suivre();
  });
  b.addEventListener("keydown", (e) => {
    const vers = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (!vers) return;
    e.preventDefault();
    const s = source(cle);
    const pas = e.shiftKey ? 5 : 1;
    void ranger(deplacer(s, s.x + vers[0] * pas, s.y + vers[1] * pas));
    suivre();
  });
  return b;
}

function ligne(cle) {
  const li = document.createElement("li");
  const champ = (name, props) => Object.assign(document.createElement("input"), { name, ...props });
  const etiquete = (texte, name) => {
    const label = document.createElement("label");
    label.append(texte, " ", champ(name, { inputMode: "decimal" }));
    return label;
  };
  li.append(
    champ("nom", { maxLength: 40, ariaLabel: binome.texte("Nom de la source") }),
    etiquete(binome.texte("Puissance (W)"), "puissance"),
    etiquete(binome.texte("Côté (mm)"), "cote"),
    Object.assign(document.createElement("button"), { type: "button", textContent: binome.texte("Retirer") }),
  );
  li.addEventListener("change", (e) => {
    const { name, value } = e.target;
    const v = name === "nom" ? value.trim() || binome.texte("Source") : Number(value.replace(",", "."));
    if (name === "nom" || (Number.isFinite(v) && v >= 0 && value.trim())) void ranger({ ...source(cle), [name]: v });
    e.target.blur();
    suivre();
  });
  li.querySelector("button").addEventListener("click", () => {
    void binome.etat.ecrire(cle, null);
    suivre();
    $("ajouter").focus();
  });
  return li;
}

function suivre() {
  montrer();
  preparer(false);
}

$("lancer").addEventListener("click", () => {
  if (marche) return arreter();
  marche = true;
  $("lancer").textContent = binome.texte("Pause");
  derniere = performance.now();
  requestAnimationFrame(tourner);
});
$("froid").addEventListener("click", () => {
  arreter();
  preparer(true);
});
$("ajouter").addEventListener("click", () => {
  const n = sources().reduce((m, s) => Math.max(m, Number(s.cle.slice(7)) || 0), 0) + 1;
  void ranger({ cle: `source:${n}`, ...DEPART, nom: binome.texte("Source {n}", { n }) });
  suivre();
  $("sources").lastElementChild.querySelector("input").focus();
});

$("plaque").style.setProperty("--forme", p.largeur / p.hauteur);
$("lancer").disabled = $("froid").disabled = true;
colorer();
montrer();
binome.theme.surChangement(() => {
  colorer();
  peindre();
});
new ResizeObserver(() => sources().forEach((s) => {
  const b = document.querySelector(`.source[data-cle="${CSS.escape(s.cle)}"]`);
  if (b) cadrer(b, s);
})).observe($("plaque"));
binome.etat.surChangement(suivre);
binome.rust().then(
  (m) => {
    module = m;
    $("lancer").disabled = $("froid").disabled = false;
    preparer(true);
  },
  (e) => dire(e.message),
);
