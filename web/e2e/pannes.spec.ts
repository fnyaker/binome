import { type Page, expect, test } from "@playwright/test";

import { reglages } from "./rubriques";

// Un agent en panne ou en pause (docs/pannes.md), avec le faux harness :
// relance après un plantage, modèle de secours, pause et reprise.

const entetes = { "x-binome-token": "e2e" };
const systeme = (p: Page) => p.locator("article.chat-message[data-author-kind='system']").last();
const reponse = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']").last();

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

async function capture(p: Page, nom: string) {
  if (process.env.CAPTURES) await p.screenshot({ path: `${process.env.CAPTURES}/${nom}-${test.info().project.name}.png` });
}

async function changerReglages(p: Page, change: object) {
  const actuels = await (await p.request.get("/api/settings", { headers: entetes })).json();
  expect((await p.request.put("/api/settings", { headers: entetes, data: { ...actuels, ...change } })).ok()).toBeTruthy();
}

async function projet(p: Page, nom: string) {
  await changerReglages(p, { defaultHarness: "opencode" });
  await p.goto("/#token=e2e");
  await p.locator(".new-project input").fill(nom);
  await p.locator(".new-project button").click();
  await expect(p.locator(".status.online")).toBeVisible();
  await expect(p.locator(".agent-pill")).toContainText("Assistant");
}

test.afterEach(({ page }) => changerReglages(page, { modelFallback: [] }));

test("un modèle à sa limite laisse la place à celui réglé dans les Réglages", async ({ page }) => {
  await projet(page, "Secours");
  const dialogue = await reglages(page, "Agents et modèles");
  const liste = dialogue.getByRole("group", { name: "Modèles de secours" });
  await expect(liste).toContainText("Aucun : l'agent s'arrête et te prévient.");
  const ajouter = liste.getByRole("button", { name: "Ajouter un modèle de secours" });
  // Le harness doit être connecté pour proposer ses modèles.
  await expect(ajouter).toBeEnabled({ timeout: 15_000 });
  await ajouter.click();
  await ajouter.click();
  await expect(liste.getByRole("listitem")).toHaveCount(2);
  await liste.getByLabel("Harness de secours 2").selectOption("opencode");
  await liste.getByLabel("Modèle de secours 2").selectOption("fort");
  await liste.getByRole("button", { name: "Essayer plus tôt : secours 2" }).click();
  await expect(liste.getByLabel("Modèle de secours 1")).toHaveValue("fort");
  await liste.getByRole("button", { name: "Retirer : secours 2" }).click();
  await expect(liste.getByRole("listitem")).toHaveCount(1);
  await liste.scrollIntoViewIfNeeded();
  await expect(dialogue.getByText("Enregistré automatiquement.")).toBeVisible();
  await capture(page, "secours-reglages");
  await page.keyboard.press("Escape");
  await expect(dialogue).toBeHidden();

  await ecrire(page, "limite:rapide");
  await expect(systeme(page)).toContainText("Il continue avec", { timeout: 15_000 });
  await expect(reponse(page)).toContainText("[modèle fort]");
  const pastille = page.locator(".agent-pill");
  await expect(pastille).toContainText("Modèle de secours :");
  await capture(page, "secours");
  await pastille.getByRole("button", { name: "Revenir au premier modèle : Assistant" }).click();
  await expect(pastille).not.toContainText("Modèle de secours");
  await ecrire(page, "et maintenant");
  await expect(reponse(page)).toContainText("[modèle rapide]", { timeout: 15_000 });
});

test("un agent qui plante est relancé et finit", async ({ page }) => {
  await projet(page, "Relance");
  await ecrire(page, "plante:deja-plante");
  await expect(systeme(page)).toContainText("Binome le relance.", { timeout: 15_000 });
  await expect(reponse(page)).toContainText("plante:deja-plante", { timeout: 15_000 });
  await capture(page, "relance");
});

test("un agent en pause garde les messages, sur téléphone aussi", async ({ page }) => {
  await projet(page, "Pause");
  const ligne = page.locator(".project-agents li");
  await ligne.getByRole("button", { name: "Mettre en pause : Assistant" }).click();
  await expect(ligne).toContainText("En pause : tes messages l'attendent.");
  await ecrire(page, "bonjour");
  await expect(systeme(page)).toContainText("« Assistant » est en pause : ton message l'attend.");
  await capture(page, "pause");
  await expect(page.locator("article.chat-message[data-author-kind='agent']")).toHaveCount(0);
  // La pause survit à un rechargement.
  await page.reload();
  const pastille = page.locator(".agent-pill");
  await expect(pastille).toContainText("En pause");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(pastille).toBeVisible();
  await capture(page, "pause-telephone");
  await pastille.getByRole("button", { name: "Reprendre maintenant : Assistant" }).click();
  await expect(reponse(page)).toContainText("bonjour", { timeout: 15_000 });
  await expect(pastille).not.toContainText("En pause");
});
