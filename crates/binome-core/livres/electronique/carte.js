// Électronique : un schéma ou un circuit de KiCad, à parcourir. La bibliothèque
// « plan » lit les fichiers et tient la vue (voir l'aide du modèle).
const $ = (id) => document.getElementById(id);
const { fichier, publie, selection } = binome.parametres.lire();
const sortie = publie ? binome.canal(publie, "projet") : null;
const choix = selection ? binome.canal(selection) : null;
const toile = $("toile").getContext("2d");
const nombre = (v) => v.toLocaleString(binome.region, { maximumSignificantDigits: 5 });

/** Les feuilles lues : { nom, chemin, lu, boite } ; un circuit n'en a qu'une. */
let feuilles = [];
let courante = 0;
let rendu = null;
let choisis = new Set();
let mesure = false;
let depart = null;
let survol = null;

const ici = () => feuilles[courante];
const vue = Plan.naviguer($("vue"), {
  boite: () => ici()?.boite ?? null,
  dessiner,
  cliquer,
  survoler: (point) => {
    if (!mesure) return;
    survol = point && accroche(point);
    dessiner();
  },
});
$("plus").onclick = () => vue.zoomer(1.4);
$("moins").onclick = () => vue.zoomer(1 / 1.4);
$("tout").onclick = () => vue.cadrer();

// --- Dessiner -------------------------------------------------------------------

function dessiner() {
  const { clientWidth: l, clientHeight: h } = $("vue");
  const densite = window.devicePixelRatio || 1;
  const c = $("toile");
  if (c.width !== Math.round(l * densite) || c.height !== Math.round(h * densite)) [c.width, c.height] = [Math.round(l * densite), Math.round(h * densite)];
  toile.setTransform(1, 0, 0, 1, 0, 0);
  toile.clearRect(0, 0, c.width, c.height);
  if (!ici()) return;
  const v = vue.vue();
  const police = getComputedStyle(document.body).fontFamily;
  // Une couleur se lit une fois par dessin, pas une fois par texte.
  const lues = new Map();
  const couleur = (j) => lues.get(j) ?? lues.set(j, binome.theme.couleur(j)).get(j);
  rendu(toile, v, { couleur, police, densite });
  if (ici().lu.sorte === "pcb") coter(v, densite, police);
}

