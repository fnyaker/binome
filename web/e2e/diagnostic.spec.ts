import { expect, test } from "@playwright/test";

import { reglages } from "./rubriques";

// Le diagnostic du PC (docs/diagnostic.md), avec les faux harness et le faux
// Podman du banc d'essai.

const LOT = "ecosysteme";

test("le diagnostic dit ce qui marche, ce qui manque et quoi faire", async ({ page, context }, info) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.setViewportSize({ width: 1440, height: 900 });
  // Ce PC a peut-être LibreOffice : le test, lui, dit toujours qu'il manque.
  await page.route("**/api/diagnostic", async (r) => {
    const reponse = await r.fetch();
    const d = await reponse.json();
    const absent = { etat: "absent", detail: "Introuvable", cause: "Les documents perdent leur mise en page.", faire: "Installe LibreOffice." };
    d.points = d.points.map((p: { nom: string }) => (p.nom === "LibreOffice" ? { ...p, ...absent } : p));
    await r.fulfill({ response: reponse, json: d });
  });
  await page.goto("/#token=e2e");
  const fenetre = await reglages(page, "Diagnostic");
  const point = (nom: string) => fenetre.locator(`[data-point=${JSON.stringify(nom)}]`);
  await expect(point("opencode")).toContainText("Marche", { timeout: 30_000 });
  await expect(point("Trousseau des secrets")).toContainText("Répond");
  await expect(fenetre.locator(".diagnostic-tete").getByRole("status")).toContainText(/PC\.|attention\./);
  await expect(point("LibreOffice")).toContainText("Absent");
  await expect(point("LibreOffice").locator(".diagnostic-faire")).toContainText("Installe LibreOffice");
  await page.screenshot({ path: info.outputPath(`${LOT}-diagnostic.png`) });

  await fenetre.getByRole("button", { name: "Copier le rapport" }).click();
  await expect(fenetre.getByRole("button", { name: "Rapport copié" })).toBeVisible();
  const texte = await page.evaluate(() => navigator.clipboard.readText());
  expect(texte).toMatch(/^Binome \d.*\n\nConteneurs\n- /);
  expect(texte).toContain("LibreOffice : absent, Introuvable\n  Cause : ");

  await fenetre.getByRole("button", { name: "Relancer" }).click();
  await expect(fenetre.getByRole("button", { name: "Copier le rapport" })).toBeVisible();
  // L'ancien reste à l'écran jusqu'au nouveau : attendre celui-ci.
  await expect(fenetre.locator(".diagnostic-tete")).toHaveAttribute("aria-busy", "false", { timeout: 30_000 });
  await expect(point("opencode")).toContainText("Marche");

  await page.unroute("**/api/diagnostic");
  await page.route("**/api/diagnostic", (r) => r.fulfill({ status: 500, body: "Le moteur a calé." }));
  await fenetre.getByRole("button", { name: "Relancer" }).click();
  await expect(fenetre.getByRole("alert")).toContainText("Le moteur a calé.");
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("le diagnostic tient dans l'écran", async ({ page }, info) => {
    await page.goto("/#token=e2e");
    const fenetre = await reglages(page, "Diagnostic");
    await expect(fenetre.locator("[data-point]").first()).toBeVisible();
    await page.waitForTimeout(400);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.screenshot({ path: info.outputPath(`${LOT}-diagnostic-telephone.png`) });
  });
});
