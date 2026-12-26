// Débat (voir l'aide du modèle) : le flux « Débat » remplit la carte, l'humain
// tranche, et sa décision devient une note de la mémoire du projet.
const $ = (id) => document.getElementById(id);
const CAMPS = ["a", "b"];

const element = (sorte, proprietes = {}, ...enfants) => {
  const e = Object.assign(document.createElement(sorte), proprietes);
  e.append(...enfants);
  return e;
};
const bouton = (textContent, onclick, className = "") => element("button", { type: "button", textContent, onclick, className });
const riche = (texte) => Apprendre.morceaux(String(texte)).map((m) => (m.code ? element("code", { textContent: m.texte }) : m.texte));

/** Le débat lancé d'ici est-il en cours ? */
let enCours = false;
/** L'humain revient sur sa décision. */
let revient = false;
const choix = { camp: "", raison: "" };

const lignes = (v) => (Array.isArray(v) ? v : String(v ?? "").split("\n")).map((l) => String(l).replace(/^\s*(?:[-*•]|\d+[.)])\s+/, "").trim()).filter(Boolean);

async function essayer(faire, pendant, dit) {
  $("refus").textContent = "";
  $("etat").textContent = pendant;
  try {
    await faire();
    $("etat").textContent = dit;
  } catch (e) {
    $("etat").textContent = "";
    $("refus").textContent = e.message;
  }
}

async function lancer(d) {
  enCours = true;
  await essayer(
    async () => {
      for (const cle of ["debat:arguments", "debat:repliques", "verdict"]) await binome.etat.ecrire(cle, null);
      await binome.etat.ecrire("debat", { ...d, lance: new Date().toISOString() });
      await binome.flux.lancer("Débat", { question: d.question, position_a: d.a, position_b: d.b, repliques: d.repliques === true, carte: binome.carte.id });
    },
    "Les deux camps préparent leurs arguments. Une ou deux minutes.",
    "",
  );
  enCours = false;
  dessiner();
}

/** Ce qu'un camp défend, en une phrase. */
const these = (d, camps, camp) => {
  const i = CAMPS.indexOf(camp);
  return String(camps[i]?.these || d[camp] || `Position ${camp.toUpperCase()}`);
};

function trancher(d, camps) {
  return essayer(
    async () => {
      const autre = choix.camp === "a" ? "b" : "a";
      const decision =
        choix.camp === "aucun"
          ? `Ni l'un ni l'autre (${these(d, camps, "a")} ; ${these(d, camps, "b")}).`
          : `${these(d, camps, choix.camp)}\nÉcarté : ${these(d, camps, autre)}`;
      const raison = choix.raison.trim();
      const note = {
        titre: `Décision : ${d.question}`.replace(/\s+/g, " ").slice(0, 80).trim(),
        texte: `Question : ${d.question}\nDécision : ${decision}${raison ? `\nRaison : ${raison}` : ""}`.slice(0, 2000),
      };
      const ancienne = binome.etat.lire("verdict")?.memoire;
      let retenue;
      try {
        retenue = await binome.memoire.retenir(ancienne ? { ...note, id: ancienne } : note);
      } catch (e) {
        // La note a pu être effacée depuis : on en écrit une autre.
        if (!ancienne || !e.message.includes("introuvable")) throw e;
        retenue = await binome.memoire.retenir(note);
      }
      revient = false;
      await binome.etat.ecrire("verdict", { choix: choix.camp, raison, le: new Date().toISOString(), memoire: retenue.id });
    },
    "Envoi...",
    "Décision gardée dans la mémoire du projet : tous les agents la retrouvent.",
  );
}

function formulaire(d, camps) {
  const raison = element("textarea", { id: "raison", rows: 2, value: choix.raison, placeholder: "Ce qui t'a convaincu, avec tes mots" });
  raison.oninput = () => (choix.raison = raison.value);
  const groupe = element("div", { className: "actions", role: "group", ariaLabel: "Ta décision" });
  const valider = element("button", { textContent: "Trancher", className: "primaire", disabled: !choix.camp });
  for (const [camp, nom] of [["a", "A a raison"], ["b", "B a raison"], ["aucun", "Ni l'un ni l'autre"]]) {
    const p = bouton(
      nom,
      () => {
        choix.camp = camp;
        valider.disabled = false;
        groupe.querySelectorAll("button").forEach((x) => x.setAttribute("aria-pressed", String(x === p)));
      },
      "puce",
    );
    p.setAttribute("aria-pressed", String(choix.camp === camp));
    groupe.append(p);
  }
  const f = element("form", { id: "trancher" }, element("label", { textContent: "À toi de trancher", htmlFor: "raison" }), groupe, raison, element("div", {}, valider));
  f.onsubmit = (e) => {
    e.preventDefault();
    void trancher(d, camps);
  };
  return f;
}

