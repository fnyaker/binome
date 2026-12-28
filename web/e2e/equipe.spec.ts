import { type Page, expect, test } from "@playwright/test";

import { reglages, reglagesProjet } from "./rubriques";

// La carte Équipe et les budgets (docs/couts.md), avec le faux harness.

const entetes = { "x-binome-token": "e2e" };
const reponse = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']").last();

async function capture(p: Page, nom: string) {
  if (process.env.CAPTURES) await p.screenshot({ path: `${process.env.CAPTURES}/${nom}-${test.info().project.name}.png` });
}

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

async function projet(p: Page, nom: string) {
  const actuels = await (await p.request.get("/api/settings", { headers: entetes })).json();
  await p.request.put("/api/settings", { headers: entetes, data: { ...actuels, defaultHarness: "opencode", costAlert: 0 } });
  await p.goto("/#token=e2e");
  await p.locator(".new-project input").fill(nom);
  await p.locator(".new-project button").click();
  await expect(p.locator(".status.online")).toBeVisible();
  await expect(p.locator(".agent-pill")).toContainText("Assistant");
}

test("la carte Équipe montre l'arbre, les coûts et l'abonnement, et arrête un sous-agent", async ({ page }) => {
  await projet(page, "Équipe");
  const duProjet = await reglagesProjet(page, "Agents");
  await duProjet.getByLabel("Assistant dupliquable").check();
  await duProjet.getByLabel("Harness de l'agent").selectOption("opencode");
  await duProjet.getByRole("button", { name: "Ajouter un agent" }).click();
  const nom = duProjet.getByLabel("Nom de l'agent Assistant 2");
  await nom.fill("Critique");
  await nom.blur();
  await expect(duProjet.getByLabel("Nom de l'agent Critique")).toBeVisible();
  await expect(duProjet.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: "Équipe et coûts" }).click();
  const carte = page.locator(".equipe");
  await expect(carte.locator("[data-agent='Assistant']")).toContainText("rien");

  await ecrire(page, 'outil:json creer_sous_agent {"base":"Assistant","mission":"Bonjour"} @Critique');
  const sous = carte.locator("[data-agent='Assistant 2']");
  await expect(sous).toHaveClass(/sous/, { timeout: 15_000 });

  // Le coût du tour s'ajoute sans rien recharger.
  await ecrire(page, "usage:5000/200000/1.25/42000");
  await expect(carte.locator("[data-agent='Assistant']")).toContainText("1,25", { timeout: 15_000 });
  await ecrire(page, "limite-abonnement:91/7200");
  await expect(reponse(page)).toBeVisible();
  await ecrire(page, 'outil:json reserver_fichier {"chemins":["src"],"pourquoi":"refonte"} @Critique');
  const critique = carte.locator("[data-agent='Critique']");
  await expect(critique.locator(".equipe-reserve")).toContainText("src : refonte", { timeout: 15_000 });
  await capture(page, "equipe-agents");

  await carte.getByRole("tab", { name: "Coûts" }).click();
  await expect(carte.locator(".equipe-totaux")).toContainText("1,25");
  await expect(carte.getByRole("meter", { name: "Fenêtre de 5 h" })).toHaveAttribute("aria-valuetext", /^91 % utilisés, repart dans (2 h|1 h 59)$/, { timeout: 15_000 });
  await expect(carte.getByText("Aucun : tes agents dépensent sans limite.")).toBeVisible();
  await capture(page, "equipe-couts");

  // Les flèches passent d'un onglet à l'autre.
  await carte.getByRole("tab", { name: "Coûts" }).press("ArrowLeft");
  await critique.getByRole("button", { name: "Libérer src, réservé par Critique" }).click();
  await expect(critique.locator(".equipe-reserve")).toHaveCount(0);
  await sous.getByRole("button", { name: "Arrêter le sous-agent Assistant 2" }).click();
  await sous.getByRole("button", { name: "Arrêter pour de bon" }).click();
  await expect(sous).toHaveCount(0);
  await expect(page.locator(".project-agents li", { hasText: "Assistant 2" })).toHaveCount(0);

  // Le bouton retrouve la carte au lieu d'en poser une seconde.
  await page.getByRole("button", { name: "Équipe et coûts" }).click();
  await expect(carte).toHaveCount(1);
});

