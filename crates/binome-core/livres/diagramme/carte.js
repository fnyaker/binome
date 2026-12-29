// Diagramme : un texte Mermaid, de l'état, d'un fichier ou d'un sujet du bus
// (voir l'aide du modèle), dessiné à chaque changement.
const $ = (id) => document.getElementById(id);
const { fichier, ecoute, selection } = binome.parametres.lire();
const choix = selection ? binome.canal(selection) : null;
const EXEMPLES = [
  [binome.texte("Organigramme"), binome.texte("flowchart LR\n  debut([Début]) --> choix{Tout est prêt ?}\n  choix -- oui --> livrer[Livrer]\n  choix -- non --> corriger[Corriger]\n  corriger --> choix")],
  [binome.texte("Séquence"), binome.texte("sequenceDiagram\n  participant A as Application\n  participant S as Serveur\n  A->>S: Demande\n  S-->>A: Réponse\n  Note over A,S: Tout est en direct")],
  [binome.texte("États"), binome.texte("stateDiagram-v2\n  [*] --> Repos\n  Repos --> Mesure: bouton\n  Mesure --> Repos: fini\n  Mesure --> Erreur: capteur absent\n  Erreur --> Repos: relancer")],
  [binome.texte("Gantt"), binome.texte("gantt\n  dateFormat YYYY-MM-DD\n  axisFormat %d/%m\n  section Conception\n  Schéma      :a, 2026-01-05, 5d\n  Routage     :b, after a, 6d\n  section Fabrication\n  Commande    :c, after b, 10d")],
  [binome.texte("Classes"), binome.texte("classDiagram\n  class Capteur {\n    +nom\n    +lire() nombre\n  }\n  class Température\n  Capteur <|-- Température")],
  [binome.texte("Base de données"), binome.texte("erDiagram\n  CLIENT ||--o{ COMMANDE : passe\n  COMMANDE ||--|{ LIGNE : contient\n  CLIENT {\n    int id\n    string nom\n  }")],
  [binome.texte("Carte mentale"), binome.texte("mindmap\n  root((Projet))\n    Électronique\n      Schéma\n      Routage\n    Logiciel\n      Firmware\n    Mécanique")],
];

/** Le texte montré, et celui du fichier tel qu'on l'a lu. */
let source = "";
let duDisque = "";
let ecrit = false;
let numero = 0;
let boite = null;
let choisis = new Set();

function placer({ k, x, y }) {
  const svg = $("dessin").firstElementChild;
  // La taille plutôt qu'une échelle : le texte reste net de près.
  if (svg) svg.style.width = `${boite[2] * k}px`;
  $("dessin").style.transform = `translate(${x}px, ${y}px)`;
}
const vue = Plan.naviguer($("vue"), {
  boite: () => boite,
  dessiner: placer,
  cliquer: (_x, _y, e) => choisir(document.elementsFromPoint(e.clientX, e.clientY).map((n) => n.closest("#dessin .node")).find(Boolean)),
  kMax: 1.5,
});
$("plus").onclick = () => vue.zoomer(1.4);
$("moins").onclick = () => vue.zoomer(1 / 1.4);
$("tout").onclick = () => vue.cadrer();

function regler() {
  const c = (jeton) => binome.theme.couleur(jeton);
  const police = getComputedStyle(document.body).fontFamily;
  const series = Object.fromEntries([1, 2, 3, 4, 5, 6, 7, 8].flatMap((i) => [[`pie${i}`, c(`serie-${i}`)], [`git${i - 1}`, c(`serie-${i}`)]]));
  mermaid.initialize({
    startOnLoad: false,
    // Un diagramme ne lance rien : ni script, ni lien vers ailleurs.
    securityLevel: "strict",
    suppressErrorRendering: true,
    theme: "base",
    fontFamily: police,
    themeVariables: {
      darkMode: binome.theme.sombre,
      fontFamily: police,
      fontSize: "14px",
      background: c("surface-1"),
      primaryColor: c("surface-2"),
      primaryTextColor: c("text"),
      primaryBorderColor: c("line-strong"),
      secondaryColor: c("surface-1"),
      tertiaryColor: c("surface-1"),
      lineColor: c("text-dim"),
      textColor: c("text"),
      noteBkgColor: c("surface-2"),
      noteTextColor: c("text"),
      noteBorderColor: c("line-strong"),
      errorBkgColor: c("surface-2"),
      errorTextColor: c("danger"),
      ...series,
    },
  });
}

/** L'erreur de Mermaid : sa ligne, l'extrait, puis son message (en anglais). */
function expliquer(e) {
  const brut = String(e?.message ?? e).trim();
  const lu = /^Error at line (\d+), column (\d+): (.*)\n([^]*)$/.exec(brut);
  if (lu) {
    const extrait = lu[4].split("\n").slice(0, 2).join("\n");
    return binome.texte("Erreur à la ligne {ligne}, colonne {colonne} :\n{extrait}\nMermaid dit : {message}", { ligne: lu[1], colonne: lu[2], extrait, message: lu[3] });
  }
  if (brut.startsWith("No diagram type")) return binome.texte("La première ligne doit dire le genre de diagramme : flowchart LR, sequenceDiagram, stateDiagram-v2, gantt…");
  return binome.texte("Ce diagramme ne se dessine pas. Mermaid dit : {message}", { message: brut });
}

