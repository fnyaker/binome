import { type Locator, type Page, expect, test } from "@playwright/test";

// Remonter le fil (docs/conversation.md) : un vieux message trouvé par la
// recherche s'ouvre à sa place, et le reste se charge autour de lui.

const LOT = "entretien";
const entetes = { "x-binome-token": "e2e" };
/** Chacun fait deux messages : le sien, et Binome qui dit qu'aucun agent n'est là. */
const DITS = 220;

/** Un projet dont le fil est bien plus long que ce que reçoit l'interface. */
async function long(page: Page, nom: string) {
  const { id } = await (await page.request.post("/api/projects", { headers: entetes, data: { name: nom } })).json();
  const r = await page.request.put(`/api/projects/${id}/settings`, { headers: entetes, data: { agents: [] } });
  expect(r.status()).toBeLessThan(300);
  await page.goto("/#token=e2e");
  await page.evaluate(
    async ({ id, dits }) => {
      const ws = new WebSocket(`${location.origin.replace("http", "ws")}/ws/projects/${id}?token=e2e`);
      let recus = 0;
      await new Promise<void>((fini, rate) => {
        ws.onerror = () => rate(new Error("connexion refusée"));
        ws.onmessage = (e) => {
          const m = typeof e.data === "string" ? JSON.parse(e.data) : null;
          if (m?.type === "history")
            for (let i = 0; i < dits; i++) ws.send(JSON.stringify({ type: "say", channel: "fil", text: i === 40 ? "Le mouillage tient à trois ancres" : `Étape ${i}.` }));
          if (m?.type === "message" && m.message.authorKind === "human" && ++recus === dits) fini();
        };
        ws.onopen = () => ws.send(JSON.stringify({ type: "hello", actor: { id: "essai", name: "Camille", kind: "human" } }));
      });
      ws.close();
    },
    { id, dits: DITS },
  );
  await page.locator(".project-list, main").getByText(nom, { exact: true }).first().click();
  await expect(page.locator(".status.online")).toBeAttached();
  return id as string;
}

const messages = (page: Page) => page.locator("article.chat-message[data-author-kind=human]");
const etape = (page: Page, n: number) => messages(page).filter({ hasText: new RegExp(`Étape ${n}\\.`) });
const haut = async (l: Locator) => (await l.boundingBox())!.y;

/** Trouve le vieux message par la palette et l'ouvre. */
async function ouvrir(page: Page) {
  await page.getByRole("button", { name: "Chercher et agir" }).first().click();
  const trouve = page.getByRole("option", { name: /mouillage/ }).first();
  await expect(async () => {
    await page.getByRole("combobox").fill("");
    await page.getByRole("combobox").fill("mouillage");
    await expect(trouve).toBeVisible({ timeout: 1500 });
  }).toPass({ timeout: 30_000 });
  await trouve.click();
}

test("un vieux message trouvé par la recherche s'ouvre à sa place, et le fil se comble", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await long(page, `Long fil ${info.project.name}`);
  await expect(etape(page, 219)).toBeInViewport();
  await expect(etape(page, 100)).toHaveCount(0);

  await ouvrir(page);
  const vise = messages(page).filter({ hasText: "trois ancres" });
  await expect(vise).toBeInViewport();
  await expect(vise).toHaveClass(/vise/);
  await expect(etape(page, 39)).toBeInViewport();
  await expect(etape(page, 41)).toBeInViewport();
  await page.waitForTimeout(400);
  await page.screenshot({ path: info.outputPath(`${LOT}-vieux-message.png`) });

  // Plus ancien : ce qu'on lit ne bouge pas.
  const plus = page.getByRole("button", { name: "Messages plus anciens" });
  await plus.scrollIntoViewIfNeeded();
  const repere = page.locator("article.chat-message").first();
  const id = await repere.getAttribute("data-message-id");
  const avant = await haut(repere);
  await plus.click();
  await expect(etape(page, 10)).toHaveCount(1);
  await expect.poll(async () => Math.abs((await haut(page.locator(`[data-message-id="${id}"]`))) - avant)).toBeLessThan(3);
  await plus.scrollIntoViewIfNeeded();
  await plus.click();
  await expect(etape(page, 0)).toHaveCount(1);
  await expect(plus).toHaveCount(0);

  // La suite, jusqu'à toucher les derniers messages : tout y est, une fois.
  const suite = page.getByRole("button", { name: "La suite de ces messages" });
  await suite.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await page.screenshot({ path: info.outputPath(`${LOT}-suite-du-fil.png`) });
  await expect(async () => {
    if (await suite.count()) await suite.click({ timeout: 2000 });
    await expect(suite).toHaveCount(0, { timeout: 500 });
  }).toPass({ timeout: 20_000 });
  await expect(messages(page)).toHaveCount(DITS);
  await page.getByRole("button", { name: "Derniers messages" }).click();
  await expect(etape(page, 219)).toBeInViewport();
});

test("un message disparu se dit, sans rien perdre", async ({ page }, info) => {
  await long(page, `Fil refusé ${info.project.name}`);
  await page.route("**/api/projects/*/fil?*", (r) => r.fulfill({ status: 404, body: "introuvable : x" }));
  await ouvrir(page);
  const avis = page.getByRole("alert").filter({ hasText: "Ce message n'est plus dans ce projet." });
  await expect(avis).toBeVisible();
  await expect(messages(page).first()).toBeAttached();
  await avis.getByRole("button", { name: "Fermer l'avis" }).click();
  await expect(avis).toHaveCount(0);
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("le vieux message s'ouvre dans la vue du fil", async ({ page }, info) => {
    await long(page, `Fil mobile ${info.project.name}`);
    await ouvrir(page);
    await expect(messages(page).filter({ hasText: "trois ancres" })).toBeInViewport();
    await page.waitForTimeout(500);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.screenshot({ path: info.outputPath(`${LOT}-vieux-message-telephone.png`) });
  });
});
