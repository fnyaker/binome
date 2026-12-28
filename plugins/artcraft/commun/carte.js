// Un logiciel ArtCraft dans une carte. Au repos, la carte ne charge rien ; le
// logiciel démarre au clic, prend le fichier du réglage et y enregistre. Avant
// ce fichier, emballer.sh met `APPLI` (appli.json et le poids du build) et
// `Logique` (logique.js).
const $ = (id) => document.getElementById(id);
/** Posé avant de recharger la page pour rouvrir le fichier aussitôt : c'est tout
 * ce qui survit au rechargement d'une page sans stockage. */
const ROUVRIR = "rouvrir";

/** La session du fichier ouvert, `null` au repos. */
let session = null;
let demarre = false;

const enOctets = (contenu) => (typeof contenu === "string" ? new TextEncoder().encode(contenu) : new Uint8Array(contenu));
const lire = async (chemin) => enOctets(await binome.fichiers.lire(chemin));

// ---- Au repos ----

async function montrerRepos() {
  const fichier = binome.parametres.lire("fichier");
  const trouves = fichier?.trim() ? await binome.fichiers.lister(fichier).catch(() => []) : [];
  // Ouvert entre-temps : le repos n'est plus à l'écran.
  if (session) return;
  const r = Logique.repos({ fichier, trouves, appli: APPLI });
  const pret = r.sorte === "pret";
  $("nom").textContent = pret ? r.nom : APPLI.nom;
  $("detail").textContent = pret ? r.taille : r.texte;
  $("avis-repos").textContent = r.avis ?? "";
  $("avis-repos").hidden = !r.avis;
  $("ouvrir").hidden = $("poids").hidden = !pret;
  $("ouvrir").onclick = () => void ouvrir(r.chemin);
  $("choisir").hidden = pret;
  $("choisir").className = pret ? "" : "primaire";
  $("repos").hidden = false;
  return r;
}

/** Rend la page à neuf : c'est ce qui rend la mémoire du logiciel. */
function recommencer(rouvrir) {
  window.name = rouvrir ? ROUVRIR : "";
  location.reload();
}

/** Le logiciel ne peut pas (ou plus) tourner. */
function tomber(titre, cause) {
  $("atelier").remove();
  $("panne-titre").textContent = titre;
  $("panne-cause").textContent = cause;
  $("panne").hidden = false;
  $("ouvrir").textContent = "Réessayer";
  $("repos").hidden = false;
  $("ouvrir").hidden = false;
  $("ouvrir").onclick = () => recommencer(true);
}

/** Ce qui manque au navigateur pour ces logiciels ; vide : rien. */
async function manque() {
  if (typeof WebAssembly !== "object") return "Ce navigateur ne sait pas lancer de logiciel (WebAssembly).";
  if (await navigator.gpu?.requestAdapter().catch(() => null)) return "";
  return document.createElement("canvas").getContext("webgl2")
    ? ""
    : "Ce navigateur ne sait pas dessiner ces logiciels (ni WebGL2 ni WebGPU). L'accélération graphique est peut-être éteinte dans ses réglages.";
}

// ---- Le logiciel ----

function etape(texte, pourcent = null) {
  $("etape").textContent = pourcent === null ? texte : `${texte} ${pourcent} %`;
  if (pourcent === null) $("progres").removeAttribute("value");
  else $("progres").value = pourcent;
}

/** Le module, en disant où en est sa lecture. */
async function chargerModule() {
  const r = await fetch(binome.plugin.adresse(`${APPLI.id}-web_bg.wasm`));
  if (!r.ok) throw new Error(`Le module de ${APPLI.nom} est introuvable (${r.status}).`);
  let lus = 0;
  const compter = new TransformStream({
    transform(morceau, sortie) {
      lus += morceau.length;
      etape(`Chargement de ${APPLI.nom}`, Logique.pourcent(lus, APPLI.poids));
      sortie.enqueue(morceau);
    },
    flush: () => etape(`Démarrage de ${APPLI.nom}…`),
  });
  return new Response(r.body.pipeThrough(compter), { headers: { "content-type": "application/wasm" } });
}

/** Le presse-papiers direct est fermé aux cartes : copier passe par
 * l'événement « copy », qu'un geste de l'humain permet. */
function ouvrirPressePapiers() {
  const presse = navigator.clipboard;
  if (!presse) return;
  const copier = (contenus) => {
    let fait = false;
    const poser = (e) => {
      e.stopImmediatePropagation();
      e.preventDefault();
      for (const [type, texte] of contenus) e.clipboardData.setData(type, texte);
      fait = true;
    };
    window.addEventListener("copy", poser, true);
    document.execCommand("copy");
    window.removeEventListener("copy", poser, true);
    if (!fait) throw new Error("Copie refusée par le navigateur.");
  };
  presse.writeText = async (texte) => copier([["text/plain", texte]]);
  presse.write = async (objets) => {
    const types = objets[0].types.filter((t) => t.startsWith("text/"));
    if (types.length === 0) throw new Error("Copier une image n'est pas possible depuis une carte.");
    copier(await Promise.all(types.map(async (t) => [t, await (await objets[0].getType(t)).text()])));
  };
}

