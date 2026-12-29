import { type Page, expect, test } from "@playwright/test";
import { join } from "node:path";

import { entetes, la, outil, projet } from "./reperes";
import { reglages } from "./rubriques";

// Apprendre en travaillant (docs/apprentissage.md) : quiz et révisions,
// prédictions et calibration, débat tranché par l'humain, badge de confiance,
// réglages et modèle de projet.

test.use({ viewport: { width: 1440, height: 900 } });

const capture = async (page: Page, nom: string) => {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};

const poser = async (page: Page, agent: string, modele: string, plus: object = {}) =>
  (await outil(page, agent, "creer_carte", { modele, x: 40, y: 40, ...plus })).split(" ")[1];
const ecrire = (page: Page, agent: string, id: string, etat: object) => outil(page, agent, "modifier_carte", { id, etat });
const cadre = (page: Page, id: string) => la(page, id).frameLocator("iframe");
const etatDe = async (page: Page, agent: string, id: string) => {
  const lu = await outil(page, agent, "lire_carte", { id });
  return JSON.parse(/^État : (.*)$/m.exec(lu)![1]);
};
/** Un jour écrit comme la carte l'écrit. */
const jour = (dans: number) => {
  const d = new Date();
  d.setDate(d.getDate() + dans);
  return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");
};
/** La carte tient dans sa largeur. */
const sansDebord = (page: Page, id: string) =>
  expect.poll(() => cadre(page, id).locator("body").evaluate((b) => b.scrollWidth - b.clientWidth)).toBeLessThanOrEqual(0);

const QUESTIONS = {
  "question:rc": {
    question: "Que devient la coupure du filtre si `C1` double ?",
    code: "R1 = 10 kΩ, C1 = 100 nF\nf = 1 / (2 * pi * R1 * C1)",
    choix: ["Elle double", "Elle est divisée par deux", "Elle ne change pas"],
    bonne: 2,
    reponse: "`f` est inversement proportionnelle à `C1` : le double de capacité, la moitié de la fréquence.",
    source: "docs/filtre.md:12",
    notion: "Filtre RC",
    le: "2026-01-01T10:00:00Z",
  },
  "question:volatile": {
    question: "Pourquoi `compteur` est-il déclaré `volatile` ?",
    reponse: "Une interruption le change : sans `volatile`, le compilateur peut garder une vieille valeur en registre.",
    notion: "Interruptions",
    le: "2026-01-02T10:00:00Z",
  },
};

