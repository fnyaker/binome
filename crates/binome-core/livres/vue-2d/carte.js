// Vue 2D : un DXF, un SVG ou une image, à regarder de près et à mesurer. La
// bibliothèque « plan » lit le DXF et tient la vue (voir l'aide du modèle).
const $ = (id) => document.getElementById(id);
const { fichier, publie } = binome.parametres.lire();
const sortie = publie ? binome.canal(publie, "projet") : null;
const toile = $("toile").getContext("2d");
const nombre = (v) => v.toLocaleString(binome.region, { maximumSignificantDigits: 5 });

/** Le dessin montré : { boite, unite, scene?, element?, couches }. */
let dessin = null;
let rendu = null;
/** Le geste en cours : null, « mesurer » ou « calibrer », et son premier point. */
let geste = null;
let depart = null;
let survol = null;
let aCalibrer = null;

const vue = Plan.naviguer($("vue"), {
  boite: () => dessin?.boite ?? null,
  dessiner,
  cliquer,
  survoler: (point) => {
    survol = point && geste ? accroche(point) : point;
    $("position").textContent = point && dessin ? `${nombre(point[0] * echelle().parUnite)} ; ${nombre((dessin.scene ? -point[1] : point[1]) * echelle().parUnite)} ${echelle().unite}` : "";
    if (geste) dessiner();
  },
});
$("plus").onclick = () => vue.zoomer(1.4);
$("moins").onclick = () => vue.zoomer(1 / 1.4);
$("tout").onclick = () => vue.cadrer();

/** L'échelle réglée à la main, sinon l'unité du fichier. */
function echelle() {
  const e = binome.etat.lire("echelle");
  // « po » se garde tel quel dans l'état : le même dessin se lit dans les deux langues.
  if (e && e.parUnite > 0) return { parUnite: e.parUnite, unite: e.unite === "po" ? binome.texte("po") : String(e.unite ?? "") };
  return { parUnite: 1, unite: dessin?.unite ?? (dessin?.scene ? "" : "px") };
}

const mesures = () =>
  Object.entries(binome.etat.lire())
    .filter(([cle, m]) => cle.startsWith("mesure:") && Array.isArray(m?.a) && Array.isArray(m?.b))
    .map(([cle, m]) => ({ cle, nom: String(m.nom ?? ""), a: m.a, b: m.b, ordre: m.ordre ?? 0 }))
    .sort((x, y) => x.ordre - y.ordre);
const longueur = ({ a, b }) => Math.hypot(b[0] - a[0], b[1] - a[1]) * echelle().parUnite;

// --- Dessiner -------------------------------------------------------------------

function dessiner() {
  const { clientWidth: l, clientHeight: h } = $("vue");
  const densite = window.devicePixelRatio || 1;
  const c = $("toile");
  if (c.width !== Math.round(l * densite) || c.height !== Math.round(h * densite)) [c.width, c.height] = [Math.round(l * densite), Math.round(h * densite)];
  toile.setTransform(1, 0, 0, 1, 0, 0);
  toile.clearRect(0, 0, c.width, c.height);
  if (!dessin) return;
  const v = vue.vue();
  if (dessin.element) {
    const [x0, y0, x1, y1] = dessin.boite;
    Object.assign($("fond").style, { transform: `translate(${v.x + x0 * v.k}px, ${v.y + y0 * v.k}px)` });
    Object.assign(dessin.element.style, { width: `${(x1 - x0) * v.k}px`, height: `${(y1 - y0) * v.k}px`, imageRendering: v.k > 3 ? "pixelated" : "auto" });
  }
  const police = getComputedStyle(document.body).fontFamily;
  rendu?.(toile, v, { couleur: binome.theme.couleur, police, densite });
  coter(v, densite, police);
}