test("la réponse d'un réglage d'avant n'efface pas l'agent qu'on ajoute, ni le nom qu'on tape", async ({ page }) => {
  await projet(page, "Ajout rapide");
  const duProjet = await reglagesProjet(page, "Agents");
  // Le premier enregistrement traîne en route : l'agent s'ajoute avant sa réponse.
  let rendre = () => {};
  const retenue = new Promise<void>((r) => (rendre = r));
  let premier = true;
  await page.route("**/api/projects/*/settings", async (route) => {
    if (!premier) return route.continue();
    premier = false;
    const r = await route.fetch();
    await retenue;
    await route.fulfill({ response: r });
  });
  await duProjet.getByLabel("Assistant dupliquable").check();
  await duProjet.getByLabel("Harness de l'agent").selectOption("opencode");
  await duProjet.getByRole("button", { name: "Ajouter un agent" }).click();
  const nom = duProjet.getByLabel("Nom de l'agent Assistant 2");
  await nom.fill("Critique");
  rendre();
  await expect(duProjet.getByText("Enregistré automatiquement.")).toBeVisible();
  await expect(nom).toHaveValue("Critique");
  await nom.blur();
  await expect(duProjet.getByLabel("Nom de l'agent Critique")).toBeVisible();
});

test("un budget atteint arrête l'agent, « Reprendre » le relance", async ({ page }) => {
  await projet(page, "Budget");
  await page.getByRole("button", { name: "Équipe et coûts" }).click();
  const carte = page.locator(".equipe");
  await carte.getByRole("tab", { name: "Coûts" }).click();
  await carte.getByRole("button", { name: "Fixer un budget" }).click();
  const dialogue = page.getByRole("dialog", { name: "Réglages du projet" });
  const champ = dialogue.getByRole("group", { name: "Budget (Projet)" });
  await expect(champ).toBeInViewport();
  const cout = champ.getByLabel("Coût ($)");
  await cout.fill("zéro");
  await cout.press("Tab");
  await expect(champ.getByRole("alert")).toContainText("plus grand que zéro");
  await cout.fill("0,5");
  await cout.press("Tab");
  await expect(champ.getByRole("alert")).toHaveCount(0);
  await expect(dialogue.getByText("Enregistré automatiquement.")).toBeVisible();
  await capture(page, "budget-projet");
  await page.keyboard.press("Escape");

  await ecrire(page, "usage:5000/200000/0.75/42000");
  await expect(carte.getByRole("meter", { name: "Ce projet" })).toHaveAttribute("aria-valuetext", /^Atteint/, { timeout: 15_000 });
  await ecrire(page, "encore");
  const ligne = page.locator(".project-agents li").first();
  await expect(ligne).toContainText("Budget atteint", { timeout: 15_000 });
  await expect(page.locator(".chat-messages")).toContainText("Le projet a atteint son budget");
  await carte.getByRole("tab", { name: "Agents" }).click();
  await expect(carte.locator(".equipe-agent")).toContainText("Budget atteint");
  await capture(page, "budget-atteint");
  await carte.getByRole("button", { name: "Reprendre : Assistant" }).click();
  await expect(reponse(page)).toContainText("encore", { timeout: 15_000 });

  const app = await reglages(page, "Coûts");
  await expect(app.getByRole("group", { name: "Budget de l'application" })).toBeVisible();
  await capture(page, "reglages-couts");
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).click();
  await page.locator(".liste-cartes button", { hasText: "Équipe" }).click();
  await expect(page.locator(".equipe [data-agent='Assistant']")).toContainText("0,75");
  await capture(page, "equipe-telephone");
  await page.locator(".equipe").getByRole("tab", { name: "Coûts" }).click();
  await expect(page.locator(".equipe").getByText("Par modèle")).toBeVisible();
  await capture(page, "equipe-telephone-couts");
});