/** Dessine le texte. Le dernier bon dessin reste tant que le nouveau a une erreur. */
async function dessiner() {
  const moi = ++numero;
  const texte = source;
  $("vide").hidden = texte.trim() !== "" || ecrit;
  $("vue").hidden = !$("vide").hidden;
  if (!texte.trim()) {
    boite = null;
    $("dessin").replaceChildren();
    $("erreur").hidden = true;
    return;
  }
  try {
    const { svg } = await mermaid.render(`dessin-${moi}`, texte);
    if (moi !== numero) return;
    const premier = boite === null;
    $("dessin").innerHTML = svg;
    const s = $("dessin").firstElementChild;
    const { width, height } = s.viewBox.baseVal;
    s.removeAttribute("width");
    s.removeAttribute("height");
    const avant = boite;
    boite = [0, 0, width, height];
    $("erreur").hidden = true;
    $("dessin").dataset.dessin = String(moi);
    // On garde l'endroit regardé, sauf au premier dessin ou s'il change de taille.
    if (premier || Math.abs(avant[2] - width) > width * 0.3 || Math.abs(avant[3] - height) > height * 0.3) vue.cadrer();
    else placer(vue.vue());
    marquer();
  } catch (e) {
    if (moi !== numero) return;
    $("erreur").textContent = expliquer(e);
    $("erreur").hidden = false;
    // Mermaid laisse parfois son essai dans la page.
    document.getElementById(`ddessin-${moi}`)?.remove();
  }
}

function recevoir(texte) {
  if (texte === source) return;
  source = texte;
  if (document.activeElement !== $("source")) $("source").value = texte;
  void dessiner();
}

// --- Choisir un nœud ----------------------------------------------------------

/** Ce qu'un nœud porte : son texte, et l'id qu'il a dans le diagramme. */
const nomsDe = (n) => [n.textContent.trim().replace(/\s+/g, " "), n.dataset.id ?? /^(?:.*-)?(?:flowchart|state|classId|entity)-(.+)-\d+$/.exec(n.id)?.[1]].filter(Boolean);
function marquer() {
  let un = false;
  for (const n of $("dessin").querySelectorAll(".node")) {
    const oui = nomsDe(n).some((x) => choisis.has(x));
    n.classList.toggle("choisi", oui);
    un ||= oui;
  }
  $("dessin").classList.toggle("choix", un);
}
function choisir(noeud) {
  const deja = noeud?.classList.contains("choisi");
  if (!noeud && choisis.size === 0) return;
  const ids = noeud && !deja ? [...new Set(nomsDe(noeud))] : [];
  choisis = new Set(ids);
  marquer();
  choix?.ecrire({ ids });
}
choix?.surChangement((d) => {
  choisis = new Set(Array.isArray(d?.ids) ? d.ids : []);
  marquer();
});

// --- Écrire le texte ------------------------------------------------------------

function ouvrirEcriture(oui) {
  ecrit = oui;
  $("ecrire").setAttribute("aria-pressed", String(oui));
  $("ecrire").textContent = oui ? binome.texte("Fermer le texte") : binome.texte("Modifier");
  $("source").hidden = !oui;
  $("source").value = source;
  if (oui) $("source").focus();
  void dessiner();
}
$("ecrire").onclick = () => ouvrirEcriture(!ecrit);

let attente;
const garder = () => {
  clearTimeout(attente);
  attente = undefined;
  if (!fichier) void binome.etat.ecrire("source", source);
};
$("source").oninput = () => {
  source = $("source").value;
  if (fichier) marquerFichier();
  clearTimeout(attente);
  attente = setTimeout(() => {
    garder();
    void dessiner();
  }, 300);
};
$("source").onblur = () => {
  if (attente !== undefined) garder();
};

function marquerFichier() {
  const change = source !== duDisque;
  $("enregistrer").hidden = !change;
  $("message").textContent = change ? binome.texte("Pas encore enregistré dans le fichier.") : "";
}
$("enregistrer").onclick = async () => {
  const texte = source;
  $("message").textContent = binome.texte("Enregistrement…");
  try {
    await binome.fichiers.ecrire(fichier, texte);
    duDisque = texte;
    marquerFichier();
    if (source === texte) $("message").textContent = binome.texte("Fichier enregistré.");
  } catch (e) {
    $("message").textContent = e.message;
  }
};

$("exemples").append(
  ...EXEMPLES.map(([nom, texte]) =>
    Object.assign(document.createElement("button"), {
      type: "button",
      textContent: nom,
      onclick: () => {
        source = texte;
        garder();
        if (fichier) marquerFichier();
        ouvrirEcriture(true);
      },
    }),
  ),
);

async function lireFichier() {
  if (source !== duDisque) {
    $("message").textContent = binome.texte("Le fichier a changé sur le disque : enregistrer le remplacera.");
    return;
  }
  let texte = "";
  try {
    texte = await binome.fichiers.lire(fichier);
    $("message").textContent = "";
  } catch (e) {
    $("message").textContent = e.message;
  }
  duDisque = texte;
  recevoir(texte);
}

binome.theme.surChangement(() => {
  regler();
  void dessiner();
});
regler();
if (ecoute) {
  $("ecrire").hidden = true;
  $("exemples").hidden = true;
  $("attente").textContent = binome.texte("En attente d'un diagramme sur « {sujet} ».", { sujet: ecoute });
  void binome.ecouter(ecoute, (d) => recevoir(String(d?.texte ?? "")));
} else if (fichier) {
  void binome.fichiers.surChangement(fichier, () => void lireFichier());
  void lireFichier();
} else {
  const lire = () => recevoir(String(binome.etat.lire("source") ?? ""));
  binome.etat.surChangement(() => {
    // Ce qu'on est en train d'écrire l'emporte sur ce qui vient d'ailleurs.
    if (attente === undefined) lire();
  });
  lire();
}
void dessiner();
