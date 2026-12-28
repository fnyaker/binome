// Vue 3D : une pièce ou un assemblage, à tourner, couper et mesurer. La
// bibliothèque « trois » lit les fichiers et tient la caméra ; « occt » lit la
// CAO dans un ouvrier (voir l'aide du modèle).
const $ = (id) => document.getElementById(id);
const { THREE } = Trois;
const { fichier, publie, selection } = binome.parametres.lire();
const sortie = publie ? binome.canal(publie, "projet") : null;
const choix = selection ? binome.canal(selection) : null;
const lireCao = Occt.lecteur();
const nombre = (v) => v.toLocaleString(binome.region, { maximumSignificantDigits: 5 });
const CHAMP = 35;
/** Au-delà, dessiner les arêtes coûterait plus que la pièce. */
const MAX_ARETES = 400000;

/** La pièce montrée : { objet, unite, noeuds, maillages, triangles }. */
let piece = null;
let choisis = [];
let mesure = false;
let depart = null;
let survol = null;
let coupe = null;

// --- La scène -------------------------------------------------------------------

const scene = new THREE.Scene();
const camera = new THREE.PerspectiveCamera(CHAMP, 1, 0.1, 1000);
camera.up.set(0, 0, 1);
const lampe = new THREE.DirectionalLight(undefined, 2.2);
lampe.position.set(-0.6, 1, 1.4);
camera.add(lampe, lampe.target);
lampe.target.position.set(0, 0, -1);
const ciel = new THREE.HemisphereLight(undefined, undefined, 1.6);
ciel.groundColor.setScalar(0.25);
scene.add(camera, ciel);
const matiereAretes = new THREE.LineBasicMaterial({ transparent: true, opacity: 0.7 });
let moteur = null;
try {
  moteur = new THREE.WebGLRenderer({ canvas: $("toile"), alpha: true, antialias: true });
} catch {
  // Dit plus bas, à la place de la pièce.
}
const gestes = new Trois.OrbitControls(camera, $("vue"));
gestes.addEventListener("change", () => demander());
// La molette d'une carte où l'on ne travaille pas reste au canevas.
$("vue").addEventListener("wheel", (e) => (gestes.enableZoom = e.ctrlKey || document.hasFocus()), { capture: true });
gestes.addEventListener("start", () => ($("depuis").value = ""));

let demande = 0;
/** Redessine une fois, à la prochaine image : rien ne tourne au repos. */
function demander() {
  demande ||= requestAnimationFrame(() => {
    demande = 0;
    dessiner();
  });
}

function dessiner() {
  const { clientWidth: l, clientHeight: h } = $("vue");
  if (!moteur || !piece || !l || !h) return;
  const densite = Math.min(window.devicePixelRatio || 1, 2);
  const taille = moteur.getSize(new THREE.Vector2());
  if (taille.x !== l || taille.y !== h || moteur.getPixelRatio() !== densite) {
    moteur.setPixelRatio(densite);
    moteur.setSize(l, h, false);
    camera.aspect = l / h;
  }
  // Le plus serré possible autour de la pièce : la profondeur reste précise.
  const d = camera.position.distanceTo(piece.centre);
  camera.near = Math.max(d - piece.rayon * 1.1, piece.rayon / 500);
  camera.far = d + piece.rayon * 1.1;
  camera.updateProjectionMatrix();
  camera.updateMatrixWorld();
  moteur.render(scene, camera);
  coter(l, h, densite);
}

function regarder(nom) {
  const b = piece && (Trois.boite(piece.objet) ?? piece.boite);
  if (!b) return;
  const { clientWidth: l, clientHeight: h } = $("vue");
  const direction = nom ? new THREE.Vector3(...Trois.VUES[nom]) : camera.position.clone().sub(gestes.target);
  const { position, cible, rayon } = Trois.placer(b, direction, CHAMP, l / h || 1);
  camera.position.copy(position);
  gestes.target.copy(cible);
  gestes.minDistance = rayon / 100;
  gestes.maxDistance = piece.rayon * 40;
  gestes.update();
  demander();
}
$("depuis").onchange = () => regarder($("depuis").value);
$("tout").onclick = () => regarder("");
new ResizeObserver(() => demander()).observe($("vue"));