/** Les mesures par-dessus le circuit, à taille d'écran. */
function coter(v, densite, police) {
  toile.setTransform(densite, 0, 0, densite, 0, 0);
  const [encre, fond, texteCouleur] = ["accent-ink", "surface-1", "text"].map((j) => binome.theme.couleur(j));
  const ecran = ([x, y]) => [x * v.k + v.x, y * v.k + v.y];
  const trait = (a, b, texte) => {
    const [p, q] = [ecran(a), ecran(b)];
    for (const [couleur, large] of [[fond, 5], [encre, 2]]) {
      toile.strokeStyle = couleur;
      toile.lineWidth = large;
      toile.beginPath();
      toile.moveTo(...p);
      toile.lineTo(...q);
      toile.stroke();
    }
    toile.font = `600 12px ${police}`;
    toile.textAlign = "center";
    toile.textBaseline = "middle";
    const large = toile.measureText(texte).width + 12;
    const [mx, my] = [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
    toile.fillStyle = fond;
    toile.fillRect(mx - large / 2, my - 10, large, 20);
    toile.fillStyle = texteCouleur;
    toile.fillText(texte, mx, my + 1);
  };
  const ecrire = (m) => `${nombre(longueur(m))} mm`;
  for (const m of mesures()) trait(m.a, m.b, m.nom ? binome.texte("{nom} : {valeur}", { nom: m.nom, valeur: ecrire(m) }) : ecrire(m));
  if (!mesure || !survol) return;
  if (depart) return trait(depart, survol, ecrire({ a: depart, b: survol }));
  const [x, y] = ecran(survol);
  toile.strokeStyle = encre;
  toile.lineWidth = 2;
  toile.strokeRect(x - 5, y - 5, 10, 10);
}

// --- Choisir un composant -----------------------------------------------------------

const composantsDe = (f) => f.lu.composants;
const repere = (ref) => feuilles.some((f) => composantsDe(f).some((c) => c.ref === ref));

function cliquer(x, y) {
  if (!ici()) return;
  if (mesure) return poser(accroche([x, y]));
  const ref = Plan.trouver(ici().lu.scene, x, y, 4 / vue.vue().k);
  const feuille = ici().lu.feuilles.find((f) => f.ref === ref);
  if (feuille) {
    const i = feuilles.findIndex((f) => f.chemin === `${ici().chemin}/${feuille.uuid}`);
    if (i >= 0) montrerFeuille(i);
    return;
  }
  choisir(ref && !choisis.has(ref) ? [ref] : []);
}

function choisir(refs) {
  if (refs.length === 0 && choisis.size === 0) return;
  eclairer(refs);
  void choix?.ecrire({ ids: refs, sorte: "composant" });
}

/** Éclaire des composants, en allant sur leur feuille. */
function eclairer(refs) {
  choisis = new Set(refs.filter(repere));
  if (choisis.size && ici() && !composantsDe(ici()).some((c) => choisis.has(c.ref))) {
    const i = feuilles.findIndex((f) => composantsDe(f).some((c) => choisis.has(c.ref)));
    if (i >= 0) montrerFeuille(i);
  }
  for (const b of $("composants").querySelectorAll("button")) b.setAttribute("aria-pressed", String(choisis.has(b.dataset.ref)));
  preparer();
  const b = choisis.size && Plan.boite(ici().lu.scene, (o) => choisis.has(o.ref));
  if (b) vue.montrer(b);
}
let recus = [];
choix?.surChangement((d) => {
  recus = Array.isArray(d?.ids) ? d.ids : [];
  if (ici() && (recus.length !== choisis.size || recus.some((r) => !choisis.has(r)))) eclairer(recus);
});

$("chercher").onchange = () => {
  const cherche = $("chercher").value.trim().toLowerCase();
  if (!cherche) return;
  const tous = feuilles.flatMap(composantsDe);
  // Le repère exact, sinon une valeur : « 100nF » éclaire tous les condensateurs.
  const exacts = tous.filter((c) => c.ref.toLowerCase() === cherche);
  const trouves = exacts.length ? exacts : tous.filter((c) => c.valeur.toLowerCase().includes(cherche));
  $("chercher").setCustomValidity(trouves.length ? "" : binome.texte("Aucun composant n'a ce repère ni cette valeur."));
  if (trouves.length) choisir([...new Set(trouves.map((c) => c.ref))]);
  else $("chercher").reportValidity();
};
$("chercher").oninput = () => $("chercher").setCustomValidity("");

// --- Mesurer un circuit ----------------------------------------------------------------

const accroche = ([x, y]) => Plan.accrocher(ici().lu.scene, x, y, 10 / vue.vue().k) || [x, y];
const mesures = () =>
  Object.entries(binome.etat.lire())
    .filter(([cle, m]) => cle.startsWith("mesure:") && Array.isArray(m?.a) && Array.isArray(m?.b))
    .map(([cle, m]) => ({ cle, nom: String(m.nom ?? ""), a: m.a, b: m.b, ordre: m.ordre ?? 0 }))
    .sort((x, y) => x.ordre - y.ordre);
const longueur = ({ a, b }) => Math.hypot(b[0] - a[0], b[1] - a[1]);

function mesurer(oui) {
  mesure = oui;
  depart = survol = null;
  $("mesurer").setAttribute("aria-pressed", String(oui));
  $("vue").classList.toggle("mesure", oui);
  $("consigne").hidden = !oui;
  $("consigne").textContent = binome.texte("Clique le premier point. Les pastilles et les coins s'accrochent.");
  dessiner();
}
$("mesurer").onclick = () => mesurer(!mesure);

function poser(p) {
  if (!depart) {
    depart = p;
    $("consigne").textContent = binome.texte("Clique le second point.");
    return dessiner();
  }
  const m = { a: depart, b: p };
  if (longueur(m) === 0) return;
  depart = null;
  $("consigne").textContent = binome.texte("Mesure ajoutée. Clique un autre premier point, ou « Mesurer » pour finir.");
  void binome.etat.ecrire(`mesure:${Math.random().toString(36).slice(2, 10)}`, { nom: "", ordre: (mesures().at(-1)?.ordre ?? 0) + 1, ...m });
  ouvrirPanneau(true);
}
window.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || !mesure) return;
  // Échap finit la mesure avant de rendre la carte à sa taille.
  e.stopImmediatePropagation();
  mesurer(false);
}, true);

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