/** Les mesures par-dessus le dessin, à taille d'écran. */
function coter(v, densite, police) {
  toile.setTransform(densite, 0, 0, densite, 0, 0);
  const encre = binome.theme.couleur("accent-ink");
  const fond = binome.theme.couleur("surface-1");
  const ecran = ([x, y]) => [x * v.k + v.x, y * v.k + v.y];
  const trait = (a, b, texte) => {
    const [[ax, ay], [bx, by]] = [ecran(a), ecran(b)];
    // Un liseré du fond : la cote se lit sur n'importe quel dessin.
    for (const [couleur, large] of [[fond, 5], [encre, 2]]) {
      toile.strokeStyle = couleur;
      toile.lineWidth = large;
      toile.beginPath();
      toile.moveTo(ax, ay);
      toile.lineTo(bx, by);
      toile.stroke();
    }
    for (const [x, y] of [[ax, ay], [bx, by]]) {
      toile.fillStyle = encre;
      toile.beginPath();
      toile.arc(x, y, 4, 0, 2 * Math.PI);
      toile.fill();
    }
    toile.font = `600 12px ${police}`;
    toile.textAlign = "center";
    toile.textBaseline = "middle";
    const large = toile.measureText(texte).width + 12;
    const [mx, my] = [(ax + bx) / 2, (ay + by) / 2];
    toile.fillStyle = fond;
    toile.fillRect(mx - large / 2, my - 10, large, 20);
    toile.fillStyle = binome.theme.couleur("text");
    toile.fillText(texte, mx, my + 1);
  };
  const ecrire = (m) => `${nombre(longueur(m))} ${echelle().unite}`.trim();
  for (const m of mesures()) trait(m.a, m.b, m.nom ? binome.texte("{nom} : {valeur}", { nom: m.nom, valeur: ecrire(m) }) : ecrire(m));
  if (aCalibrer) trait(aCalibrer.a, aCalibrer.b, "?");
  if (!geste) return;
  if (depart && survol) trait(depart, survol, geste === "calibrer" ? "?" : ecrire({ a: depart, b: survol }));
  else if (survol) {
    const [x, y] = ecran(survol);
    toile.strokeStyle = encre;
    toile.lineWidth = 2;
    toile.strokeRect(x - 5, y - 5, 10, 10);
  }
}

// --- Mesurer --------------------------------------------------------------------

/** Le point remarquable tout près, sinon le point lui-même. */
const accroche = ([x, y]) => (dessin?.scene && Plan.accrocher(dessin.scene, x, y, 10 / vue.vue().k)) || [x, y];

function commencer(quoi) {
  geste = quoi;
  depart = null;
  aCalibrer = null;
  $("echelle").hidden = true;
  $("mesurer").setAttribute("aria-pressed", String(quoi === "mesurer"));
  $("vue").classList.toggle("mesure", quoi !== null);
  $("consigne").hidden = quoi === null;
  $("consigne").textContent = quoi === "calibrer" ? binome.texte("Clique les deux bouts d'une longueur que tu connais.") : binome.texte("Clique le premier point.");
  dessiner();
}
$("mesurer").onclick = () => commencer(geste === "mesurer" ? null : "mesurer");
$("calibrer").onclick = () => commencer("calibrer");

function cliquer(x, y) {
  if (!geste || !dessin) return;
  const point = accroche([x, y]);
  if (!depart) {
    depart = point;
    if (geste === "mesurer") $("consigne").textContent = binome.texte("Clique le second point.");
    return dessiner();
  }
  const m = { a: depart, b: point };
  if (m.a[0] === m.b[0] && m.a[1] === m.b[1]) return;
  if (geste === "calibrer") {
    commencer(null);
    aCalibrer = m;
    $("echelle").hidden = false;
    $("longueur").focus();
    return dessiner();
  }
  depart = null;
  $("consigne").textContent = binome.texte("Mesure ajoutée. Clique un autre premier point, ou « Mesurer » pour finir.");
  const ordre = (mesures().at(-1)?.ordre ?? 0) + 1;
  void binome.etat.ecrire(`mesure:${Math.random().toString(36).slice(2, 10)}`, { nom: "", ordre, ...m });
  ouvrirPanneau(true);
}
window.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || (!geste && !aCalibrer)) return;
  // Échap finit la mesure avant de rendre la carte à sa taille.
  e.stopImmediatePropagation();
  commencer(null);
}, true);
$("renoncer").onclick = () => commencer(null);
$("echelle").onsubmit = (e) => {
  e.preventDefault();
  const reelle = Number($("longueur").value.trim().replace(",", "."));
  if (!(reelle > 0)) {
    $("longueur").setCustomValidity(binome.texte("Un nombre plus grand que zéro."));
    $("longueur").reportValidity();
    return;
  }
  const parUnite = reelle / Math.hypot(aCalibrer.b[0] - aCalibrer.a[0], aCalibrer.b[1] - aCalibrer.a[1]);
  void binome.etat.ecrire("echelle", { parUnite, unite: $("unite").value });
  commencer(null);
};
$("longueur").oninput = () => $("longueur").setCustomValidity("");