$("vue").addEventListener("keydown", (e) => {
  const tour = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  const zoom = { "+": 1 / 1.2, "=": 1 / 1.2, "-": 1.2 }[e.key];
  if (!piece || e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.key === "f" || e.key === "F") regarder("");
  else if (tour || zoom) {
    const s = new THREE.Spherical().setFromVector3(camera.position.clone().sub(gestes.target).applyAxisAngle(new THREE.Vector3(1, 0, 0), -Math.PI / 2));
    if (tour) {
      s.theta += tour[0] * 0.15;
      s.phi += tour[1] * 0.15;
      s.makeSafe();
    } else s.radius *= zoom;
    camera.position.setFromSpherical(s).applyAxisAngle(new THREE.Vector3(1, 0, 0), Math.PI / 2).add(gestes.target);
    gestes.update();
    $("depuis").value = "";
  } else return;
  e.preventDefault();
});

// --- Les couleurs ----------------------------------------------------------------

function peindre() {
  if (!piece) return;
  const teinte = (jeton) => new THREE.Color(binome.theme.couleur(jeton));
  const neutre = teinte("text-dim").lerp(teinte("surface-1"), binome.theme.sombre ? 0 : 0.5);
  const encre = teinte("accent-surface");
  matiereAretes.color.copy(teinte("text"));
  const eclaires = new Set();
  for (const n of choisis) n.objet.traverse((o) => eclaires.add(o));
  for (const m of piece.maillages) {
    for (const x of [m.material].flat()) {
      if (x.userData.neutre) x.color.copy(neutre);
      x.side = THREE.DoubleSide;
      // Un rien en retrait : les arêtes ne se perdent pas dans les faces.
      Object.assign(x, { polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1 });
      x.wireframe = $("filaire").checked;
      x.emissive?.copy(encre);
      if (x.emissive) x.emissiveIntensity = eclaires.has(m) ? 0.55 : 0;
    }
  }
  for (const a of piece.aretes) a.visible = $("aretes").checked && !$("filaire").checked;
  demander();
}
$("filaire").onchange = peindre;
$("aretes").onchange = () => {
  tracerAretes();
  peindre();
};

function tracerAretes() {
  if (!$("aretes").checked || piece.aretes.length || piece.triangles > MAX_ARETES) return;
  for (const m of piece.maillages) {
    const a = new THREE.LineSegments(new THREE.EdgesGeometry(m.geometry, 25), matiereAretes);
    m.add(a);
    piece.aretes.push(a);
  }
}

// --- Couper -----------------------------------------------------------------------

function couper() {
  const oui = !$("coupe").hidden && piece !== null;
  coupe = oui ? Trois.coupe(piece.boite, $("axe").value, $("part").value / 100) : null;
  if (coupe && $("inverser").getAttribute("aria-pressed") === "true") coupe.negate();
  if (moteur) moteur.clippingPlanes = coupe ? [coupe] : [];
  demander();
}
$("couper").onclick = () => {
  $("coupe").hidden = !$("coupe").hidden;
  $("couper").setAttribute("aria-expanded", String(!$("coupe").hidden));
  couper();
};
$("axe").onchange = couper;
$("part").oninput = couper;
$("inverser").onclick = () => {
  $("inverser").setAttribute("aria-pressed", String($("inverser").getAttribute("aria-pressed") !== "true"));
  couper();
};

// --- Viser, choisir, mesurer --------------------------------------------------------

const rayon = new THREE.Raycaster();
/** Ce qui est sous le pointeur, coupe et pièces cachées comprises. */
function viser(e) {
  const c = $("vue").getBoundingClientRect();
  rayon.setFromCamera(new THREE.Vector2(((e.clientX - c.x) / c.width) * 2 - 1, 1 - ((e.clientY - c.y) / c.height) * 2), camera);
  const montre = (o) => !o || (o.visible && montre(o.parent));
  const vus = piece.maillages.filter(montre);
  return rayon.intersectObjects(vus, false).find((t) => !coupe || coupe.distanceToPoint(t.point) >= 0) ?? null;
}
const point = (e) => {
  const t = viser(e);
  const { clientWidth: l, clientHeight: h } = $("vue");
  return t && Trois.accrocher(t, camera, l, h, 12).toArray();
};