function listerComposants() {
  const tous = [...new Map(feuilles.flatMap(composantsDe).map((c) => [c.ref, c])).values()].sort((a, b) => a.ref.localeCompare(b.ref, binome.langue, { numeric: true }));
  $("titre-composants").textContent = binome.texte("Composants ({n})", { n: tous.length });
  $("composants").replaceChildren(
    ...tous.map((c) => {
      const b = el("button", { type: "button", title: c.empreinte, onclick: () => choisir(choisis.has(c.ref) ? [] : [c.ref]) }, el("b", { textContent: c.ref }), el("span", { textContent: c.valeur }));
      b.dataset.ref = c.ref;
      return el("li", {}, b);
    }),
  );
  $("reperes").replaceChildren(...tous.map((c) => el("option", { value: c.ref, label: c.valeur })));
  if (!sortie) return;
  const table = Plan.nomenclature(tous);
  const cle = JSON.stringify(table);
  if (cle !== listerComposants.envoyee) sortie.ecrire(table);
  listerComposants.envoyee = cle;
}

function listerCouches() {
  const { couches, remarques } = ici().lu.scene;
  $("couches").replaceChildren(
    ...couches.map((c) => {
      const montree = el("input", { type: "checkbox", checked: c.visible, onchange: () => { c.visible = montree.checked; dessiner(); } });
      const teinte = document.createElement("i");
      teinte.style.setProperty("--teinte", `var(--${c.couleur})`);
      return el("li", {}, el("label", {}, montree, teinte, c.nom));
    }).reverse(),
  );
  $("remarques").textContent = [...manques, ...remarques].join("\n");
}

function listerMesures() {
  const liste = ici()?.lu.sorte === "pcb" ? mesures() : [];
  $("bloc-mesures").hidden = liste.length === 0;
  // Un nom en cours de saisie n'est pas redessiné sous les doigts.
  if ($("mesures").contains(document.activeElement)) return;
  $("mesures").replaceChildren(
    ...liste.map((m, i) => {
      const nom = el("input", { value: m.nom, placeholder: binome.texte("Mesure {n}", { n: i + 1 }), onchange: () => void binome.etat.ecrire(m.cle, { nom: nom.value.trim(), ordre: m.ordre, a: m.a, b: m.b }) });
      nom.setAttribute("aria-label", binome.texte("Nom de la mesure {n}", { n: i + 1 }));
      const x = el("button", { type: "button", textContent: "×", title: binome.texte("Supprimer la mesure"), onclick: () => void binome.etat.ecrire(m.cle, null) });
      x.setAttribute("aria-label", binome.texte("Supprimer la mesure {n}", { n: i + 1 }));
      return el("li", {}, nom, el("b", { textContent: `${nombre(longueur(m))} mm` }), x);
    }),
  );
}

const preparer = () => {
  rendu = Plan.preparer(ici().lu.scene, choisis);
  dessiner();
};

function montrerFeuille(i) {
  courante = i;
  $("feuille").value = String(i);
  preparer();
  listerCouches();
  vue.cadrer();
}
$("feuille").onchange = () => montrerFeuille(Number($("feuille").value));

// --- Lire les fichiers ------------------------------------------------------------------

/** Au-delà, un schéma s'appelle sans doute lui-même. */
const MAX_FEUILLES = 100;
let manques = [];

