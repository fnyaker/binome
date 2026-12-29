import { type Browser, type Page, expect, test } from "@playwright/test";

// Conversation avec un agent « Assistant » fourni par le faux harness
// `opencode` (binome-faux-harness, voir docs/conversation.md).

const messages = (p: Page) => p.locator("article.chat-message");
const agent = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']");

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

async function second(browser: Browser, url: string) {
  const ctx = await browser.newContext({ viewport: { width: 1400, height: 850 }, colorScheme: test.info().project.use.colorScheme });
  const page = await ctx.newPage();
  await page.goto("/#token=e2e");
  await page.goto(url);
  await expect(page.locator(".status.online")).toBeVisible();
  return page;
}

test("un message à l'agent reçoit une réponse en direct, gardée au rechargement", async ({ page }) => {
  await projet(page, "Conversation");
  await ecrire(page, "Bonjour");

  await expect(messages(page).first()).toHaveAttribute("data-author-kind", "human");
  await expect(messages(page).first().locator(".md")).toHaveText("Bonjour");
  await expect(agent(page)).toHaveCount(1);
  await expect(agent(page).locator(".md")).toContainText("Reçu : Bonjour", { timeout: 15_000 });
  await expect(agent(page)).toHaveAttribute("data-status", "done");
  await expect(agent(page).locator(".activity.tool")).toContainText("Lecture du canevas");
  await expect(page.locator(".agent-pill")).toHaveAttribute("data-state", "idle");

  await page.reload();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(messages(page)).toHaveCount(2);
  await expect(agent(page).locator(".md")).toContainText("Reçu : Bonjour");
});

test("un message envoyé avant que le projet soit relié part dès qu'il l'est", async ({ page }) => {
  await projet(page, "Conversation pressée");
  let relier = () => {};
  const attente = new Promise<void>((r) => (relier = r));
  await page.routeWebSocket(/\/ws\/projects\//, async (ws) => {
    await attente;
    ws.connectToServer();
  });
  await page.reload();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
  await ecrire(page, "Bonjour");
  await expect(page.getByText("Le projet s'ouvre")).toBeVisible();
  await expect(messages(page)).toHaveCount(0);
  relier();
  await expect(messages(page).first().locator(".md")).toHaveText("Bonjour");
  await expect(agent(page).locator(".md")).toContainText("Reçu : Bonjour", { timeout: 15_000 });
  await expect(page.getByText("Le projet s'ouvre")).toHaveCount(0);
  await expect(page.locator('textarea[aria-label="Message"]')).toHaveValue("");
});

test("arrêter l'agent marque son message comme arrêté", async ({ page }) => {
  await projet(page, "Arrêt");
  await ecrire(page, "fais-le lent");

  await expect(agent(page)).toHaveAttribute("data-status", "streaming");
  await expect(page.locator(".agent-pill")).toHaveAttribute("data-state", "thinking");
  await page.locator('button[aria-label="Tout arrêter"]').click();
  await expect(agent(page)).toHaveAttribute("data-status", "cancelled");
  await expect(page.locator('button[aria-label="Tout arrêter"]')).toHaveCount(0);
  await expect(page.locator(".agent-pill")).toHaveAttribute("data-state", "idle");

  // Même chose avec le bouton de l'agent, sur un second tour.
  await ecrire(page, "encore lent");
  await expect(agent(page).nth(1)).toHaveAttribute("data-status", "streaming");
  await page.locator('button[aria-label="Arrêter Assistant"]').click();
  await expect(agent(page).nth(1)).toHaveAttribute("data-status", "cancelled");
});

test("une demande d'autorisation s'accepte depuis le fil", async ({ page }) => {
  await projet(page, "Autorisation");
  await ecrire(page, "demande la permission");

  const carte = page.locator(".permission-card");
  await expect(carte).toBeVisible({ timeout: 15_000 });
  await expect(page.locator(".agent-pill")).toHaveAttribute("data-state", "waiting");
  await carte.getByRole("button", { name: "Autoriser" }).click();
  await expect(carte).toHaveCount(0);
  await expect(agent(page).locator(".md")).toContainText("Autorisé", { timeout: 15_000 });
  await expect(agent(page)).toHaveAttribute("data-status", "done");
});

test("refuser une autorisation fait répondre « Refusé »", async ({ page }) => {
  await projet(page, "Refus");
  await ecrire(page, "demande la permission");
  const carte = page.locator(".permission-card");
  await expect(carte).toBeVisible({ timeout: 15_000 });
  await expect(carte.getByRole("button", { name: "Refuser" })).toHaveCount(1);
  await carte.getByRole("button", { name: "Refuser" }).click();
  await expect(carte).toHaveCount(0);
  await expect(agent(page).locator(".md")).toContainText("Refusé", { timeout: 15_000 });
});

test("deux onglets voient la même conversation", async ({ page, browser }) => {
  await projet(page, "Deux onglets");
  const b = await second(browser, page.url());
  await expect(b.locator(".agent-pill")).toContainText("Assistant");

  await ecrire(page, "Bonjour de A");
  await expect(messages(b).first().locator(".md")).toHaveText("Bonjour de A");
  await expect(agent(b).locator(".md")).toContainText("Reçu : Bonjour de A", { timeout: 15_000 });

  await ecrire(b, "Bonjour de B");
  await expect(messages(page).filter({ hasText: "Bonjour de B" }).first()).toBeVisible();
  await expect(agent(page).nth(1).locator(".md")).toContainText("Reçu : Bonjour de B", { timeout: 15_000 });
  await b.context().close();
});

test("une mention d'un agent inconnu va à l'agent par défaut et se surligne", async ({ page }) => {
  await projet(page, "Mention");
  await ecrire(page, "@Assistant salut @Inconnu");
  await expect(messages(page).first().locator(".mention")).toHaveText("@Assistant");
  await expect(agent(page).locator(".md")).toContainText("Reçu :", { timeout: 15_000 });
});

test.describe("capture", () => {
  test.use({ deviceScaleFactor: 2 });
  test("capture du panneau de conversation", async ({ page }) => {
    test.skip(!process.env.CAPTURE, "capture à la demande (variable CAPTURE)");
    await page.setViewportSize({ width: 1400, height: 850 });
    await projet(page, "Conversation");
    await ecrire(page, "Bonjour");
    await expect(agent(page).locator(".md")).toContainText("Reçu : Bonjour", { timeout: 15_000 });
    await ecrire(page, "demande la permission");
    await expect(page.locator(".permission-card")).toBeVisible({ timeout: 15_000 });
    await page.locator("aside.chat-panel").screenshot({ path: process.env.CAPTURE });
  });
});