let appui = null;
$("vue").addEventListener("pointerdown", (e) => (appui = e.isPrimary && e.button === 0 ? [e.clientX, e.clientY] : null));
$("vue").addEventListener("pointermove", (e) => {
  if (!mesure || !piece || e.buttons) return;
  survol = point(e);
  demander();
});
$("vue").addEventListener("pointerup", (e) => {
  // Un clic, pas la fin d'un geste.
  if (!piece || !appui || Math.hypot(e.clientX - appui[0], e.clientY - appui[1]) > 5) return;
  appui = null;
  if (mesure) return poser(point(e));
  const t = viser(e);
  const n = t && [...piece.noeuds].reverse().find((x) => contient(x.objet, t.object));
  choisir(n ? (choisis.includes(n) ? [] : [n]) : []);
});
const contient = (parent, o) => o !== null && (o === parent || contient(parent, o.parent));

function choisir(noeuds) {
  if (noeuds.length === 0 && choisis.length === 0) return;
  montrerChoix(noeuds);
  void choix?.ecrire({ ids: [...new Set(noeuds.map((n) => n.nom))], sorte: "piece" });
}
function montrerChoix(noeuds) {
  choisis = noeuds;
  for (const [i, li] of [...$("pieces").children].entries()) li.querySelector("button").setAttribute("aria-pressed", String(noeuds.includes(piece.noeuds[i])));
  peindre();
}
let recus = [];
choix?.surChangement((d) => {
  recus = Array.isArray(d?.ids) ? d.ids : [];
  if (piece) suivreChoix();
});
/** Deux pièces du même nom : celle choisie ici reste seule éclairée. */
function suivreChoix() {
  if (choisis.length && choisis.every((n) => recus.includes(n.nom)) && recus.length === new Set(choisis.map((n) => n.nom)).size) return;
  montrerChoix(piece.noeuds.filter((n) => recus.includes(n.nom)));
}

const unite = () => piece?.unite ?? String(binome.etat.lire("unite") ?? "mm");
const mesures = () =>
  Object.entries(binome.etat.lire())
    .filter(([cle, m]) => cle.startsWith("mesure:") && [m?.a, m?.b].every((p) => Array.isArray(p) && p.length === 3))
    .map(([cle, m]) => ({ cle, nom: String(m.nom ?? ""), a: m.a, b: m.b, ordre: m.ordre ?? 0 }))
    .sort((x, y) => x.ordre - y.ordre);
const longueur = ({ a, b }) => Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
/** « po » se garde tel quel dans l'état ; il se dit dans la langue. */
const uniteDite = () => (unite() === "po" ? binome.texte("po") : unite());
const ecrire = (m) => `${nombre(longueur(m))} ${uniteDite()}`;

function mesurer(oui) {
  mesure = oui;
  depart = survol = null;
  $("mesurer").setAttribute("aria-pressed", String(oui));
  $("vue").classList.toggle("mesure", oui);
  $("consigne").hidden = !oui;
  $("consigne").textContent = binome.texte("Clique le premier point. Les coins s'accrochent.");
  demander();
}
$("mesurer").onclick = () => mesurer(!mesure);

function poser(p) {
  if (!p) return;
  if (!depart) {
    depart = p;
    $("consigne").textContent = binome.texte("Clique le second point.");
    return demander();
  }
  const m = { a: depart, b: p };
  if (longueur(m) === 0) return;
  depart = null;
  $("consigne").textContent = binome.texte("Mesure ajoutée. Clique un autre premier point, ou « Mesurer » pour finir.");
  const ordre = (mesures().at(-1)?.ordre ?? 0) + 1;
  void binome.etat.ecrire(`mesure:${Math.random().toString(36).slice(2, 10)}`, { nom: "", ordre, ...m });
  ouvrirPanneau(true);
}
window.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || !mesure) return;
  // Échap finit la mesure avant de rendre la carte à sa taille.
  e.stopImmediatePropagation();
  mesurer(false);
}, true);

