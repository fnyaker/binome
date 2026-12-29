// Graphique : ses données viennent d'un sujet du bus, d'un fichier ou d'un
// texte collé (voir l'aide du modèle). La bibliothèque « donnees » les lit.
const $ = (id) => document.getElementById(id);
const p = binome.parametres.lire();
const max = Math.min(5000, Math.max(2, Math.round(p.points) || 300));
/** Au-delà, les couleurs ne se distinguent plus. */
const SERIES_MAX = 8;
const LIGNES_MAX = 500;
const choix = p.selection ? binome.canal(p.selection) : null;
/** Une autre allure de point par série : la couleur ne dit jamais tout. */
const POINTS = ["circle", "rect", "triangle", "rectRot", "crossRot", "star", "cross", "rectRounded"];

let table = null;
let colonnes = null;
let direct = false;
let graphique = null;
let enTable = false;
let masquees = new Set();
let choisis = new Set();

const teinte = (i) => binome.theme.couleur(`serie-${i + 1}`);
const transparente = (couleur, part) => `color-mix(in srgb, ${couleur} ${part * 100}%, transparent)`;
const nomDe = (l, rang) => (colonnes.abscisse < 0 ? rang + 1 : l[colonnes.abscisse]);
const sorteX = () => (colonnes.abscisse < 0 ? "nombre" : table.colonnes[colonnes.abscisse].sorte);
const avecUnite = (v) => (p.unite ? `${Donnees.ecrireNombre(v)} ${p.unite}` : Donnees.ecrireNombre(v));

function erreur(texte) {
  $("erreur").hidden = !texte;
  $("erreur").textContent = texte;
}

/** Une table à montrer, ou ce qui empêche de le faire. */
function montrer(lire) {
  try {
    table = lire();
    colonnes = Donnees.choisir(table, p.abscisse, p.series.split(","));
    const trop = colonnes.series.length - SERIES_MAX;
    colonnes.series = colonnes.series.slice(0, SERIES_MAX);
    $("message").textContent = trop > 0 ? binome.texte("Les {n} premières séries sont montrées sur {total} : choisis-les dans les réglages.", { n: SERIES_MAX, total: trop + SERIES_MAX }) : "";
    erreur("");
  } catch (e) {
    // Le dernier bon dessin reste : l'erreur dit ce qui n'a pas pu le remplacer.
    if (!graphique) table = null;
    erreur(e.message);
    return dispo();
  }
  dispo();
  dessiner();
}

function dispo() {
  const pret = table !== null && colonnes !== null;
  const attend = Boolean(p.ecoute || p.fichier);
  $("vide").hidden = pret || (attend && !$("erreur").hidden);
  $("saisie").hidden = attend;
  $("attente").hidden = !attend;
  $("attente").textContent = p.ecoute ? binome.texte("En attente de données sur « {sujet} ».", { sujet: p.ecoute }) : binome.texte("Lecture du fichier…");
  $("voir").hidden = !pret;
  $("dessin").hidden = !pret || enTable;
  $("table").hidden = !pret || !enTable;
  $("modifier").hidden = attend || !pret;
}

