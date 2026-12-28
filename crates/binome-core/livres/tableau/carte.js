// Tableau : ses lignes viennent de l'état, d'un fichier CSV ou d'un sujet du
// bus (voir l'aide du modèle).
const $ = (id) => document.getElementById(id);
const { fichier, publie, ecoute, selection } = binome.parametres.lire();
/** Les lignes partent à tout le projet, et ce qui est choisi se partage. */
const sortie = publie && !ecoute ? binome.canal(publie, "projet") : null;
const choix = selection ? binome.canal(selection) : null;
// À l'écoute, les colonnes arrivent avec les lignes.
let colonnes = ecoute ? [] : binome.parametres.lire("colonnes");
/** Les lignes venues d'ailleurs que de l'état : [{ cle, valeurs }]. */
let externes = [];
let separateur = ",";
/** Les lignes affichées, dans leur ordre, et les noms choisis. */
let rangees = [];
let choisis = new Set();
let modifie = false;
/** Le texte du fichier tel que la carte l'a lu ou écrit en dernier. */
let connu = null;
/** Compte les modifications, pour voir celles faites pendant un enregistrement. */
let saisies = 0;
let tri = null;
const lecture = Boolean(ecoute);

/** Un CSV en lignes de textes : guillemets, sauts de ligne dans une cellule,
 * virgule, point-virgule ou tabulation. */
function lireCsv(texte) {
  texte = texte.replace(/^\ufeff/, "");
  const premiere = texte.split("\n", 1)[0];
  const sep = [",", ";", "\t"].sort((a, b) => premiere.split(b).length - premiere.split(a).length)[0];
  const lignes = [];
  let ligne = [];
  let cellule = "";
  let dedans = false;
  const finir = () => {
    ligne.push(cellule);
    cellule = "";
  };
  const terminer = () => {
    finir();
    if (ligne.length > 1 || ligne[0] !== "") lignes.push(ligne);
    ligne = [];
  };
  for (let i = 0; i < texte.length; i++) {
    const c = texte[i];
    if (dedans) {
      if (c !== '"') cellule += c;
      else if (texte[i + 1] === '"') cellule += texte[++i];
      else dedans = false;
    } else if (c === '"' && cellule === "") dedans = true;
    else if (c === sep) finir();
    else if (c === "\n") terminer();
    else if (c !== "\r") cellule += c;
  }
  terminer();
  return { lignes, sep };
}