test("un quiz se demande, se répond, et chaque question revient à son jour", async ({ page }) => {
  const agent = await projet(page, "Quiz");
  const id = await poser(page, agent, "quiz");
  const q = cadre(page, id);
  await expect(q.getByText("Pas encore de question.")).toBeVisible();
  await capture(page, "quiz-vide");

  // La demande part à l'agent, avec la carte où écrire.
  await q.getByRole("button", { name: "Quiz sur le code récent" }).click();
  await expect(q.getByRole("status")).toHaveText("Demandé : les questions arrivent ici.");
  await expect(page.locator(".chat-panel")).toContainText(`Écris 3 questions sur le code que tu viens d'écrire`);
  await expect(page.locator(".chat-panel")).toContainText(id);
  await q.getByLabel("Une notion à travailler").fill("pont diviseur");
  await q.getByLabel("Une notion à travailler").press("Enter");
  await expect(page.locator(".chat-panel")).toContainText("« pont diviseur »");

  await ecrire(page, agent, id, QUESTIONS);
  await expect(q.locator("#bilan")).toHaveText("2 à revoir, 0 en cours, 0 acquise");
  await expect(q.locator(".question")).toContainText("Que devient la coupure");
  await sansDebord(page, id);
  await capture(page, "quiz-question");
  await q.getByRole("button", { name: "Elle double" }).click();
  await expect(q.locator(".verdict")).toHaveText("Pas encore. Elle revient demain.");
  await expect(q.locator(".bonne")).toHaveText("Elle est divisée par deux");
  await expect(q.getByRole("button", { name: "docs/filtre.md:12" })).toBeVisible();
  await capture(page, "quiz-faux");
  await expect(q.getByRole("button", { name: "Suivante" })).toBeFocused();
  await page.keyboard.press("Enter");

  // Sans choix : on répond de tête, puis on se juge.
  await q.getByLabel("Ta réponse").fill("À cause de l'interruption");
  await q.getByRole("button", { name: "Voir la réponse" }).click();
  await expect(q.getByText("Tu as répondu : À cause de l'interruption")).toBeVisible();
  await q.getByRole("button", { name: "Je savais" }).click();
  await expect(q.locator(".verdict")).toHaveText("Juste. Elle revient dans 3 jours.");
  await q.getByRole("button", { name: "Suivante" }).click();
  await expect(q.getByText("Rien à revoir aujourd'hui. Prochaine question demain.")).toBeVisible();
  // La page montre sa réponse avant que le moteur l'ait reçue.
  const rc = { boite: 1, prochaine: jour(1), essais: 1, reussis: 0, su: false };
  await expect
    .poll(() => etatDe(page, agent, id))
    .toMatchObject({ "revision:rc": rc, "revision:volatile": { boite: 2, prochaine: jour(3), essais: 1, reussis: 1, su: true } });

  // Le jour venu, elle revient, même après un rechargement.
  await ecrire(page, agent, id, { "revision:rc": { ...rc, prochaine: jour(0) } });
  await page.reload();
  await expect(q.locator(".question")).toContainText("Que devient la coupure");
  await q.getByText("Toutes les questions (2)").click();
  await capture(page, "quiz-toutes");
  await q.getByRole("button", { name: /^Effacer : Que devient/ }).click();
  await expect(q.getByText("Toutes les questions (1)")).toBeVisible();
  await expect.poll(async () => Object.keys(await etatDe(page, agent, id)).sort()).toEqual(["question:volatile", "revision:volatile"]);
});