function options(forme) {
  const [texte, ligne] = [binome.theme.couleur("text-dim"), binome.theme.couleur("line")];
  const police = { family: getComputedStyle(document.body).fontFamily, size: 12 };
  const sorte = sorteX();
  const noms = sorte === "texte" || forme === "barres";
  const etendue = noms ? 0 : (table.lignes.at(-1)?.[colonnes.abscisse] ?? 0) - (table.lignes[0]?.[colonnes.abscisse] ?? 0);
  const titre = (t) => ({ display: Boolean(t), text: t, color: texte, font: police });
  return {
    responsive: true,
    maintainAspectRatio: false,
    animation: false,
    parsing: false,
    normalized: !noms,
    interaction: { mode: forme === "nuage" ? "nearest" : "index", intersect: false, axis: forme === "nuage" ? "xy" : "x" },
    onClick: (_, touches) => touches.length && choisir(touches[0].index),
    scales: {
      x: {
        type: noms ? "category" : "linear",
        stacked: forme === "aires",
        offset: forme === "barres",
        grid: { display: false },
        border: { color: ligne },
        title: titre(colonnes.abscisse < 0 || sorte === "date" ? "" : table.colonnes[colonnes.abscisse].nom),
        ticks: {
          color: texte,
          font: police,
          maxRotation: 45,
          autoSkipPadding: 12,
          callback(v) {
            if (noms) return this.getLabelForValue(v);
            return sorte === "date" ? Donnees.dateCourte(v, etendue) : Donnees.ecrireNombre(v);
          },
        },
        ...(!noms && sorte === "date" && {
          afterBuildTicks: (axe) => {
            const rondes = Donnees.graduations(axe.min, axe.max, Math.max(3, Math.floor(axe.width / 90)));
            if (rondes.length > 0) axe.ticks = rondes.map((value) => ({ value }));
          },
        }),
      },
      y: {
        stacked: forme === "aires",
        beginAtZero: forme === "barres" || forme === "aires",
        grid: { color: ligne },
        border: { display: false },
        title: titre(p.unite),
        ticks: { color: texte, font: police, maxTicksLimit: 7, callback: (v) => Donnees.ecrireNombre(v) },
      },
    },
    plugins: {
      legend: { display: false },
      decimation: { enabled: !noms && forme === "courbe", algorithm: "min-max" },
      tooltip: {
        backgroundColor: binome.theme.couleur("surface-2"),
        titleColor: binome.theme.couleur("text"),
        bodyColor: binome.theme.couleur("text"),
        borderColor: binome.theme.couleur("line-strong"),
        borderWidth: 1,
        cornerRadius: 10,
        padding: 10,
        titleFont: { ...police, weight: 600 },
        bodyFont: police,
        usePointStyle: true,
        callbacks: {
          title: ([i]) => {
            if (!i) return "";
            const x = i.raw.x;
            return noms ? String(i.label) : Donnees.ecrire(x, sorte);
          },
          label: (i) => ` ${binome.texte("{nom} : {valeur}", { nom: i.dataset.label, valeur: avecUnite(i.raw.y) })}`,
        },
      },
    },
  };
}

const texteX = (x) => (x === null ? "" : Donnees.ecrire(x, sorteX()));