function decision(d, camps, v) {
  const quoi = CAMPS.includes(v.choix) ? these(d, camps, v.choix) : "Ni l'un ni l'autre.";
  return element(
    "article",
    { className: "choisi" },
    element("p", { className: "etiquette", textContent: "Ta décision" }),
    element("p", {}, ...riche(quoi)),
    ...(v.raison ? [element("p", { className: "texte", textContent: v.raison })] : []),
    element(
      "div",
      { className: "actions" },
      bouton(
        "Le dire à l'agent",
        () =>
          essayer(
            () => binome.demander(`J'ai tranché. Question : ${d.question.slice(0, 1000)}\nDécision : ${quoi.slice(0, 1000)}${v.raison ? `\nRaison : ${v.raison.slice(0, 1500)}` : ""}\nTiens-en compte.`),
            "Envoi...",
            "Envoyé à l'agent.",
          ),
        "primaire",
      ),
      bouton("Changer d'avis", () => {
        revient = true;
        Object.assign(choix, { camp: v.choix, raison: v.raison ?? "" });
        dessiner();
        $("raison").focus();
      }),
    ),
  );
}

async function nouveau() {
  revient = false;
  Object.assign(choix, { camp: "", raison: "" });
  $("etat").textContent = "";
  $("refus").textContent = "";
  for (const id of ["question", ...CAMPS]) $(id).value = "";
  for (const cle of ["debat:arguments", "debat:repliques", "verdict", "debat"]) await binome.etat.ecrire(cle, null);
  dessiner();
  $("question").focus();
}

const dessiner = () => Apprendre.garderFocus(document.body, redessiner);

function redessiner() {
  const d = binome.etat.lire("debat");
  const lance = Boolean(d?.question && d.lance);
  $("depart").hidden = lance;
  if (!lance) {
    // Un agent a pu proposer la question.
    if (d?.question && !$("question").value) {
      $("question").value = d.question;
      for (const c of CAMPS) $(c).value = d[c] ?? "";
    }
    $("debat").replaceChildren();
    return;
  }
  const camps = binome.etat.lire("debat:arguments");
  const repliques = binome.etat.lire("debat:repliques");
  const verdict = binome.etat.lire("verdict");
  const vue = [element("h2", {}, ...riche(d.question))];
  if (!Array.isArray(camps)) {
    if (!enCours)
      vue.push(
        element("p", { className: "aide", textContent: "Pas encore d'arguments. S'ils n'arrivent pas, regarde le flux Débat ou relance." }),
        element("div", { className: "actions" }, bouton("Relancer", () => lancer(d), "primaire"), bouton("Nouveau débat", nouveau)),
      );
  } else {
    vue.push(
      element(
        "div",
        { className: "camps" },
        ...CAMPS.map((camp, i) =>
          element(
            "article",
            { className: verdict?.choix === camp ? "choisi" : "" },
            element("p", { className: "etiquette", textContent: `Position ${camp.toUpperCase()}` }),
            element("h3", {}, ...riche(these(d, camps, camp))),
            element("ul", {}, ...lignes(camps[i]?.arguments).map((l) => element("li", {}, ...riche(l)))),
            ...(camps[i]?.faille ? [element("p", { className: "aide" }, "Aurait tort si : ", ...riche(camps[i].faille))] : []),
            ...(repliques?.[i]?.texte ? [element("p", { className: "texte" }, "Réplique : ", ...riche(repliques[i].texte))] : []),
          ),
        ),
      ),
    );
    vue.push(verdict && !revient ? decision(d, camps, verdict) : formulaire(d, camps));
    if (!enCours) vue.push(element("div", {}, bouton("Nouveau débat", nouveau, "discret")));
  }
  $("debat").replaceChildren(...vue);
}

$("depart").onsubmit = (e) => {
  e.preventDefault();
  const question = $("question").value.trim();
  if (!question) return $("question").focus();
  void lancer({ question, a: $("a").value.trim(), b: $("b").value.trim(), repliques: $("repliques").checked });
};
binome.etat.surChangement(dessiner);
dessiner();