test("l'humain propose avant l'agent, juge, et sa confiance se suit", async ({ page }) => {
  const agent = await projet(page, "Prédictions");
  const id = await poser(page, agent, "predictions", { hauteur: 620 });
  const p = cadre(page, id);
  await expect(p.getByText("Rien à prédire pour l'instant.")).toBeVisible();
  await capture(page, "predictions-vide");
  await ecrire(page, agent, id, {
    "question:r": { question: "Quelle résistance pour la LED ?", contexte: "Sortie à 3,3 V, LED rouge (chute 1,8 V), 5 mA voulus.", par: "Assistant", le: "2026-01-02T10:00:00Z" },
    "question:bus": { question: "I2C ou SPI pour l'écran ?", choix: ["I2C", "SPI"], par: "Assistant", le: "2026-01-01T10:00:00Z" },
  });
  const led = p.locator("article", { hasText: "Quelle résistance" });
  await led.getByRole("button", { name: "Proposer" }).click();
  await expect(led.getByLabel("Ta proposition")).toBeFocused();
  await page.keyboard.type("300 ohms : (3,3 - 1,8) / 0,005");
  await led.getByRole("slider").focus();
  for (let i = 0; i < 6; i++) await page.keyboard.press("ArrowRight");
  await expect(led.locator("output")).toHaveText("80 %");
  // Une écriture d'ailleurs ne perd ni le texte ni la place du curseur.
  await ecrire(page, agent, id, { "question:autre": { question: "Autre ?", le: "2025-01-01T10:00:00Z" } });
  await expect(p.getByText("Autre ?")).toBeVisible();
  await expect(led.getByLabel("Ta proposition")).toHaveValue("300 ohms : (3,3 - 1,8) / 0,005");
  await expect(led.getByRole("slider")).toBeFocused();
  await sansDebord(page, id);
  await capture(page, "predictions-proposer");
  await led.getByRole("button", { name: "Proposer" }).click();
  await expect(p.locator("#a-juger")).toContainText("sûr à 80 %");
  await expect(page.locator(".chat-panel")).toContainText("Ma proposition à « Quelle résistance pour la LED ? »");

  // Passer outre : la réponse vient, sans rien juger.
  const bus = p.locator("article", { hasText: "I2C ou SPI" });
  await bus.getByRole("button", { name: "I2C" }).click();
  await expect(bus.getByRole("button", { name: "I2C" })).toHaveAttribute("aria-pressed", "true");
  await bus.getByRole("button", { name: "Passer, donne ta réponse" }).click();
  await expect(page.locator(".chat-panel")).toContainText("Je passe : « I2C ou SPI pour l'écran ? »");
  await ecrire(page, agent, id, {
    "reponse:r": { texte: "330 ohms, la valeur normalisée au-dessus : 4,5 mA. Ton calcul est juste." },
    "reponse:bus": { texte: "SPI : dix fois plus rapide." },
    "question:autre": null,
  });
  await expect(led).toContainText("330 ohms");
  await expect(bus).toHaveCount(0);
  await led.getByRole("button", { name: "Oui" }).click();
  await expect(p.locator("#calibration")).toContainText("Encore 4 prédictions jugées");

  // Une prédiction à soi, sans agent.
  await p.getByLabel("Une prédiction à toi").fill("Le courant au repos sera sous 20 µA");
  await p.getByRole("button", { name: "Noter" }).click();
  const mienne = p.locator("article", { hasText: "sous 20 µA" });
  await expect(mienne).toContainText("Tu en étais sûr à 50 %.");
  await capture(page, "predictions-juger");
  await mienne.getByRole("button", { name: "Non" }).click();

  const plus: Record<string, unknown> = {};
  [[90, 0], [90, 1], [85, 0], [60, 1], [95, 0.5], [70, 0]].forEach(([confiance, juste], i) => {
    const le = `2026-02-0${i + 1}T10:00:00Z`;
    plus[`question:x${i}`] = { question: `Question ${i}`, le };
    plus[`proposition:x${i}`] = { texte: "x", confiance, le };
    plus[`verdict:x${i}`] = { juste, le };
  });
  await ecrire(page, agent, id, plus);
  await expect(p.locator("#calibration")).toContainText("Trop sûr : tu annonces 78 % en moyenne, tu as raison 44 % du temps.");
  await expect(p.locator("#calibration tbody tr")).toHaveCount(3);
  await p.locator("#calibration").scrollIntoViewIfNeeded();
  await sansDebord(page, id);
  await capture(page, "predictions-calibration");
  await p.getByText("Passées (9)").click();
  await expect(p.locator("#passees")).toContainText("passée");
  await p.locator("#passees li", { hasText: "Question 0" }).getByRole("button", { name: "Rejuger" }).click();
  await expect(p.locator("#a-juger")).toContainText("Question 0");
});