/** Les mesures par-dessus la pièce, à taille d'écran. */
function coter(l, h, densite) {
  const c = $("cotes");
  if (c.width !== Math.round(l * densite) || c.height !== Math.round(h * densite)) [c.width, c.height] = [Math.round(l * densite), Math.round(h * densite)];
  const toile = c.getContext("2d");
  toile.setTransform(densite, 0, 0, densite, 0, 0);
  toile.clearRect(0, 0, l, h);
  const [encre, fond, texteCouleur] = ["accent-ink", "surface-1", "text"].map((j) => binome.theme.couleur(j));
  /** Le point à l'écran ; null derrière la caméra. */
  const ecran = (p) => {
    const q = new THREE.Vector3(...p).project(camera);
    return q.z > 1 ? null : [((q.x + 1) * l) / 2, ((1 - q.y) * h) / 2];
  };
  const rond = ([x, y]) => {
    toile.beginPath();
    toile.arc(x, y, 4, 0, 2 * Math.PI);
    toile.fillStyle = encre;
    toile.fill();
    toile.strokeStyle = fond;
    toile.lineWidth = 1.5;
    toile.stroke();
  };
  const trait = (a, b, texte) => {
    const [p, q] = [ecran(a), ecran(b)];
    if (!p || !q) return;
    for (const [couleur, large] of [[fond, 5], [encre, 2]]) {
      toile.strokeStyle = couleur;
      toile.lineWidth = large;
      toile.beginPath();
      toile.moveTo(...p);
      toile.lineTo(...q);
      toile.stroke();
    }
    rond(p);
    rond(q);
    toile.font = `600 12px ${getComputedStyle(document.body).fontFamily}`;
    toile.textAlign = "center";
    toile.textBaseline = "middle";
    const large = toile.measureText(texte).width + 12;
    const [mx, my] = [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
    toile.fillStyle = fond;
    toile.fillRect(mx - large / 2, my - 10, large, 20);
    toile.fillStyle = texteCouleur;
    toile.fillText(texte, mx, my + 1);
  };
  for (const m of mesures()) trait(m.a, m.b, m.nom ? binome.texte("{nom} : {valeur}", { nom: m.nom, valeur: ecrire(m) }) : ecrire(m));
  if (!mesure) return;
  if (depart && survol && longueur({ a: depart, b: survol }) > 0) trait(depart, survol, ecrire({ a: depart, b: survol }));
  else for (const p of [depart, survol]) if (p && ecran(p)) rond(ecran(p));
}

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

function listerPieces() {
  $("pieces").replaceChildren(
    ...piece.noeuds.map((n) => {
      const montre = el("input", { type: "checkbox", checked: n.objet.visible, title: binome.texte("Montrer") });
      montre.setAttribute("aria-label", binome.texte("Montrer {nom}", { nom: n.nom }));
      montre.onchange = () => {
        n.objet.visible = montre.checked;
        demander();
      };
      const li = el("li", {}, montre, el("button", { type: "button", textContent: n.nom, onclick: () => choisir(choisis.includes(n) ? [] : [n]) }));
      li.style.setProperty("--niveau", n.niveau);
      return li;
    }),
  );
}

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
        const ecarts = ["X", "Y", "Z"].map((axe, k) => `${axe} ${nombre(Math.abs(m.b[k] - m.a[k]))}`).join("   ");
        return el("li", {}, nom, el("b", { textContent: ecrire(m), title: ecarts }), x);
      }),
    );
  }
  if (!sortie || !piece) return;
  // Les lignes portent le nom de leur colonne, dans la langue de la carte.
  const [cote, valeur, enUnite] = [binome.texte("Cote"), binome.texte("Valeur"), binome.texte("Unité")];
  const lignes = liste.map((m, i) => ({ [cote]: m.nom || binome.texte("Mesure {n}", { n: i + 1 }), [valeur]: Number(longueur(m).toPrecision(6)), [enUnite]: uniteDite() }));
  const cle = JSON.stringify(lignes);
  // Le premier passage sans mesure ne vide pas ce que d'autres montrent.
  if (cle === envoyees || (envoyees === "" && lignes.length === 0)) return;
  envoyees = cle;
  sortie.ecrire({ colonnes: [cote, valeur, enUnite], lignes });
}