// --- Panneau ----------------------------------------------------------------------

function ouvrirPanneau(oui) {
  $("cote").hidden = !oui;
  $("panneau").setAttribute("aria-expanded", String(oui));
}
$("panneau").onclick = () => ouvrirPanneau($("cote").hidden);

const el = (balise, props, ...enfants) => {
  const e = Object.assign(document.createElement(balise), props);
  e.append(...enfants);
  return e;
};

let envoyees = "";
function listerMesures() {
  const liste = mesures();
  $("sans-mesure").hidden = liste.length > 0;
  // Un nom en cours de saisie n'est pas redessiné sous les doigts.
  if (!$("mesures").contains(document.activeElement)) {
    $("mesures").replaceChildren(
      ...liste.map((m, i) => {
        const nom = el("input", { value: m.nom, placeholder: binome.texte("Mesure {n}", { n: i + 1 }), onchange: () => void binome.etat.ecrire(m.cle, { nom: nom.value.trim(), ordre: m.ordre, a: m.a, b: m.b }) });
        nom.setAttribute("aria-label", binome.texte("Nom de la mesure {n}", { n: i + 1 }));
        const x = el("button", { type: "button", textContent: "×", title: binome.texte("Supprimer la mesure"), onclick: () => void binome.etat.ecrire(m.cle, null) });
        x.setAttribute("aria-label", binome.texte("Supprimer la mesure {n}", { n: i + 1 }));
        return el("li", {}, nom, el("b", { textContent: `${nombre(longueur(m))} ${echelle().unite}` }), x);
      }),
    );
  }
  if (!sortie || !dessin) return;
  // Les lignes portent le nom de leur colonne, dans la langue de la carte.
  const [cote, valeur, enUnite] = [binome.texte("Cote"), binome.texte("Valeur"), binome.texte("Unité")];
  const lignes = liste.map((m, i) => ({ [cote]: m.nom || binome.texte("Mesure {n}", { n: i + 1 }), [valeur]: Number(longueur(m).toPrecision(6)), [enUnite]: echelle().unite }));
  const cle = JSON.stringify(lignes);
  // Le premier passage sans mesure ne vide pas ce que d'autres montrent.
  if (cle === envoyees || (envoyees === "" && lignes.length === 0)) return;
  envoyees = cle;
  sortie.ecrire({ colonnes: [cote, valeur, enUnite], lignes });
}

function listerCouches() {
  const { couches } = dessin;
  $("bloc-couches").hidden = couches.length < 2;
  $("couches").replaceChildren(
    ...couches.map((c) => {
      const boiteACocher = el("input", { type: "checkbox", checked: c.visible, onchange: () => { c.montrer(boiteACocher.checked); dessiner(); } });
      const teinte = document.createElement("i");
      teinte.style.setProperty("--teinte", `var(--${c.couleur ?? "text-dim"})`);
      return el("li", {}, el("label", {}, boiteACocher, teinte, c.nom));
    }),
  );
}

// --- Lire le fichier ------------------------------------------------------------------