test("un débat se lance d'une carte, l'humain tranche, sa décision va en mémoire", async ({ page }) => {
  const agent = await projet(page, "Débat");
  const id = await poser(page, agent, "debat", { hauteur: 700 });
  const d = cadre(page, id);
  await expect(d.getByRole("button", { name: "Lancer le débat" })).toBeVisible();
  await capture(page, "debat-vide");
  // Le faux harness répète sa consigne jusqu'à « Contexte joint » : la question
  // porte donc la plaidoirie.
  const camp = { these: "Un RC suffit", arguments: "- Simple\n- Pas cher", faille: "Trop de bruit" };
  await d.getByLabel("Ce qu'il faut trancher").fill(`${JSON.stringify(camp)}\n\nContexte joint :`);
  await d.getByRole("button", { name: "Lancer le débat" }).click();
  await expect(d.getByRole("status")).toContainText("Les deux camps préparent");
  await expect(d.locator(".camps article")).toHaveCount(2, { timeout: 20_000 });
  await expect(d.locator(".camps li")).toHaveText(["Simple", "Pas cher", "Simple", "Pas cher"]);
  await d.getByRole("button", { name: "Nouveau débat" }).click();
  await expect(d.getByRole("button", { name: "Lancer le débat" })).toBeVisible();
  // Le moteur a reçu l'effacement : arrivé après, il effacerait la suite.
  await expect.poll(async () => (await etatDe(page, agent, id)).debat ?? null).toBeNull();

  // Un agent propose le débat ; l'humain le lance. Ici, ses arguments sont déjà là.
  await ecrire(page, agent, id, { debat: { question: "Régulateur linéaire ou à découpage ?", a: "Linéaire", b: "À découpage" } });
  await expect(d.getByLabel("Ce qu'il faut trancher")).toHaveValue("Régulateur linéaire ou à découpage ?");
  await expect(d.getByLabel("Position A")).toHaveValue("Linéaire");
  await ecrire(page, agent, id, {
    debat: { question: "Régulateur linéaire ou à découpage pour la carte capteur ?", a: "Linéaire", b: "À découpage", lance: "2026-01-01T10:00:00Z" },
    "debat:arguments": [
      { these: "Linéaire : le bruit compte plus que le rendement", arguments: "Ondulation de 30 µV (fiche `TPS7A02`, p. 7)\nDeux condensateurs, aucune bobine\nÀ 2 mA, 3 mW perdus", faille: "Un courant moyen au-dessus de 50 mA : à mesurer" },
      { these: "À découpage : la pile dure deux fois plus", arguments: "Rendement de 90 % contre 55 % (`docs/alim.md:12`)\nPas d'échauffement", faille: "Un ADC qui perd plus de 2 bits : à essayer sur plaque" },
    ],
    "debat:repliques": [{ texte: "Le rendement ne compte qu'en veille." }, { texte: "Un filtre LC règle le bruit." }],
  });
  await expect(d.getByRole("heading", { name: "Linéaire : le bruit compte plus que le rendement" })).toBeVisible();
  await sansDebord(page, id);
  await capture(page, "debat-arguments");
  await expect(d.getByRole("button", { name: "Trancher" })).toBeDisabled();
  await d.getByRole("button", { name: "A a raison" }).click();
  await d.getByLabel("À toi de trancher").fill("Le capteur est sensible au bruit");
  await d.getByRole("button", { name: "Trancher" }).click();
  await expect(d.getByRole("status")).toContainText("Décision gardée dans la mémoire du projet");
  await capture(page, "debat-tranche");
  const memoire = async () => {
    const p = new URL(page.url()).searchParams.get("projet");
    return (await page.request.get(`/api/projects/${p}/connaissances/memoire`, { headers: entetes })).json();
  };
  const [note, ...reste] = await memoire();
  expect(reste).toEqual([]);
  expect(note.titre).toBe("Décision : Régulateur linéaire ou à découpage pour la carte capteur ?");
  expect(note.texte).toContain("Décision : Linéaire : le bruit compte");
  expect(note.texte).toContain("Raison : Le capteur est sensible au bruit");

  // Changer d'avis corrige la note, sans en ajouter une.
  await d.getByRole("button", { name: "Changer d'avis" }).click();
  await d.getByRole("button", { name: "Ni l'un ni l'autre" }).click();
  await d.getByRole("button", { name: "Trancher" }).click();
  await expect(d.locator("article.choisi")).toContainText("Ni l'un ni l'autre.");
  const apres = await memoire();
  expect(apres).toHaveLength(1);
  expect(apres[0].texte).toContain("Ni l'un ni l'autre");
  await d.getByRole("button", { name: "Le dire à l'agent" }).click();
  await expect(page.locator(".chat-panel")).toContainText("J'ai tranché. Question : Régulateur linéaire");
});

test("le badge de confiance se lit à part de la réponse", async ({ page }) => {
  await projet(page, "Confiance");
  const champ = page.locator(".chat-text");
  await champ.fill("dis:Mets 10 kΩ en tirage. Confiance : haute.");
  await champ.press("Enter");
  await expect(page.locator(".chat-message[data-author-kind=agent]").first()).toContainText("Confiance : haute.");
  await expect(page.locator(".confiance")).toHaveCount(0);
  await champ.fill("dis:Confiance : moyenne. Incertain : la valeur de C3, à mesurer sur la carte. Sources : docs/alim.md:12 ; mesure de ce matin.");
  await champ.press("Enter");
  const badge = page.locator(".confiance");
  await expect(badge.locator("summary")).toContainText("Confiance moyenne");
  await expect(badge.locator("summary")).toContainText("la valeur de C3");
  await badge.locator("summary").click();
  await expect(badge.getByRole("button", { name: "docs/alim.md:12" })).toBeVisible();
  await expect(badge.getByRole("list", { name: "Sources" })).toContainText("mesure de ce matin");
  await capture(page, "confiance");
});