function ecrireFiche() {
  $("choix-unite").hidden = !piece || piece.unite !== null;
  $("unite").value = unite();
  if (!piece) return;
  const t = piece.boite.getSize(new THREE.Vector3()).toArray().map(nombre).join(" × ");
  $("fiche").textContent = [
    binome.texte("Encombrement : {taille}", { taille: `${t} ${uniteDite()}` }),
    binome.accord(piece.triangles, "{n} triangle", "{n} triangles"),
    ...(piece.triangles > MAX_ARETES ? [binome.texte("Trop de détails pour dessiner les arêtes.")] : []),
  ].join("\n");
}
$("unite").onchange = () => void binome.etat.ecrire("unite", $("unite").value);

// --- Lire le fichier ------------------------------------------------------------------

function dire(texte, erreur) {
  $("vide").hidden = !texte;
  $("attente").textContent = texte;
  $("attente").classList.toggle("erreur", erreur === true);
  for (const b of ["mesurer", "couper", "panneau", "depuis", "tout"]) $(b).disabled = Boolean(texte);
  if (!texte) return;
  ouvrirPanneau(false);
  mesurer(false);
  $("coupe").hidden = true;
  $("couper").setAttribute("aria-expanded", "false");
}

function retirer() {
  if (!piece) return;
  scene.remove(piece.objet);
  piece.objet.traverse((o) => {
    o.geometry?.dispose();
    for (const m of [o.material ?? []].flat()) if (m !== matiereAretes) m.dispose();
  });
  piece = null;
}

let tour = 0;
async function charger() {
  const moi = ++tour;
  let lue;
  try {
    const contenu = await binome.fichiers.lire(fichier);
    const octets = typeof contenu === "string" ? new TextEncoder().encode(contenu).buffer : contenu;
    if (moi !== tour) return;
    lue = await Trois.lire(fichier, octets, lireCao);
  } catch (e) {
    if (moi !== tour) return;
    retirer();
    return dire(binome.texte("« {fichier} » : {erreur}", { fichier, erreur: e.message }), true);
  }
  if (moi !== tour) return;
  // Relue : ce qu'on regarde, les pièces cachées et la pièce choisie restent.
  const avant = piece;
  const cachees = new Set(avant?.noeuds.filter((n) => !n.objet.visible).map((n) => n.nom));
  retirer();
  const maillages = [];
  let triangles = 0;
  lue.objet.traverse((o) => {
    if (!(o instanceof THREE.Mesh)) return;
    maillages.push(o);
    triangles += Trois.compter(o);
  });
  const boite = Trois.boite(lue.objet);
  piece = { ...lue, noeuds: Trois.arbre(lue.objet), maillages, triangles, boite, centre: boite.getCenter(new THREE.Vector3()), rayon: boite.getSize(new THREE.Vector3()).length() / 2 || 1, aretes: [] };
  for (const n of piece.noeuds) n.objet.visible = !cachees.has(n.nom);
  scene.add(piece.objet);
  choisis = [];
  dire("");
  $("toile").setAttribute("aria-label", binome.texte("Pièce {fichier}", { fichier }));
  tracerAretes();
  listerPieces();
  ecrireFiche();
  listerMesures();
  montrerChoix(piece.noeuds.filter((n) => recus.includes(n.nom)));
  couper();
  if (!avant) {
    $("depuis").value = "iso";
    regarder("iso");
  }
}

$("regler").onclick = () => void binome.reglages();
binome.theme.surChangement(peindre);
binome.etat.surChangement(() => {
  ecrireFiche();
  listerMesures();
  demander();
});
$("toile").addEventListener("webglcontextlost", (e) => {
  e.preventDefault();
  dire(binome.texte("Le navigateur a repris la 3D de cette carte : trop de vues 3D sont ouvertes.\nFermes-en une, puis recharge la carte."), true);
});
$("toile").addEventListener("webglcontextrestored", () => {
  dire("");
  peindre();
});
if (!moteur) {
  $("regler").hidden = true;
  dire(binome.texte("Ce navigateur n'affiche pas la 3D : WebGL est absent ou désactivé."), true);
} else if (fichier) {
  dire(binome.texte("Lecture du fichier…\nUne grosse pièce de CAO prend quelques secondes."));
  void binome.fichiers.surChangement(fichier, () => void charger());
  void charger();
} else dire(binome.texte("Aucune pièce.\nDonne un STEP, un STL, un 3MF, un OBJ ou un glTF, ou dépose-le sur le canevas."));
