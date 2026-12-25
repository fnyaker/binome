import { type Page, expect, test } from "@playwright/test";

// Suivre un agent pendant qu'il travaille : ce qu'il fait, dans l'ordre, sans
// attendre la fin (docs/conversation.md, « Suivre les agents »).

async function projet(page: Page, nom: string) {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

async function ecrire(page: Page, texte: string) {
  await page.locator(".chat-text").fill(texte);
  await page.keyboard.press("Enter");
}

test("on suit chaque étape d'un agent pendant qu'il travaille", async ({ page }) => {
  await projet(page, "Suivi");
  await ecrire(page, "raconte lentement");
  const pastille = page.locator(".agent-pill");
  const message = page.locator('.chat-message[data-author-kind="agent"]');

  await expect(pastille.locator(".pill-quoi")).toHaveText("Lit le canevas", { timeout: 15_000 });
  await expect(pastille.locator(".depuis")).toContainText("s");
  // Ce qu'on déplie reste déplié pendant que la suite s'écrit.
  await message.locator(".thought summary").click();
  await ecrire(page, "et ensuite ?");
  await expect(pastille).toContainText("Lira ton message à la fin de ce tour");

  await expect(pastille.locator(".pill-quoi")).toHaveText("Edit plan.md");
  await expect(message.first()).toHaveAttribute("data-status", "streaming");
  await expect(message.first().locator(".thought-text")).toBeVisible();
  // L'outil en cours est nommé une seule fois dans le message.
  await expect(message.first().locator(".en-train-quoi")).toContainText("Au travail");
  const lecture = message.first().locator(".activity.tool").first();
  await lecture.locator("summary").click();
  await expect(lecture.locator("pre")).toHaveText("Canevas vide");

  await expect(message.first()).toHaveAttribute("data-status", "done", { timeout: 15_000 });
  await expect(lecture.locator("pre")).toBeVisible();
  // Texte et outils dans l'ordre où ils sont venus.
  const ordre = await message
    .first()
    .locator(".md, .activity.tool .activity-title")
    .evaluateAll((els) => els.map((e) => e.textContent!.trim()));
  expect(ordre).toEqual(["Je regarde le canevas.", "Lit le canevas", "Il est vide. J'écris le plan.", "Edit plan.md", "Le plan est prêt."]);
  await expect(pastille).toHaveAttribute("data-state", "idle", { timeout: 15_000 });
});