function dessiner() {
  const forme = p.forme === "auto" ? Donnees.formeAuto(table, colonnes) : p.forme;
  const noms = sorteX() === "texte" || forme === "barres";
  const fond = binome.theme.couleur("surface-1");
  const surNoms = noms && choisis.size > 0 && table.lignes.some((l, i) => choisis.has(texteX(nomDe(l, i))));
  // Une ligne sans abscisse n'a pas de place ; une courbe va dans l'ordre.
  const lignes = table.lignes.map((l, i) => ({ x: nomDe(l, i), l })).filter(({ x }) => noms || x !== null);
  if (!noms && forme !== "nuage") lignes.sort((a, b) => a.x - b.x);
  const datasets = colonnes.series.map((c, i) => {
    const couleur = teinte(i);
    const vive = (rang) => (surNoms && !choisis.has(texteX(lignes[rang]?.x)) ? transparente(couleur, 0.3) : couleur);
    const courbe = forme === "courbe" || forme === "aires";
    return {
      label: table.colonnes[c].nom,
      hidden: masquees.has(table.colonnes[c].nom),
      data: lignes.map(({ x, l }, rang) => ({ x: noms ? rang : x, y: l[c] })),
      type: { courbe: "line", aires: "line", barres: "bar", nuage: "scatter" }[forme],
      borderColor: forme === "barres" ? fond : couleur,
      backgroundColor: forme === "aires" ? transparente(couleur, 0.25) : surNoms ? (k) => vive(k.dataIndex) : couleur,
      ...(forme === "barres" ? { borderWidth: { left: 1, right: 1 }, borderRadius: 4, maxBarThickness: 24, borderSkipped: "start" } : { borderWidth: courbe ? 2 : 1.5 }),
      fill: forme === "aires" ? "stack" : false,
      pointStyle: courbe ? "circle" : POINTS[i],
      // Des points seulement quand ils ne se touchent pas.
      pointRadius: forme === "nuage" ? 4 : lignes.length <= 30 ? 3 : 0,
      pointHoverRadius: 5,
      pointBackgroundColor: surNoms ? (k) => vive(k.dataIndex) : couleur,
      spanGaps: false,
    };
  });
  const donnees = { labels: noms ? lignes.map(({ x }) => texteX(x)) : undefined, datasets };
  if (graphique) {
    graphique.data = donnees;
    graphique.options = options(forme);
    graphique.update("none");
  } else graphique = new Chart($("toile"), { type: "line", data: donnees, options: options(forme) });
  const mots = { courbe: binome.texte("Courbes"), aires: binome.texte("Aires empilées"), barres: binome.texte("Barres"), nuage: binome.texte("Nuage de points") };
  $("toile").setAttribute("aria-label", binome.texte("{forme} : {series}. Le bouton « Valeurs » les montre en table.", { forme: mots[forme], series: datasets.map((d) => d.label).join(", ") }));
  legender();
  if (enTable) tabler();
}

function legender() {
  const derniere = (c) => table.lignes.findLast((l) => l[c] !== null)?.[c];
  $("legende").replaceChildren(
    ...colonnes.series.map((c, i) => {
      const { nom } = table.colonnes[c];
      const b = Object.assign(document.createElement("button"), { type: "button", title: masquees.has(nom) ? binome.texte("Montrer cette série") : binome.texte("Masquer cette série") });
      b.setAttribute("aria-pressed", String(!masquees.has(nom)));
      const carre = document.createElement("i");
      carre.style.setProperty("--teinte", `var(--serie-${i + 1})`);
      b.append(carre, nom);
      // En direct, la légende donne la valeur du moment.
      if (direct) b.append(Object.assign(document.createElement("span"), { className: "derniere", textContent: derniere(c) === undefined ? "" : avecUnite(derniere(c)) }));
      b.onclick = () => {
        if (!masquees.delete(nom)) masquees.add(nom);
        dessiner();
        [...$("legende").children][i].focus();
      };
      return b;
    }),
  );
}

function tabler() {
  const vues = [...(colonnes.abscisse < 0 ? [] : [colonnes.abscisse]), ...colonnes.series];
  const cellule = (balise, texte, sorte) => Object.assign(document.createElement(balise), { textContent: texte, className: sorte });
  const t = document.createElement("table");
  const tete = t.createTHead().insertRow();
  tete.append(...vues.map((c) => cellule("th", table.colonnes[c].nom, table.colonnes[c].sorte)));
  const corps = t.createTBody();
  // En direct, les plus récentes d'abord.
  const lignes = direct ? table.lignes.slice(-LIGNES_MAX).reverse() : table.lignes.slice(0, LIGNES_MAX);
  for (const l of lignes) {
    const tr = corps.insertRow();
    tr.append(...vues.map((c) => cellule("td", Donnees.ecrire(l[c], table.colonnes[c].sorte), table.colonnes[c].sorte)));
    tr.classList.toggle("choisie", colonnes.abscisse >= 0 && choisis.has(texteX(l[colonnes.abscisse])));
  }
  $("table").replaceChildren(t);
  if (table.lignes.length > LIGNES_MAX)
    $("table").append(Object.assign(document.createElement("p"), { className: "muted small", textContent: binome.texte("{n} lignes montrées sur {total}.", { n: LIGNES_MAX, total: Donnees.ecrireNombre(table.lignes.length) }) }));
}

