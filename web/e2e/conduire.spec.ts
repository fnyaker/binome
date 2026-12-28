import { join } from "node:path";

import { type Page, expect, test } from "@playwright/test";

import { reglagesProjet } from "./rubriques";

// Conduire un agent (docs/conduire.md) : le corriger en route, lui demander un
// plan, repartir d'un ancien message. Le faux harness `qwen` a des modes.

const champ = (p: Page) => p.locator('textarea[aria-label="Message"]');
const agent = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']");
const affiche = (p: Page) => p.locator(".chat-panel .fil-choix > button .fil-nom");

const capture = async (p: Page, nom: string) => {
  if (!process.env.CAPTURES) return;
  await p.waitForTimeout(500);
  await p.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};

async function ecrire(p: Page, texte: string) {
  await champ(p).fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

async function projet(page: Page, nom: string) {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "qwen-code" } });
  expect(res.ok()).toBeTruthy();
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(champ(page)).toBeVisible();
  await expect(page.locator(".chat-recipients")).toContainText("Assistant");
}

test("on corrige un agent en route, il reprend avec la correction", async ({ page }) => {
  await page.setViewportSize({ width: 1400, height: 850 });
  await projet(page, "Corriger");
  const corriger = page.getByRole("button", { name: "Corriger", exact: true });
  await ecrire(page, "sois lent");
  await expect(agent(page).first().locator(".md")).toBeVisible({ timeout: 20_000 });
  await expect(page.locator(".chat-recipients")).toContainText("au travail");
  await expect(corriger).toHaveCount(0);
  await champ(page).fill("plutôt le bras gauche");
  await capture(page, "corriger");
  await corriger.click();
  await expect(agent(page).first()).toHaveAttribute("data-status", "cancelled");
  await expect(agent(page).last().locator(".md")).toContainText("Reçu : plutôt le bras gauche", { timeout: 15_000 });
  // Au repos, il n'y a personne à corriger.
  await champ(page).fill("merci");
  await expect(corriger).toHaveCount(0);
  // Au clavier.
  await ecrire(page, "sois lent");
  await expect(page.locator(".chat-recipients")).toContainText("au travail");
  await champ(page).fill("autrement");
  await champ(page).press("Control+Enter");
  await expect(agent(page).last().locator(".md")).toContainText("Reçu : autrement", { timeout: 15_000 });
});

test("on demande un plan, puis on le fait réaliser", async ({ page }) => {
  await projet(page, "Plan");
  const plan = page.getByRole("button", { name: "Plan", exact: true });
  const realiser = page.getByRole("button", { name: "Réaliser ce plan" });
  await ecrire(page, "Bonjour");
  await expect(agent(page).last()).toHaveAttribute("data-status", "done", { timeout: 20_000 });
  await plan.click();
  await expect(plan).toHaveAttribute("aria-pressed", "true");
  // Aucun plan n'est encore demandé.
  await expect(realiser).toHaveCount(0);
  await ecrire(page, "genre:switch_mode");
  await expect(agent(page).last().locator(".md")).toContainText("Écrire", { timeout: 15_000 });
  await expect(page.locator(".permission-card")).toHaveCount(0);
  await capture(page, "plan");
  // Il est bien passé en mode plan pour ce tour.
  await ecrire(page, "quel mode");
  await expect(agent(page).last().locator(".md")).toContainText("Mode : plan", { timeout: 15_000 });
  await realiser.click();
  await expect(plan).toHaveAttribute("aria-pressed", "false");
  await expect(agent(page).last().locator(".md")).toContainText("Le plan me va : réalise-le.", { timeout: 15_000 });
  await ecrire(page, "quel mode");
  await expect(agent(page).last().locator(".md")).toContainText("Mode : demande", { timeout: 15_000 });
});

test("on repart d'un ancien message dans un nouveau fil", async ({ page }) => {
  await projet(page, "Repartir");
  for (const dit of ["le bras est rouge", "la pince est bleue"]) {
    await ecrire(page, dit);
    await expect(agent(page).last().locator(".md")).toContainText(`Reçu : ${dit}`, { timeout: 20_000 });
  }
  const mien = page.locator("article.chat-message", { hasText: "la pince est bleue" }).first();
  await mien.hover();
  await capture(page, "repartir-bouton");
  await mien.getByRole("button", { name: "Repartir d'ici" }).click();
  await expect(affiche(page)).toHaveText("Reprise : la pince est bleue");
  await expect(agent(page)).toHaveCount(1);
  await expect(page.locator(".system-text")).toContainText("Repris de « Fil principal »");
  // Son message revient dans le champ, à réécrire.
  await expect(champ(page)).toHaveValue("la pince est bleue");
  await capture(page, "repartir");
  await champ(page).fill("la pince est verte");
  await champ(page).press("Enter");
  await expect(agent(page).last().locator(".md")).toContainText("Humain : la pince est verte", { timeout: 15_000 });
});

test("un agent a ses propres options de harness", async ({ page }) => {
  await projet(page, "Options");
  const dialogue = await reglagesProjet(page, "Agents");
  const mode = dialogue.getByLabel("Mode de Assistant");
  await expect(mode.locator("option")).toHaveText(["Par défaut (Demande avant d'écrire)", "Demande avant d'écrire", "Écrit sans demander"]);
  await mode.selectOption("libre");
  await capture(page, "options-agent");
  await page.keyboard.press("Escape");
  await ecrire(page, "quel mode");
  await expect(agent(page).last().locator(".md")).toContainText("Mode : libre", { timeout: 20_000 });
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("corriger et demander un plan tiennent sous le pouce", async ({ page }) => {
    await projet(page, "Pouce");
    await ecrire(page, "sois lent");
    await expect(page.locator(".chat-recipients")).toContainText("au travail", { timeout: 20_000 });
    await champ(page).fill("plutôt le bras gauche");
    for (const nom of ["Corriger", "Plan"]) {
      const b = (await page.getByRole("button", { name: nom, exact: true }).boundingBox())!;
      expect(b.height).toBeGreaterThanOrEqual(44);
      expect(b.x + b.width).toBeLessThanOrEqual(390);
    }
    // La dictée garde son gros bouton.
    expect((await page.getByRole("button", { name: "Dicter" }).boundingBox())!.width).toBeGreaterThan(110);
    await capture(page, "corriger-telephone");
    await page.getByRole("button", { name: "Corriger", exact: true }).tap();
    await expect(agent(page).last().locator(".md")).toContainText("Reçu : plutôt le bras gauche", { timeout: 15_000 });
  });
});