test("tout est éteint au départ et s'allume d'un geste, ou par le modèle de projet", async ({ page }) => {
  await projet(page, "Réglages d'apprentissage");
  const lire = async () => {
    const s = await (await page.request.get("/api/settings", { headers: entetes })).json();
    return [s.explainLevel, s.tryFirst, s.confidenceBadge];
  };
  expect(await lire()).toEqual(["off", false, false]);
  const fenetre = await reglages(page, "Apprentissage");
  await capture(page, "reglages");
  await fenetre.getByLabel("Explications des agents").selectOption("short");
  await fenetre.getByLabel("Essaie d'abord").check();
  await expect.poll(lire).toEqual(["short", true, false]);
  await fenetre.getByLabel("Explications des agents").selectOption("off");
  await fenetre.getByLabel("Essaie d'abord").uncheck();
  await expect.poll(lire).toEqual(["off", false, false]);
  await page.keyboard.press("Escape");

  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Cours d'électronique");
  await page.getByRole("button", { name: "Partir d'un modèle…" }).click();
  const f = page.getByRole("dialog", { name: "Nouveau projet" });
  await f.getByRole("radio", { name: "Apprentissage" }).check();
  await expect(f.getByText("Essaie d'abord : allumé")).toBeVisible();
  await expect(f.getByRole("checkbox", { name: "Badge de confiance" })).not.toBeChecked();
  await f.getByText("Essaie d'abord : allumé").scrollIntoViewIfNeeded();
  await capture(page, "modele-de-projet");
  await f.getByRole("button", { name: "Créer le projet" }).click();
  await expect(page.locator(".status.online")).toBeVisible();
  const id = new URL(page.url()).searchParams.get("projet");
  const p = (await (await page.request.get("/api/projects", { headers: entetes })).json()).find((x: { id: string }) => x.id === id);
  expect([p.explainLevel, p.tryFirst, p.confidenceBadge]).toEqual(["beginner", true, undefined]);
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("les cartes tiennent en plein écran", async ({ page }) => {
    const agent = await projet(page, "Téléphone apprentissage");
    const debat = [
      { these: "Linéaire", arguments: "Peu de bruit\nSimple", faille: "50 mA" },
      { these: "À découpage", arguments: "La pile dure", faille: "Le bruit" },
    ];
    const cartes: [string, object][] = [
      ["quiz", QUESTIONS],
      ["predictions", { "question:r": { question: "Quelle résistance pour la LED ?", contexte: "Sortie à 3,3 V.", le: "2026-01-02T10:00:00Z" } }],
      ["debat", { debat: { question: "Linéaire ou à découpage ?", lance: "x" }, "debat:arguments": debat }],
    ];
    for (const [i, [modele, etat]] of cartes.entries()) await ecrire(page, agent, await poser(page, agent, modele, { y: 700 * i }), etat);
    await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
    await expect(page.locator(".liste-cartes li")).toHaveCount(3);
    await page.locator(".liste-cartes li").first().getByRole("button").tap();
    const ouverte = page.locator(".carte-ouverte");
    for (const [i, [modele]] of cartes.entries()) {
      if (i > 0) await ouverte.getByRole("button", { name: "Carte suivante" }).tap();
      await expect(ouverte.locator(".carte-rang")).toHaveText(`${i + 1} / 3`);
      const corps = page.frameLocator(".carte-ouverte iframe").locator("body");
      await expect(corps.locator(".question, h2").first()).toBeVisible();
      expect(await corps.evaluate((b) => b.scrollWidth - b.clientWidth)).toBeLessThanOrEqual(0);
      await capture(page, `telephone-${modele}`);
    }
  });
});