function ecrireCsv(lignes, sep) {
  const proteger = (v) => (v.includes(sep) || /["\n\r]/.test(v) ? `"${v.replaceAll('"', '""')}"` : v);
  return `${lignes.map((l) => l.map((v) => proteger(String(v ?? ""))).join(sep)).join("\n")}\n`;
}

const deLEtat = () =>
  Object.entries(binome.etat.lire())
    .filter(([cle, l]) => cle.startsWith("ligne:") && l && typeof l === "object")
    .sort(([a, x], [b, y]) => (x.ordre ?? 0) - (y.ordre ?? 0) || a.localeCompare(b))
    .map(([cle, l]) => ({ cle, ordre: l.ordre ?? 0, valeurs: l.valeurs ?? {} }));
const lignes = () => (fichier || ecoute ? externes : deLEtat());

function comparer(a, b) {
  const [x, y] = [a.valeurs[tri.id] ?? "", b.valeurs[tri.id] ?? ""];
  const nombres = x !== "" && y !== "" && !Number.isNaN(Number(x)) && !Number.isNaN(Number(y));
  return tri.sens * (nombres ? Number(x) - Number(y) : String(x).localeCompare(String(y), binome.langue));
}

function envoyer() {
  if (!sortie) return;
  const noms = colonnes.map((c) => [c.id, c.nom]);
  // Les noms à part : un objet JSON ne garde pas l'ordre de ses clés.
  const donnees = { colonnes: noms.map(([, nom]) => nom), lignes: lignes().map((l) => Object.fromEntries(noms.map(([id, nom]) => [nom, l.valeurs[id] ?? null]))) };
  sortie.ecrire(donnees);
}

function changer(l, colonne, valeur) {
  l.valeurs = { ...l.valeurs, [colonne.id]: valeur };
  if (fichier) marquer(true);
  else {
    $("message").textContent = "";
    void binome.etat.ecrire(l.cle, { ordre: l.ordre, valeurs: l.valeurs });
  }
  envoyer();
}

function marquer(oui) {
  modifie = oui;
  if (oui) saisies++;
  $("enregistrer").disabled = !oui;
  $("message").textContent = oui ? binome.texte("Modifications non enregistrées dans le fichier.") : "";
}

function cellule(l, c, rang) {
  const v = l.valeurs[c.id];
  if (lecture) return Object.assign(document.createElement("td"), { className: `lue ${c.sorte ?? ""}`, textContent: v ?? "" });
  const td = Object.assign(document.createElement("td"), { className: c.sorte ?? "" });
  const i = document.createElement("input");
  i.setAttribute("aria-label", binome.texte("{colonne}, ligne {n}", { colonne: c.nom, n: rang + 1 }));
  if (c.sorte === "case") {
    i.type = "checkbox";
    i.checked = v === true || v === "true";
    i.onchange = () => changer(l, c, i.checked);
  } else {
    i.value = v ?? "";
    if (c.sorte === "nombre") i.inputMode = "decimal";
    i.onchange = () => {
      const n = Number(i.value.trim().replace(",", "."));
      const nombre = c.sorte === "nombre" && i.value.trim() !== "";
      if (nombre && Number.isNaN(n)) {
        i.value = v ?? "";
        $("message").textContent = binome.texte("« {colonne} » attend un nombre.", { colonne: c.nom });
        return;
      }
      changer(l, c, nombre ? n : i.value);
    };
  }
  td.append(i);
  return td;
}

function dessiner() {
  const tete = document.createElement("tr");
  for (const c of colonnes) {
    const actif = tri?.id === c.id;
    const b = Object.assign(document.createElement("button"), {
      type: "button",
      textContent: `${c.nom}${actif ? (tri.sens > 0 ? " ↑" : " ↓") : ""}`,
      onclick: () => {
        tri = !actif ? { id: c.id, sens: 1 } : tri.sens > 0 ? { id: c.id, sens: -1 } : null;
        dessiner();
      },
    });
    const th = document.createElement("th");
    th.className = c.sorte ?? "";
    th.setAttribute("aria-sort", actif ? (tri.sens > 0 ? "ascending" : "descending") : "none");
    th.append(b);
    tete.append(th);
  }
  if (!lecture) tete.append(Object.assign(document.createElement("th"), { className: "actions" }));
  $("tete").replaceChildren(tete);
  $("vide").hidden = lignes().length > 0;
  $("vide").textContent = lecture
    ? binome.texte("Rien reçu sur « {sujet} » : la carte qui publie ce sujet n'a pas encore de lignes.", { sujet: ecoute })
    : binome.texte("Aucune ligne. Ajoutes-en une ci-dessous ; Entrée passe à la ligne suivante.");
  const liste = tri ? [...lignes()].sort(comparer) : lignes();
  rangees = liste;
  $("corps").replaceChildren(
    ...liste.map((l, rang) => {
      const tr = document.createElement("tr");
      tr.append(...colonnes.map((c) => cellule(l, c, rang)));
      if (!lecture) {
        const td = Object.assign(document.createElement("td"), { className: "actions" });
        const b = Object.assign(document.createElement("button"), { type: "button", className: "icon", textContent: "×", title: binome.texte("Supprimer la ligne") });
        b.setAttribute("aria-label", binome.texte("Supprimer la ligne {n}", { n: rang + 1 }));
        b.onclick = () => {
          if (fichier) {
            externes = externes.filter((x) => x !== l);
            marquer(true);
          } else void binome.etat.ecrire(l.cle, null);
          dessiner();
          envoyer();
        };
        td.append(b);
        tr.append(td);
      }
      return tr;
    }),
  );
  montrerChoix();
}

/** Une cellule peut porter plusieurs noms : « R1, R2 » dans une nomenclature. */
const noms = (v) => String(v ?? "").split(",").map((n) => n.trim()).filter(Boolean);
const estChoisie = (l) => colonnes.some((c) => noms(l.valeurs[c.id]).some((n) => choisis.has(n)));

/** Marque les lignes qui portent un nom choisi, ici ou dans une autre carte. */
function montrerChoix(defiler) {
  let premiere = null;
  [...$("corps").children].forEach((tr, i) => {
    const oui = choisis.size > 0 && estChoisie(rangees[i]);
    tr.classList.toggle("choisie", oui);
    tr.setAttribute("aria-selected", String(oui));
    if (oui) premiere ??= tr;
  });
  if (defiler) premiere?.scrollIntoView({ block: "nearest" });
}

/** L'humain est sur une ligne : sa première cellule remplie dit ce que c'est. */
function choisir(e) {
  const l = rangees[[...$("corps").children].indexOf(e.target.closest("tr"))];
  const premiere = colonnes.find((c) => noms(l?.valeurs[c.id]).length > 0);
  if (!premiere || estChoisie(l)) return;
  const ids = noms(l.valeurs[premiere.id]);
  choisis = new Set(ids);
  montrerChoix();
  choix.ecrire({ ids });
}
if (choix) {
  $("corps").addEventListener("click", choisir);
  $("corps").addEventListener("focusin", choisir);
  choix.surChangement((d) => {
    choisis = new Set(Array.isArray(d?.ids) ? d.ids : []);
    montrerChoix(true);
  });
}

// Entrée descend d'une ligne ; à la dernière, elle en ajoute une.
$("corps").onkeydown = (e) => {
  if (e.key !== "Enter" || !e.target.matches("input:not([type='checkbox'])")) return;
  e.preventDefault();
  const tr = e.target.closest("tr");
  const rang = [...tr.children].indexOf(e.target.parentElement);
  // Quitter la cellule écrit sa valeur.
  e.target.blur();
  if (tr.isConnected && !tr.nextElementSibling) $("ajouter").click();
  const i = [...$("corps").children].indexOf(tr);
  (i < 0 ? $("corps").lastElementChild : (tr.nextElementSibling ?? tr))?.children[rang]?.querySelector("input")?.focus();
};

$("pied").hidden = lecture;
$("ajouter").onclick = () => {
  if (fichier) {
    externes.push({ cle: "", valeurs: {} });
    marquer(true);
  } else {
    const ordre = (deLEtat().at(-1)?.ordre ?? 0) + 1;
    void binome.etat.ecrire(`ligne:${Math.random().toString(36).slice(2, 10)}`, { ordre, valeurs: {} });
  }
  dessiner();
  $("corps").lastElementChild?.querySelector("input")?.focus();
};

async function ouvrirFichier() {
  let texte = null;
  let echec = null;
  try {
    texte = await binome.fichiers.lire(fichier);
  } catch (e) {
    echec = e;
  }
  // Ce que la carte vient d'écrire lui revient : rien n'a changé.
  if (texte !== null && texte === connu) return;
  // Des modifications en cours ne sont pas écrasées par le disque.
  if (modifie) {
    $("message").textContent = binome.texte("Le fichier a changé sur le disque : enregistrer le remplacera.");
    return;
  }
  try {
    if (echec) throw echec;
    const lu = lireCsv(texte);
    connu = texte;
    separateur = lu.sep;
    const [noms = [], ...reste] = lu.lignes;
    colonnes = noms.map((nom, i) => ({ id: String(i), nom, sorte: "texte" }));
    externes = reste.map((l) => ({ cle: "", valeurs: Object.fromEntries(l.map((v, i) => [String(i), v])) }));
    marquer(false);
  } catch (e) {
    // Un fichier absent : la table commence avec les colonnes des paramètres.
    connu = null;
    externes = [];
    marquer(false);
    $("message").textContent = e?.message ?? String(e);
  }
  dessiner();
  envoyer();
}

$("enregistrer").onclick = async () => {
  $("message").textContent = binome.texte("Enregistrement…");
  const table = [colonnes.map((c) => c.nom), ...externes.map((l) => colonnes.map((c) => l.valeurs[c.id]))];
  const texte = ecrireCsv(table, separateur);
  const avant = connu;
  const saisie = saisies;
  connu = texte;
  try {
    await binome.fichiers.ecrire(fichier, texte);
    // Une cellule changée pendant l'écriture reste à enregistrer.
    if (saisies !== saisie) return;
    marquer(false);
    $("message").textContent = binome.texte("Fichier enregistré.");
  } catch (e) {
    connu = avant;
    $("message").textContent = e?.message ?? String(e);
  }
};

if (ecoute) {
  void binome.ecouter(ecoute, (d) => {
    const recues = Array.isArray(d?.lignes) ? d.lignes.filter((l) => l && typeof l === "object") : [];
    const noms = Array.isArray(d?.colonnes) ? d.colonnes.map(String) : [...new Set(recues.flatMap((l) => Object.keys(l)))];
    colonnes = noms.map((nom) => ({ id: nom, nom, sorte: "texte" }));
    externes = recues.map((valeurs) => ({ cle: "", valeurs }));
    $("message").textContent = "";
    dessiner();
  });
} else if (fichier) {
  $("enregistrer").hidden = false;
  void binome.fichiers.surChangement(fichier, () => void ouvrirFichier());
  void ouvrirFichier();
} else {
  // Une cellule en cours de saisie n'est pas redessinée sous les doigts : le
  // changement venu d'ailleurs paraît quand on la quitte.
  const enSaisie = () => document.activeElement?.matches("td input:not([type='checkbox'])");
  let attend = false;
  binome.etat.surChangement(() => {
    if (enSaisie()) attend = true;
    else dessiner();
    envoyer();
  });
  $("corps").addEventListener("focusout", () =>
    setTimeout(() => {
      if (!attend || enSaisie()) return;
      attend = false;
      dessiner();
    }),
  );
  envoyer();
}
dessiner();
