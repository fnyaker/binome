import { type Page, expect, test } from "@playwright/test";

// Canaux privés entre agents, outils MCP Binome et « Demander à l'agent »,
// avec deux agents du faux harness `opencode` (voir docs/conversation.md, PR 6).

const messages = (p: Page) => p.locator("article.chat-message");
const agent = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']");
const onglet = (p: Page, nom: string) => p.locator('[role="tab"]', { hasText: nom });

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

/** Projet avec deux agents du faux harness : « Assistant » et « Critique ». */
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

  await page.getByTitle("Réglages du projet").click();
  const dialogue = page.getByRole("dialog", { name: "Réglages du projet" });
  await dialogue.getByLabel("Harness de l'agent").selectOption("opencode");
  await dialogue.getByRole("button", { name: "Ajouter un agent" }).click();
  const champ = dialogue.getByLabel("Nom de l'agent Assistant 2");
  await champ.fill("Critique");
  await champ.blur();
  await expect(dialogue.getByLabel("Nom de l'agent Critique")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".agent-pill")).toHaveCount(2);
}

test("canaux privés, outils MCP et contexte joint", async ({ page }) => {
  await projet(page, "Canaux");

  // a. Un canal avec Critique seul : lui seul répond, le fil reste vide.
  await page.getByRole("button", { name: "Nouveau canal" }).click();
  const formulaire = page.locator('form[aria-label="Nouveau canal"]');
  await formulaire.getByLabel("Critique").check();
  await formulaire.getByRole("button", { name: "Créer" }).click();
  const solo = onglet(page, "Critique").filter({ has: page.locator(".tab-name") });
  await expect(solo).toHaveAttribute("aria-selected", "true");
  const idSolo = (await solo.getAttribute("data-channel"))!;
  await ecrire(page, "Bonjour");
  await expect(agent(page)).toHaveCount(1);
  await expect(agent(page).locator(".md")).toContainText("Reçu : Bonjour", { timeout: 15_000 });
  await expect(agent(page)).toContainText("Critique");
  await expect(agent(page)).toHaveAttribute("data-status", "done");
  await page.locator('[role="tab"][data-channel="fil"]').click();
  await expect(messages(page)).toHaveCount(0);
  await page.locator(`[role="tab"][data-channel="${idSolo}"]`).click();
  await expect(messages(page)).toHaveCount(2);
  await page.locator('[role="tab"][data-channel="fil"]').click();

  // b. Assistant ouvre un canal avec Critique par l'outil MCP.
  // (Le faux harness lit `outil:` au début du message : la mention vient après.)
  await ecrire(page, "outil:ouvrir Critique on se parle @Assistant");
  await expect(agent(page).locator(".md")).toContainText("Outil :", { timeout: 15_000 });
  const nouveau = page.locator('[role="tab"]:not([data-channel="fil"]):not(.new-channel)');
  await expect(nouveau).toHaveCount(2);
  const duo = nouveau.filter({ hasText: "Assistant" });
  await expect(duo).toHaveCount(1);
  await expect(duo.locator(".badge")).toBeVisible({ timeout: 15_000 });
  await duo.click();
  await expect(duo).toHaveAttribute("aria-selected", "true");
  await expect(messages(page).first().locator(".md")).toContainText("on se parle");
  await expect(agent(page).filter({ hasText: "Critique" }).first().locator(".md")).toContainText("Reçu :", {
    timeout: 15_000,
  });
  await page.locator('[role="tab"][data-channel="fil"]').click();

  // c. La liste des agents.
  await ecrire(page, "outil:agents @Assistant");
  const liste = agent(page).filter({ hasText: "(toi)" });
  await expect(liste.locator(".md")).toContainText("Critique", { timeout: 15_000 });
  await expect(liste.locator(".md")).toContainText("Assistant");

  // d. « Demander à l'agent » : une note sélectionnée est jointe au message.
  await page.locator(".viewport").dblclick({ position: { x: 300, y: 200 } });
  await expect(page.locator(".element textarea").first()).toBeFocused();
  await page.keyboard.type("Idée de test");
  await page.locator(".element .handle").first().click();
  await page.getByRole("button", { name: "Demander à l'agent" }).click();
  const jointe = page.locator('.context-chips.pending[aria-label="Contexte à joindre"] .context-chip');
  await expect(jointe).toHaveCount(1);
  await expect(jointe).toContainText("Idée de test");
  await expect(page.locator('textarea[aria-label="Message"]')).toBeFocused();
  await ecrire(page, "Que penses-tu de ça ? @Assistant");
  await expect(page.locator(".context-chips.pending")).toHaveCount(0);
  const question = messages(page).filter({ hasText: "Que penses-tu" }).first();
  await expect(question.locator('.context-chips[aria-label="Contexte joint"] .context-chip')).toContainText("Idée de test");
  await expect(agent(page).last().locator(".md")).toContainText("Contexte : 1 élément(s)", { timeout: 15_000 });

  // e. Au rechargement, les canaux et leurs messages sont gardés.
  await page.reload();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator('[role="tab"]:not([data-channel="fil"]):not(.new-channel)')).toHaveCount(2);
  await page.locator(`[role="tab"][data-channel="${idSolo}"]`).click();
  await expect(messages(page)).toHaveCount(2);
  await expect(agent(page).locator(".md")).toContainText("Reçu : Bonjour");
});

test.describe("capture", () => {
  test.use({ deviceScaleFactor: 2 });
  test("capture d'un canal privé avec contexte joint", async ({ page }) => {
    test.skip(!process.env.CAPTURE, "capture à la demande (variable CAPTURE)");
    await page.setViewportSize({ width: 1400, height: 850 });
    await projet(page, "Canaux");
    await page.getByRole("button", { name: "Nouveau canal" }).click();
    const formulaire = page.locator('form[aria-label="Nouveau canal"]');
    await formulaire.getByLabel("Critique").check();
    await formulaire.getByRole("button", { name: "Créer" }).click();
    await page.locator(".viewport").dblclick({ position: { x: 300, y: 200 } });
    await expect(page.locator(".element textarea").first()).toBeFocused();
    await page.keyboard.type("Idée de test : relire le plan");
    await page.locator(".element .handle").first().click();
    await page.getByRole("button", { name: "Demander à l'agent" }).click();
    await ecrire(page, "Peux-tu relire cette idée ?");
    await expect(agent(page).locator(".md")).toContainText("Contexte : 1 élément(s)", { timeout: 15_000 });
    await ecrire(page, "Merci");
    await expect(agent(page)).toHaveCount(2, { timeout: 15_000 });
    await page.locator(".element .handle").first().click();
    await page.getByRole("button", { name: "Demander à l'agent" }).click();
    await expect(page.locator(".context-chips.pending .context-chip")).toHaveCount(1);
    await page.locator("aside.chat-panel").screenshot({ path: process.env.CAPTURE });
  });
});