/** Lit le fichier et, pour un schéma, les feuilles qu'il appelle. */
async function lire() {
  const textes = new Map();
  const texteDe = (f) => textes.get(f) ?? textes.set(f, binome.fichiers.lire(f)).get(f);
  const lues = [];
  const absentes = new Set();
  const ouvrir = async (nom, chemin, f) => {
    const lu = Plan.lireKicad(await texteDe(f), chemin);
    const { scene } = lu;
    const moi = { nom, chemin: chemin || `/${lu.uuid}`, lu, boite: Plan.boite(scene, Plan.visible(scene)) ?? Plan.boite(scene) };
    lues.push(moi);
    for (const s of lu.feuilles) {
      if (lues.length >= MAX_FEUILLES) return;
      const cible = joindre(f, s.fichier);
      try {
        await ouvrir(s.nom || s.fichier, `${moi.chemin}/${s.uuid}`, cible);
      } catch (e) {
        absentes.add(binome.texte("Feuille « {feuille} » : {erreur}", { feuille: cible, erreur: e.message }));
      }
    }
  };
  await ouvrir(binome.texte("Première feuille"), "", fichier);
  return { lues, absentes: [...absentes] };
}

/** `../b.kicad_sch` depuis `dossier/a.kicad_sch`. */
function joindre(depuis, vers) {
  const out = depuis.split("/").slice(0, -1);
  for (const p of vers.split(/[\\/]/)) {
    if (p === "..") out.pop();
    else if (p && p !== ".") out.push(p);
  }
  return out.join("/");
}

function dire(texte, erreur) {
  $("vide").hidden = !texte;
  $("attente").textContent = texte;
  $("attente").classList.toggle("erreur", erreur === true);
  for (const b of ["chercher", "feuille", "mesurer", "panneau", "tout", "plus", "moins"]) $(b).disabled = Boolean(texte);
  if (texte) ouvrirPanneau(false);
}

let tour = 0;
async function charger() {
  const moi = ++tour;
  let lecture;
  try {
    lecture = await lire();
    if (!lecture.lues[0].boite) throw new Error(binome.texte("il est vide."));
  } catch (e) {
    if (moi !== tour) return;
    feuilles = [];
    return dire(binome.texte("« {fichier} » : {erreur}", { fichier, erreur: e.message }), true);
  }
  if (moi !== tour) return;
  // Relu : la feuille, la vue et les couches choisies restent.
  const avant = ici();
  const visibles = new Map(avant?.lu.scene.couches.map((c) => [c.nom, c.visible]));
  feuilles = lecture.lues;
  manques = lecture.absentes;
  courante = Math.max(0, feuilles.findIndex((f) => f.chemin === avant?.chemin));
  for (const c of ici().lu.scene.couches) c.visible = visibles.get(c.nom) ?? c.visible;
  dire("");
  const pcb = ici().lu.sorte === "pcb";
  $("mesurer").hidden = !pcb;
  $("toile").setAttribute("aria-label", pcb ? binome.texte("Circuit {fichier}", { fichier }) : binome.texte("Schéma {fichier}", { fichier }));
  $("feuille").hidden = feuilles.length < 2;
  $("feuille").replaceChildren(...feuilles.map((f, i) => el("option", { value: String(i), textContent: f.nom })));
  $("feuille").value = String(courante);
  listerComposants();
  listerCouches();
  listerMesures();
  rendu = Plan.preparer(ici().lu.scene, choisis);
  if (avant) dessiner();
  else vue.cadrer();
  if (recus.length || choisis.size) eclairer(recus.length ? recus : [...choisis]);
}

$("regler").onclick = () => void binome.reglages();
binome.theme.surChangement(() => dessiner());
binome.etat.surChangement(() => {
  listerMesures();
  dessiner();
});
if (fichier) {
  dire(binome.texte("Lecture du fichier…"));
  const suivre = (chemins) => {
    // Une feuille d'un autre projet ne relit pas celui-ci.
    const dossier = fichier.replace(/[^/]*$/, "");
    if (chemins.some((c) => c.chemin === fichier || c.chemin.startsWith(dossier))) void charger();
  };
  void binome.fichiers.surChangement(fichier, suivre);
  const { feuilles: motif } = binome.parametres.lire();
  if (motif && /\.kicad_sch$/i.test(fichier)) void binome.fichiers.surChangement(motif, suivre);
  void charger();
} else dire(binome.texte("Aucun schéma.\nDonne un .kicad_sch ou un .kicad_pcb, ou dépose-le sur le canevas."));
