import { type Page, expect, test } from "@playwright/test";

// Contexte des agents (docs/contexte.md) : la jauge de la barre latérale,
// la complétion des commandes, /compacter et la relecture des résumés de
// passation, avec le faux harness `opencode` (binome-faux-harness).

const systeme = (p: Page) => p.locator("article.chat-message[data-author-kind='system']");
const jaugeDe = (p: Page) => p.locator(".project-agents .jauge-contexte").first();

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

/** Le faux harness devient le harness par défaut, puis un projet est créé. */
async function projet(page: Page, nom: string) {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", {
    headers: entetes,
    data: { ...reglages, defaultHarness: "opencode" },
  });
  expect(res.ok()).toBeTruthy();
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}

test("la jauge suit le contexte annoncé et /compacter le fait redescendre", async ({ page }) => {
  await projet(page, "Contexte");
  await expect(jaugeDe(page)).toHaveAttribute("aria-label", "Contexte de Assistant");
  await expect(jaugeDe(page).locator(".jauge-chiffres")).toHaveText("pas de session");

  await ecrire(page, "usage:120000/200000");
  await expect(jaugeDe(page).locator(".jauge-chiffres.mono")).toHaveText(/^120\s000 \/ 200\s000$/, { timeout: 15_000 });
  await expect(jaugeDe(page)).toHaveAttribute("data-depasse", "false");
  await expect(jaugeDe(page).locator(".jauge-seuil")).toHaveCount(1);

  // La complétion propose les commandes de Binome puis celles du harness.
  const saisie = page.locator('textarea[aria-label="Message"]');
  await saisie.fill("/");
  const menu = page.locator('ul[aria-label="Commandes"]');
  await expect(menu).toContainText("/compacter");
  await expect(menu).toContainText("/compact");
  await saisie.fill("/compa");
  await saisie.press("Enter");
  await expect(saisie).toHaveValue("/compacter ");

  await page.locator('button[aria-label="Envoyer"]').click();
  await expect(systeme(page).last()).toContainText("Contexte de « Assistant » compacté", { timeout: 15_000 });
  await expect(jaugeDe(page).locator(".jauge-chiffres")).toHaveText(/^1\s000 \/ 200\s000$/);

  // Le résumé de passation se relit dans le détail du contexte.
  await jaugeDe(page).click();
  const dialogue = page.getByRole("dialog", { name: "Contexte de Assistant" });
  await expect(dialogue).toBeVisible();
  const resumes = dialogue.locator('ul[aria-label="Résumés de passation"] li details');
  await expect(resumes).toHaveCount(1);
  await resumes.first().locator("summary").click();
  await expect(resumes.first().locator("pre.handoff-texte")).toContainText("Décisions : aucune.");

  // Vider demande deux fois, et la jauge repart.
  await dialogue.getByRole("button", { name: "Vider" }).click();
  await dialogue.getByRole("button", { name: "Vider sans résumé" }).click();
  await expect(dialogue.getByRole("status")).toContainText("repart de zéro");
  await expect(jaugeDe(page).locator(".jauge-chiffres")).toHaveText("pas de session");
});

test("le seuil franchi compacte tout seul entre deux tours", async ({ page }) => {
  await projet(page, "Seuil");
  // Un premier tour qui dure ne se dit pas « pas de session ».
  await ecrire(page, "raconte lentement");
  await expect(jaugeDe(page).locator(".jauge-chiffres")).toHaveText("premier tour…");
  await expect(jaugeDe(page).locator(".jauge-chiffres")).toHaveText(/\d/, { timeout: 30_000 });
  await ecrire(page, "usage:170000/200000");
  await expect(systeme(page).last()).toContainText("Contexte de « Assistant » compacté", { timeout: 15_000 });
  await expect(jaugeDe(page).locator(".jauge-chiffres")).toHaveText(/^1\s000 \/ 200\s000$/);
  await expect(jaugeDe(page)).toHaveAttribute("data-depasse", "false");
});
