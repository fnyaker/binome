// Prédictions (voir l'aide du modèle) : l'agent écrit « question:<id> » et
// « reponse:<id> », la carte « proposition:<id> » et « verdict:<id> » ; rien ne
// s'écrase quand les deux écrivent en même temps.
const $ = (id) => document.getElementById(id);
const FENETRE = 10;
const JUGEMENTS = [
  { juste: 1, nom: "Oui" },
  { juste: 0.5, nom: "En partie" },
  { juste: 0, nom: "Non" },
];

const element = (sorte, proprietes = {}, ...enfants) => {
  const e = Object.assign(document.createElement(sorte), proprietes);
  e.append(...enfants);
  return e;
};
const bouton = (textContent, onclick, className = "") => element("button", { type: "button", textContent, onclick, className });
const riche = (texte) => Apprendre.morceaux(String(texte)).map((m) => (m.code ? element("code", { textContent: m.texte }) : m.texte));

/** Ce qui s'écrit dans une question ouverte, gardé quand la carte se redessine. */
const brouillons = new Map();
const brouillon = (id) => brouillons.get(id) ?? brouillons.set(id, { texte: "", confiance: 50 }).get(id);

function lire() {
  const etat = binome.etat.lire();
  return Object.entries(etat)
    .filter(([cle, q]) => cle.startsWith("question:") && q && q.question)
    .map(([cle, q]) => {
      const id = cle.slice("question:".length);
      return { ...q, id, proposition: etat[`proposition:${id}`], reponse: etat[`reponse:${id}`], verdict: etat[`verdict:${id}`] };
    })
    .sort((a, b) => String(b.le).localeCompare(String(a.le)) || a.id.localeCompare(b.id));
}

function curseur(b, id) {
  const champ = element("input", { type: "range", id, min: 0, max: 100, step: 5, value: b.confiance });
  const valeur = element("output", { textContent: `${b.confiance} %` });
  champ.oninput = () => {
    b.confiance = Number(champ.value);
    valeur.textContent = `${b.confiance} %`;
  };
  return element("label", {}, "Confiance", champ, valeur);
}

/** Écrit ou envoie ; ce qui empêche se lit sous le formulaire. */
async function essayer(faire, dit) {
  $("refus").textContent = "";
  $("etat").textContent = dit ? "Envoi..." : "";
  try {
    await faire();
    $("etat").textContent = dit;
    return true;
  } catch (e) {
    $("etat").textContent = "";
    $("refus").textContent = e.message;
    return false;
  }
}

const suite = (id) => `Écris ta réponse dans l'état de la carte ${binome.carte.id}, clé « reponse:${id} »`;

function proposer(q) {
  const b = brouillon(q.id);
  const texte = b.texte.trim();
  if (!texte) return $(`texte-${q.id}`)?.focus();
  return essayer(async () => {
    await binome.demander(
      `Ma proposition à « ${String(q.question).slice(0, 1000)} » : « ${texte.slice(0, 2000)} » (sûr à ${b.confiance} %). ${suite(q.id)} : la tienne, pourquoi, et ce qui est juste ou non dans la mienne.`,
      q.par || undefined,
    );
    await binome.etat.ecrire(`proposition:${q.id}`, { texte, confiance: b.confiance, le: new Date().toISOString() });
  }, "Envoyé : la réponse de l'agent arrive ici.");
}

const passer = (q) =>
  essayer(async () => {
    await binome.demander(`Je passe : « ${String(q.question).slice(0, 1000)} ». ${suite(q.id)}, puis continue.`, q.par || undefined);
    await binome.etat.ecrire(`proposition:${q.id}`, { passe: true, le: new Date().toISOString() });
  }, "Envoyé : la réponse de l'agent arrive ici.");

const enonce = (q) => [
  element("p", { className: "question" }, ...riche(q.question)),
  ...(q.contexte ? [element("p", { className: "texte" }, ...riche(q.contexte))] : []),
];

function ouverte(q) {
  const b = brouillon(q.id);
  let champ;
  if (Array.isArray(q.choix) && q.choix.length) {
    champ = element("div", { className: "actions", role: "group", ariaLabel: "Ta proposition" });
    q.choix.forEach((c, i) => {
      const p = bouton(
        String(c),
        () => {
          b.texte = String(c);
          champ.querySelectorAll("button").forEach((x) => x.setAttribute("aria-pressed", String(x === p)));
        },
        "puce",
      );
      if (i === 0) p.id = `texte-${q.id}`;
      p.setAttribute("aria-pressed", String(b.texte === String(c)));
      champ.append(p);
    });
  } else {
    champ = element("textarea", { id: `texte-${q.id}`, rows: 2, value: b.texte, placeholder: "Ta proposition, et pourquoi", ariaLabel: "Ta proposition" });
    champ.oninput = () => (b.texte = champ.value);
  }
  return element(
    "article",
    {},
    ...enonce(q),
    champ,
    element("div", { className: "ligne" }, curseur(b, `confiance-${q.id}`)),
    element("div", { className: "actions" }, bouton("Proposer", () => proposer(q), "primaire"), bouton("Passer, donne ta réponse", () => passer(q))),
  );
}

const effacer = (q) =>
  Promise.all(["question", "proposition", "reponse", "verdict"].map((c) => binome.etat.ecrire(`${c}:${q.id}`, null)));

const mienne = (q) => element("p", {}, `${q.mienne ? "Tu en étais" : "Tu as dit"} `, ...(q.mienne ? [] : riche(`« ${q.proposition.texte} », `)), `sûr à ${q.proposition.confiance} %.`);

