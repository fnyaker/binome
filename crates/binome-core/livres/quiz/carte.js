// Quiz et révisions (voir l'aide du modèle) : l'agent écrit « question:<id> »,
// la carte écrit « revision:<id> » et calcule les dates (docs/apprentissage.md).
const { nombre, intervalles, agent } = binome.parametres.lire();
const attentes = Apprendre.lireIntervalles(intervalles);
const combien = Math.min(10, Math.max(1, Math.round(nombre) || 3));
const $ = (id) => document.getElementById(id);

const element = (sorte, proprietes = {}, ...enfants) => {
  const e = Object.assign(document.createElement(sorte), proprietes);
  e.append(...enfants);
  return e;
};
const bouton = (textContent, onclick, className = "") => element("button", { type: "button", textContent, onclick, className });
const riche = (texte) => Apprendre.morceaux(String(texte)).map((m) => (m.code ? element("code", { textContent: m.texte }) : m.texte));

/** La question à l'écran, et la réponse donnée : elle reste jusqu'à « Suivante ». */
let courante = null;
let brouillon = "";

function questions() {
  const etat = binome.etat.lire();
  return Object.entries(etat)
    .filter(([cle, q]) => cle.startsWith("question:") && q && q.question && q.reponse)
    .map(([cle, q]) => {
      const id = cle.slice("question:".length);
      const choix = Array.isArray(q.choix) && q.choix[Number(q.bonne) - 1] !== undefined ? q.choix : null;
      return { ...q, id, choix, revision: etat[`revision:${id}`] };
    })
    .sort((a, b) => String(a.le).localeCompare(String(b.le)) || a.id.localeCompare(b.id));
}

/** Une demande à l'agent ; ce qui empêche se lit sous les boutons. */
async function demander(texte, dit) {
  $("refus").textContent = "";
  $("etat").textContent = "Envoi...";
  try {
    await binome.demander(texte, agent || undefined);
    $("etat").textContent = dit;
    return true;
  } catch (e) {
    $("etat").textContent = "";
    $("refus").textContent = e.message;
    return false;
  }
}

const quiz = (sur) =>
  demander(
    `Écris ${combien} question${combien > 1 ? "s" : ""} ${sur}, dans cette carte (${binome.carte.id}) : lire_carte en donne la forme.`,
    "Demandé : les questions arrivent ici.",
  );

async function repondre(q, su, choisi) {
  courante = { ...q, su, choisi };
  dessiner();
  $("zone").querySelector(".suivante").focus();
  await binome.etat.ecrire(`revision:${q.id}`, Apprendre.reviser(q.revision, su, Apprendre.jour(), attentes));
}

function source(texte) {
  const [, chemin, ligne] = /^(.+?)(?::(\d+))?$/.exec(String(texte).trim()) ?? [];
  if (!chemin) return "";
  const b = bouton(texte, () => binome.emettre("projet/fichier", ligne ? { chemin, ligne: Number(ligne) } : { chemin }), "discret mono");
  b.title = "Montrer dans la carte Code";
  return b;
}

