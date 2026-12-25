import { type Page, expect, test } from "@playwright/test";

// Notifier l'agent des changements, observer un élément (voir docs/notifier.md).

const entetes = { "x-binome-token": "e2e" };
const messages = (p: Page) => p.locator("article.chat-message");

async function envoyer(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
}

test("une note observée prévient l'agent quand l'humain a fini, et le bouton envoie le reste", async ({ page }) => {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Observations");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();

  // L'agent pose une note (faux harness), puis l'observe.
  await envoyer(page, 'outil:json ajouter_note {"texte":"Plan initial"}');
  const note = page.locator(".element.note");
  await expect(note.locator("textarea")).toHaveValue("Plan initial");
  const id = await note.getAttribute("data-id");
  await envoyer(page, `outil:json observer_element {"id":"${id}","action":"notifier","delai":0.3}`);

  // La marque discrète apparaît sur la note.
  await expect(note.locator(".observed-tag")).toHaveText(/observé par Assistant/);

  // Le bouton compte ce que l'agent n'a pas vu : rien encore.
  const bouton = page.locator("button.notify-agent");
  await expect(bouton).toHaveAttribute("aria-label", "Notifier l'agent : aucun changement en attente");
  await expect(bouton).toBeDisabled();

  // L'humain modifie la note : une fois calme, l'agent reçoit l'observation.
  await note.locator("textarea").fill("Plan relu par l'humain");
  const observation = messages(page).filter({ hasText: `Observation` }).filter({ hasText: "l'humain a fini de modifier" });
  await expect(observation.first()).toContainText("après : « Plan relu par l'humain »");
  await expect(observation.first()).toHaveAttribute("data-author-kind", "system");

  // Le bouton, lui, a son propre point : un changement attend l'agent.
  await expect(bouton).toHaveAttribute("aria-label", "Notifier l'agent : 1 changement en attente");
  await expect(bouton.locator(".badge")).toHaveText("1");
  // Un seul agent : rien à choisir.
  await expect(page.getByLabel("Agent à notifier")).toHaveCount(0);
  await bouton.click();
  const notification = messages(page).filter({ hasText: "Changements du canevas depuis ta dernière notification" });
  await expect(notification.first()).toHaveAttribute("data-author-kind", "human");
  // La note vient de l'agent, après son dernier point : elle se lit « ajoutée »,
  // avec le texte de l'humain.
  await expect(notification.first()).toContainText(`note ${id} ajoutée`);
  await expect(notification.first()).toContainText("« Plan relu par l'humain »");
  await expect(bouton).toHaveAttribute("aria-label", "Notifier l'agent : aucun changement en attente");

  // L'humain retire l'observation : la marque disparaît.
  await note.getByRole("button", { name: "Retirer l'observation : observé par Assistant" }).click();
  await expect(note.locator(".observed-tag")).toHaveCount(0);
});