/** Le canvas du logiciel : ses touches et sa molette restent à lui. */
function poserScene() {
  const canvas = Object.assign(document.createElement("canvas"), { id: `${APPLI.id}_canvas`, tabIndex: 0 });
  canvas.dataset.host = "page";
  canvas.setAttribute("aria-label", APPLI.nom);
  // Le logiciel y écrit s'il ne démarre pas ; la carte le dit elle-même.
  const attente = Object.assign(document.createElement("div"), { id: `${APPLI.id}_loading`, hidden: true });
  $("scene").prepend(canvas, attente);
  canvas.addEventListener("wheel", (e) => (e.preventDefault(), e.stopPropagation()), { passive: false });
  // Sinon Échap rendrait la carte à sa taille, et Ctrl+Z annulerait dans le canevas.
  document.body.addEventListener("keydown", (e) => $("barre").contains(e.target) || e.stopPropagation());
  return canvas;
}

function montrerVue({ statut, avis }) {
  binome.travail(session.aPerdre());
  $("statut").textContent = statut.texte;
  $("statut").dataset.ton = statut.ton;
  $("bandeau").hidden = !avis;
  $("bandeau-texte").textContent = avis?.texte ?? "";
  $("bandeau-actions").replaceChildren(
    ...(avis?.actions ?? []).map(({ id, texte }) =>
      Object.assign(document.createElement("button"), { type: "button", textContent: texte, onclick: () => agir(id) }),
    ),
  );
}

const enregistrer = () => window[APPLI.id].execute("file.save", {});
/** Celles qui touchent à la page ; les autres sont à la session. */
const GESTES = { recharger: () => recommencer(true), quitter: () => recommencer(false), enregistrer };
const agir = (id) => (GESTES[id] ?? (() => session.agir(id)))();

async function ouvrir(chemin) {
  if (session) return;
  session = Logique.creerSession({
    chemin,
    lire: () => lire(chemin),
    ecrire: (octets) => binome.fichiers.ecrire(chemin, octets),
    changer: (vue) => demarre && montrerVue(vue),
  });
  $("repos").hidden = true;
  $("atelier").hidden = false;
  $("titre").textContent = $("titre").title = Logique.nomDe(chemin);
  etape(`Lecture de « ${Logique.nomDe(chemin)} »…`);
  try {
    const raison = await manque();
    if (raison) throw new Error(raison);
    const octets = await lire(chemin);
    session.ouvrir(octets);
    await binome.fichiers.surChangement(chemin, () => void session.disque());
    ouvrirPressePapiers();
    const canvas = poserScene();
    const sur = (nom, f) => canvas.addEventListener(`${APPLI.id}:${nom}`, (e) => f(e.detail ?? {}));
    sur("save", (d) => void session.enregistrer(d));
    sur("dirty", (d) => session.modifie(!!d.dirty));
    const pret = new Promise((ok, ko) => {
      sur("ready", ok);
      sur("failed", (d) => ko(new Error(d.error ?? d.message ?? "raison inconnue")));
    });
    const { default: init } = await import(binome.plugin.adresse(`${APPLI.id}-web.js`));
    await init({ module_or_path: chargerModule() });
    await pret;
    // Une copie : le logiciel pourrait garder ce qu'on lui donne.
    canvas.dispatchEvent(new CustomEvent(`${APPLI.id}:open`, { detail: { name: Logique.nomDe(chemin), bytes: octets.slice().buffer } }));
    demarre = true;
    montrerVue(session.vue());
    $("voile").remove();
    $("enregistrer").disabled = false;
    canvas.focus();
  } catch (e) {
    tomber(`${APPLI.nom} n'a pas pu s'ouvrir`, e.message);
  }
}

/** Le logiciel s'est arrêté net : le dire, plutôt qu'une image figée. */
function surArret(raison) {
  if (demarre && raison instanceof WebAssembly.RuntimeError)
    tomber(`${APPLI.nom} s'est arrêté`, "Ce qui n'était pas enregistré est perdu ; le fichier est resté comme au dernier enregistrement.");
}
window.addEventListener("error", (e) => surArret(e.error));
window.addEventListener("unhandledrejection", (e) => surArret(e.reason));

// ---- Départ ----

$("ouvrir").textContent = `Ouvrir dans ${APPLI.nom}`;
$("poids").textContent = `Prend environ ${APPLI.memoire} Mo de mémoire tant qu'il est ouvert.`;
$("mention").textContent = `Essai non officiel, sans lien avec les auteurs de ${APPLI.nom}.`;
$("choisir").onclick = () => void binome.reglages();
$("enregistrer").onclick = enregistrer;
$("fermer").onclick = () => (!demarre || session.fermer()) && recommencer(false);

const rouvrir = window.name === ROUVRIR;
window.name = "";
void montrerRepos().then((r) => {
  if (rouvrir && r?.sorte === "pret") void ouvrir(r.chemin);
});
// Le fichier paraît, change de taille ou s'en va pendant que la carte se repose.
const suivi = binome.parametres.lire("fichier")?.trim();
if (suivi) void binome.fichiers.surChangement(suivi, () => session || void montrerRepos());