function montrer(q) {
  const vue = [];
  if (q.notion) vue.push(element("p", { className: "etiquette", textContent: q.notion }));
  vue.push(element("p", { className: "question" }, ...riche(q.question)));
  if (q.code) vue.push(element("pre", { tabIndex: 0 }, element("code", { textContent: q.code })));
  const jugee = q.su !== undefined;
  if (q.choix)
    vue.push(
      element(
        "div",
        { className: "choix", role: "group", ariaLabel: "Réponses" },
        ...q.choix.map((c, i) => {
          const bonne = i === Number(q.bonne) - 1;
          const b = element("button", { type: "button", disabled: jugee, onclick: () => repondre(q, bonne, i) }, element("span", {}, ...riche(c)));
          if (jugee && bonne) b.className = "bonne";
          else if (jugee && i === q.choisi) b.className = "fausse";
          return b;
        }),
      ),
    );
  else if (!jugee && !q.vue) {
    const champ = element("textarea", { id: "essai", rows: 2, value: brouillon, placeholder: "Ta réponse d'abord, même incertaine" });
    champ.setAttribute("aria-label", "Ta réponse");
    champ.oninput = () => (brouillon = champ.value);
    const voir = bouton(
      "Voir la réponse",
      () => {
        courante = { ...q, vue: true };
        dessiner();
        $("zone").querySelector(".actions button").focus();
      },
      "primaire",
    );
    vue.push(champ, element("div", { className: "actions" }, voir));
  }
  if (!jugee && !q.vue) return vue;
  if (jugee) {
    const quand = Apprendre.dansCombien(Apprendre.reviser(q.revision, q.su, Apprendre.jour(), attentes).prochaine, Apprendre.jour());
    vue.push(element("p", { className: `verdict ${q.su ? "su" : "pas-su"}`, textContent: `${q.su ? "Juste." : "Pas encore."} Elle revient ${quand}.` }));
  } else if (brouillon.trim()) vue.push(element("p", { className: "aide", textContent: `Tu as répondu : ${brouillon.trim()}` }));
  vue.push(element("p", {}, ...riche(q.reponse)));
  if (q.source) vue.push(element("div", {}, source(q.source)));
  const actions = element("div", { className: "actions" });
  if (jugee)
    actions.append(
      bouton(
        "Suivante",
        () => {
          courante = null;
          brouillon = "";
          dessiner();
          ($("zone").querySelector("button, textarea") ?? $("recent")).focus();
        },
        "primaire suivante",
      ),
      bouton("Explique-moi", () =>
        demander(
          `Explique-moi autrement, avec un exemple du projet : « ${String(q.question).slice(0, 800)} »${brouillon.trim() ? ` J'avais répondu : « ${brouillon.trim().slice(0, 800)} »` : ""}`,
          "Demandé : l'explication arrive dans le fil.",
        ),
      ),
    );
  else actions.append(bouton("Je savais", () => repondre(q, true)), bouton("Pas encore", () => repondre(q, false)));
  vue.push(actions);
  return vue;
}

const accorder = (n, mot) => `${n} ${mot}${n > 1 ? "s" : ""}`;

const dessiner = () => Apprendre.garderFocus(document.body, redessiner);

function redessiner() {
  const jour = Apprendre.jour();
  const liste = questions();
  // La question à l'écran a pu être effacée par l'agent.
  if (courante && !liste.some((q) => q.id === courante.id)) courante = null;
  const q = courante ?? Apprendre.trier(liste, jour)[0];
  const b = Apprendre.bilan(liste, jour, attentes);
  const suite = b.prochaine ? Apprendre.dansCombien(b.prochaine, jour) : "";
  $("bilan").hidden = liste.length === 0;
  $("bilan").textContent = `${b.aRevoir} à revoir, ${b.enCours} en cours, ${accorder(b.acquises, "acquise")}`;
  $("zone").replaceChildren(
    ...(q
      ? montrer(q)
      : liste.length
        ? [element("p", { textContent: `Rien à revoir aujourd'hui. Prochaine question ${suite}.` })]
        : [
            element("p", { textContent: "Pas encore de question." }),
            element("p", { className: "aide", textContent: "Un agent en écrit sur ce qu'il vient de coder, ou sur une notion. Tu réponds, et chacune revient quand tu risques de l'oublier." }),
          ]),
  );
  $("toutes").hidden = liste.length === 0;
  $("toutes").querySelector("summary").textContent = `Toutes les questions (${liste.length})`;
  $("toutes")
    .querySelector("ul")
    .replaceChildren(
      ...liste.map((x) => {
        const quand = x.revision ? Apprendre.dansCombien(x.revision.prochaine, jour) : "nouvelle";
        const score = x.revision ? `, ${x.revision.reussis} sur ${x.revision.essais}` : "";
        const effacer = bouton("Effacer", () => Promise.all([`question:${x.id}`, `revision:${x.id}`].map((c) => binome.etat.ecrire(c, null))));
        effacer.setAttribute("aria-label", `Effacer : ${x.question}`);
        return element("li", {}, element("div", {}, element("p", {}, ...riche(x.question)), element("p", { className: "aide", textContent: quand + score })), effacer);
      }),
    );
}

$("recent").onclick = () => quiz("sur le code que tu viens d'écrire, ou à défaut sur le dernier changement du projet");
$("demande").onsubmit = async (e) => {
  e.preventDefault();
  const notion = $("notion").value.trim();
  if (!notion) return $("notion").focus();
  if (await quiz(`sur cette notion, avec des exemples du projet : « ${notion.slice(0, 500)} »`)) $("notion").value = "";
};
binome.etat.surChangement(() => {
  if (Object.keys(binome.etat.lire()).length) $("etat").textContent = "";
  dessiner();
});
dessiner();