function aJuger(q) {
  const vue = element("article", {}, ...enonce(q));
  if (!q.proposition.passe) vue.append(mienne(q));
  if (q.reponse) vue.append(element("p", { className: "texte" }, ...riche(q.reponse.texte)));
  else if (!q.mienne) vue.append(element("p", { className: "aide", textContent: "L'agent n'a pas encore répondu ici." }));
  if (!q.proposition.passe) {
    const actions = element("div", { className: "actions", role: "group", ariaLabel: "Avais-tu raison ?" }, element("span", { textContent: "Avais-tu raison ?" }));
    for (const j of JUGEMENTS)
      actions.append(bouton(j.nom, () => binome.etat.ecrire(`verdict:${q.id}`, { juste: j.juste, le: new Date().toISOString() })));
    vue.append(actions);
  }
  if (q.mienne) vue.append(element("div", {}, bouton("Effacer", () => effacer(q), "discret")));
  return vue;
}

function calibration(paris) {
  if (paris.length === 0) return [];
  const score = Apprendre.score(paris);
  const lignes = Apprendre.tranches(paris).map((t) => {
    const juste = element("i");
    juste.style.width = `${t.juste}%`;
    const annonce = element("b");
    annonce.style.left = `${Math.min(t.annonce, 99)}%`;
    return element(
      "tr",
      {},
      element("td", { textContent: `${t.annonce} %` }),
      element("td", { className: "barre" }, element("span", { className: "piste", ariaHidden: "true" }, juste, annonce)),
      element("td", { textContent: `${t.juste} %` }),
      element("td", { textContent: t.n }),
    );
  });
  const vue = [
    element("h3", { textContent: "Ta confiance" }),
    element("p", { textContent: Apprendre.verdict(paris) }),
    element(
      "table",
      {},
      element("thead", {}, element("tr", {}, ...["Annoncé", "", "Juste", "Fois"].map((t) => element("th", { textContent: t })))),
      element("tbody", {}, ...lignes),
    ),
    element("p", { className: "aide", textContent: `Score de Brier : ${score} sur 100 (0 : parfait ; 25 : au hasard). Le trait est ce que tu annonces, la barre ce qui s'est vérifié.` }),
  ];
  const points = Apprendre.suivi(paris, FENETRE);
  if (points.length >= 5) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 100 100");
    svg.setAttribute("preserveAspectRatio", "none");
    const trait = document.createElementNS("http://www.w3.org/2000/svg", "polyline");
    const l = points.slice(4);
    const haut = Math.max(50, ...l);
    trait.setAttribute("points", (l.length > 1 ? l : [l[0], l[0]]).map((p, i, t) => `${(100 * i) / (t.length - 1)},${100 - (100 * p) / haut}`).join(" "));
    svg.append(trait);
    svg.setAttribute("aria-hidden", "true");
    vue.push(svg, element("p", { className: "aide", textContent: `Au fil du temps, sur tes ${FENETRE} dernières : de ${l[0]} à ${l.at(-1)}. Plus bas est mieux.` }));
  }
  return vue;
}

function passee(q) {
  const dit = q.verdict ? `${q.proposition.confiance} %, ${{ 1: "juste", 0.5: "juste en partie", 0: "faux" }[q.verdict.juste]}` : "passée";
  const actions = element("div", { className: "actions" });
  if (q.verdict) actions.append(bouton("Rejuger", () => binome.etat.ecrire(`verdict:${q.id}`, null)));
  actions.append(bouton("Effacer", () => effacer(q)));
  return element("li", {}, element("p", {}, ...riche(q.question)), element("p", { className: "aide", textContent: dit }), actions);
}

const dessiner = () => Apprendre.garderFocus(document.body, redessiner);

function redessiner() {
  const liste = lire();
  const finie = (q) => q.verdict || (q.proposition?.passe && q.reponse);
  const ouvertes = liste.filter((q) => !q.proposition);
  const attente = liste.filter((q) => q.proposition && !finie(q));
  const finies = liste.filter((q) => q.proposition && finie(q));
  $("ouvertes").replaceChildren(
    ...ouvertes.map(ouverte),
    ...(liste.length
      ? []
      : [
          element("p", { textContent: "Rien à prédire pour l'instant." }),
          element("p", { className: "aide", textContent: "Allume « Essaie d'abord » dans Réglages, Apprentissage : l'agent te demande ta proposition avant de donner la sienne. Ou note une prédiction à toi, et juge-la plus tard." }),
        ]),
  );
  $("a-juger").replaceChildren(...attente.map(aJuger));
  const jugees = finies.filter((q) => q.verdict).sort((a, b) => String(a.verdict.le).localeCompare(String(b.verdict.le)));
  $("calibration").replaceChildren(...calibration(jugees.map((q) => ({ sur: q.proposition.confiance, juste: q.verdict.juste }))));
  $("passees").hidden = finies.length === 0;
  $("passees").querySelector("summary").textContent = `Passées (${finies.length})`;
  $("passees").querySelector("ul").replaceChildren(...finies.map(passee));
}

const mien = { confiance: 50 };
$("ma-confiance").append(curseur(mien, "confiance-mienne"), element("button", { textContent: "Noter" }));
$("ajout").onsubmit = (e) => {
  e.preventDefault();
  const question = $("mienne").value.trim();
  if (!question) return $("mienne").focus();
  const id = Math.random().toString(36).slice(2, 10);
  const le = new Date().toISOString();
  void essayer(async () => {
    await binome.etat.ecrire(`proposition:${id}`, { texte: question, confiance: mien.confiance, le });
    await binome.etat.ecrire(`question:${id}`, { question, mienne: true, le });
    $("mienne").value = "";
  }, "");
};
binome.etat.surChangement(dessiner);
dessiner();