/** Un SVG sans rien qui agisse ni aille chercher ailleurs. */
function nettoyer(texte) {
  const doc = new DOMParser().parseFromString(texte, "image/svg+xml");
  const svg = doc.documentElement;
  if (doc.querySelector("parsererror") || svg.localName !== "svg") throw new Error(binome.texte("Ce SVG ne se lit pas."));
  for (const e of [...svg.querySelectorAll("script, foreignObject, iframe, animate[attributeName=href], set[attributeName=href]")]) e.remove();
  for (const e of [svg, ...svg.querySelectorAll("*")])
    for (const a of [...e.attributes])
      if (/^on/i.test(a.name) || (a.localName === "href" && !/^(#|data:image\/)/.test(a.value.trim()))) e.removeAttributeNode(a);
  return document.importNode(svg, true);
}

const ENTIERE = /\.(png|jpe?g|webp)$/i;

async function ouvrir() {
  if (/\.dxf$/i.test(fichier)) {
    const lu = await binome.fichiers.lire(fichier);
    const scene = Plan.lireDxf(typeof lu === "string" ? lu : new TextDecoder("windows-1252").decode(lu));
    const cadre = Plan.boite(scene, Plan.visible(scene)) ?? Plan.boite(scene);
    const couches = scene.couches.map((c) => ({ nom: c.nom, couleur: c.couleur, get visible() { return c.visible; }, montrer: (oui) => (c.visible = oui) }));
    return { scene, boite: cadre, unite: scene.unite, couches, remarques: scene.remarques };
  }
  if (/\.svg$/i.test(fichier)) {
    const element = nettoyer(await binome.fichiers.lire(fichier));
    // L'encre d'un SVG est souvent noire : il se lit sur du papier.
    element.classList.add("papier");
    $("fond").replaceChildren(element);
    const vb = element.viewBox.baseVal;
    const [l, h] = [element.width.baseVal, element.height.baseVal].map((x) => (x.unitType === 2 ? 0 : x.value));
    const boite = vb?.width > 0 ? [0, 0, vb.width, vb.height] : [0, 0, l || 300, h || 150];
    if (!(vb?.width > 0)) element.setAttribute("viewBox", boite.join(" "));
    // Une largeur en mm avec une viewBox : le SVG connaît sa vraie taille.
    const reelle = element.width.baseVal;
    const mm = [6, 7].includes(reelle.unitType) ? reelle.valueInSpecifiedUnits * (reelle.unitType === 6 ? 10 : 1) : 0;
    element.removeAttribute("width");
    element.removeAttribute("height");
    const groupes = [...element.children].filter((g) => g.localName === "g" && (g.getAttribute("inkscape:label") || g.id));
    const couches = groupes.map((g) => ({ nom: g.getAttribute("inkscape:label") || g.id, get visible() { return g.style.display !== "none"; }, montrer: (oui) => (g.style.display = oui ? "inline" : "none") }));
    return { element, boite, unite: mm && Math.abs(mm / boite[2] - 1) < 1e-3 ? "mm" : null, mm: mm ? mm / boite[2] : 0, couches };
  }
  if (ENTIERE.test(fichier)) {
    const element = new Image();
    element.alt = "";
    element.src = await binome.fichiers.url(fichier);
    try {
      await element.decode();
    } catch {
      throw new Error(binome.texte("Cette image ne se lit pas."));
    }
    $("fond").replaceChildren(element);
    return { element, boite: [0, 0, element.naturalWidth, element.naturalHeight], unite: null, couches: [] };
  }
  throw new Error(binome.texte("Ce genre de fichier ne se montre pas ici : prends un DXF, un SVG, un PNG, un JPEG ou un WebP."));
}

function dire(texte, erreur) {
  $("vide").hidden = !texte;
  $("vue").hidden = Boolean(texte);
  $("attente").textContent = texte;
  $("attente").classList.toggle("erreur", erreur === true);
  for (const b of ["mesurer", "panneau", "tout", "plus", "moins"]) $(b).disabled = Boolean(texte);
  if (texte) $("cote").hidden = true;
}

let tour = 0;
async function charger() {
  const moi = ++tour;
  let lu;
  try {
    lu = await ouvrir();
  } catch (e) {
    if (moi !== tour) return;
    dessin = null;
    return dire(binome.texte("« {fichier} » : {erreur}", { fichier, erreur: e.message }), true);
  }
  if (moi !== tour) return;
  // Relu : ce qu'on regarde et les couches éteintes restent.
  const eteintes = new Map((dessin?.couches ?? []).map((c) => [c.nom, c.visible]));
  const meme = dessin && dessin.boite.every((x, i) => x === lu.boite[i]);
  dessin = lu;
  for (const c of lu.couches) if (eteintes.has(c.nom)) c.montrer(eteintes.get(c.nom));
  if (lu.scene) $("fond").replaceChildren();
  rendu = lu.scene ? Plan.preparer(lu.scene) : null;
  dire("");
  $("toile").setAttribute("aria-label", binome.texte("Dessin {fichier}", { fichier }));
  $("calibrer").hidden = lu.unite !== null;
  $("remarques").textContent = (lu.remarques ?? []).join("\n");
  listerCouches();
  listerMesures();
  if (meme) dessiner();
  else vue.cadrer();
}

$("regler").onclick = () => void binome.reglages();
binome.theme.surChangement(() => dessiner());
binome.etat.surChangement(() => {
  listerMesures();
  dessiner();
});
if (fichier) {
  dire(binome.texte("Lecture du fichier…"));
  $("regler").hidden = false;
  void binome.fichiers.surChangement(fichier, () => void charger());
  void charger();
} else dire(binome.texte("Aucun dessin.\nDonne un DXF, un SVG ou une image, ou dépose un DXF sur le canevas."));