$("voir").onclick = () => {
  enTable = !enTable;
  $("voir").setAttribute("aria-pressed", String(enTable));
  if (enTable) tabler();
  dispo();
  if (!enTable) dessiner();
};

/** Un clic sur un nom de l'abscisse le choisit, ou l'oublie. */
function choisir(rang) {
  const nom = sorteX() === "texte" ? table.lignes[rang]?.[colonnes.abscisse] : null;
  if (!nom) return;
  const ids = choisis.has(nom) ? [] : [nom];
  choisis = new Set(ids);
  dessiner();
  choix?.ecrire({ ids });
}
choix?.surChangement((d) => {
  choisis = new Set(Array.isArray(d?.ids) ? d.ids : []);
  if (table && colonnes) dessiner();
});
binome.theme.surChangement(() => table && colonnes && dessiner());

// --- D'où viennent les données ---------------------------------------------

/** Un redessin par image au plus, quel que soit le débit. */
let prevu = false;
function prevoir() {
  if (prevu) return;
  prevu = true;
  requestAnimationFrame(() => {
    prevu = false;
    const t = table;
    montrer(() => t);
  });
}

function recevoir(donnees, evenement) {
  let recu;
  try {
    recu = Donnees.deBus(donnees, evenement.horodatage);
  } catch (e) {
    erreur(e.message);
    return dispo();
  }
  if (Donnees.estPoint(recu)) {
    if (!direct) table = Donnees.tableDeFlux();
    direct = true;
    Donnees.ajouterPoint(table, recu, max);
  } else {
    direct = false;
    table = recu;
  }
  prevoir();
}

async function suivre() {
  // Les points déjà passés d'abord : la courbe ne part pas de rien.
  const passes = await binome.historique(p.ecoute, max).catch(() => []);
  passes.forEach((e) => recevoir(e.donnees, e));
  const dernier = passes.at(-1)?.horodatage ?? 0;
  await binome.ecouter(p.ecoute, (d, e) => e.horodatage > dernier && recevoir(d, e));
}

async function lireFichier() {
  try {
    const texte = await binome.fichiers.lire(p.fichier);
    if (typeof texte !== "string") throw new Error(binome.texte("Ce fichier n'est pas du texte."));
    montrer(() => Donnees.deTexte(texte));
  } catch (e) {
    erreur(binome.texte("« {fichier} » : {erreur}", { fichier: p.fichier, erreur: e.message }));
    dispo();
  }
}

const enTexte = (d) => (typeof d === "string" ? d : JSON.stringify(d, null, 2));
function lireEtat() {
  const d = binome.etat.lire("donnees");
  if (d === undefined || d === null || d === "") {
    table = null;
    erreur("");
    return dispo();
  }
  montrer(() => (typeof d === "string" ? Donnees.deTexte(d) : Donnees.deJson(d)));
}

$("vide").onsubmit = (e) => {
  e.preventDefault();
  const texte = $("colle").value;
  try {
    Donnees.choisir(Donnees.deTexte(texte), p.abscisse, p.series.split(","));
  } catch (x) {
    return erreur(x.message);
  }
  void binome.etat.ecrire("donnees", texte);
  montrer(() => Donnees.deTexte(texte));
};
$("modifier").onclick = () => {
  $("colle").value = enTexte(binome.etat.lire("donnees") ?? "");
  table = null;
  dispo();
  $("colle").focus();
};
$("regler").onclick = () => void binome.reglages();

if (p.ecoute) void suivre();
else if (p.fichier) {
  void binome.fichiers.surChangement(p.fichier, () => void lireFichier());
  void lireFichier();
} else {
  binome.etat.surChangement(() => {
    // Une saisie en cours n'est pas remplacée sous les doigts.
    if (document.activeElement !== $("colle")) lireEtat();
  });
  lireEtat();
}
dispo();
