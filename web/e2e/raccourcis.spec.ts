import { type Page, expect, test } from "@playwright/test";

import { reglages } from "./rubriques";

// Les raccourcis réglables (docs/reperes.md § 1) : changés dans les Réglages,
// ils servent aussitôt sur le canevas, dans une carte et dans l'aide.

const LOT = "entretien";
const entetes = { "x-binome-token": "e2e" };

async function remettre(page: Page) {
  const s = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...s, shortcuts: {}, defaultHarness: "opencode" } });
}
test.beforeEach(({ page }) => remettre(page));
test.afterEach(({ page }) => remettre(page));

async function projet(page: Page, nom: string) {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

test("un raccourci se change, un conflit se dit, et tout revient à l'origine", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await projet(page, "Raccourcis");
  await page.getByRole("button", { name: "+ Note" }).click();
  await expect(page.locator(".element.note textarea")).toBeFocused();
  await page.keyboard.type("Une idée");
  await page.keyboard.press("Escape");

  // Depuis l'aide, d'un bouton.
  await page.locator(".viewport").click({ position: { x: 20, y: 200 } });
  await page.keyboard.press("?");
  const aide = page.getByRole("dialog", { name: "Raccourcis clavier" });
  await aide.getByRole("button", { name: "Changer les raccourcis" }).click();
  const fenetre = page.getByRole("dialog", { name: "Réglages", exact: true });
  const ligne = (nom: string) => fenetre.locator(`[data-reglage="${nom}"]`);

  const dupliquer = fenetre.getByLabel("Dupliquer le choix", { exact: true });
  await expect(dupliquer).toHaveValue("Ctrl+D");
  await dupliquer.press("Control+z");
  await expect(dupliquer).toHaveValue("Ctrl+Z");
  await expect(ligne("Dupliquer le choix").getByRole("alert")).toHaveText("Ctrl+Z sert aussi à « Annuler » : change l'un des deux.");
  await expect(ligne("Annuler").getByRole("alert")).toContainText("Dupliquer le choix");
  await page.screenshot({ path: info.outputPath(`${LOT}-raccourcis-conflit.png`) });

  // Une lettre seule ne se prend pas : rien ne change, et la raison se lit.
  await dupliquer.press("j");
  await expect(ligne("Dupliquer le choix").getByRole("alert")).toContainText("ajoute Ctrl, Alt ou Maj");
  await expect(dupliquer).toHaveValue("Ctrl+Z");
  await dupliquer.press("Alt+j");
  await expect(dupliquer).toHaveValue("Alt+J");
  await expect(fenetre.getByRole("alert")).toHaveCount(0);
  await fenetre.getByLabel("Chercher et agir", { exact: true }).press("Control+Alt+p");
  await fenetre.getByLabel("Annuler", { exact: true }).press("Alt+u");
  await expect(fenetre.getByLabel("Annuler", { exact: true })).toHaveValue("Alt+U");
  // Les touches servent dès que le moteur les a gardées.
  await expect(fenetre.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(fenetre).toHaveCount(0);

  // Les nouvelles touches servent, les anciennes non.
  await page.locator(".element.note .handle").click();
  await page.keyboard.press("Alt+j");
  await expect(page.locator(".element.note")).toHaveCount(2);
  // Ni Binome, ni le navigateur dans la note qu'on vient d'écrire.
  await page.keyboard.press("Control+z");
  await expect(page.locator(".element.note")).toHaveCount(2);
  for (const n of [0, 1]) await expect(page.locator(".element.note textarea").nth(n)).toHaveValue("Une idée");
  await expect(page.getByRole("button", { name: "Annuler", exact: true })).toHaveAttribute("title", "Annuler (Alt+U)");
  await page.keyboard.press("Alt+u");
  await expect(page.locator(".element.note")).toHaveCount(1);
  await page.locator(".element.note .handle").click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Dupliquer" })).toContainText("Alt+J");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+Alt+p");
  await expect(page.getByRole("combobox")).toBeFocused();
  await page.keyboard.press("Control+Alt+p");

  // Après un rechargement aussi ; puis un seul revient, puis tous.
  await page.reload();
  await expect(page.locator(".status.online")).toBeVisible();
  await reglages(page, "Raccourcis clavier");
  await fenetre.getByRole("button", { name: "Revenir à Ctrl+Z pour « Annuler »" }).click();
  await expect(fenetre.getByLabel("Annuler", { exact: true })).toHaveValue("Ctrl+Z");
  await expect(dupliquer).toHaveValue("Alt+J");
  await page.screenshot({ path: info.outputPath(`${LOT}-raccourcis.png`) });
  await fenetre.getByRole("button", { name: "Tout remettre comme à l'origine" }).click();
  await fenetre.getByRole("button", { name: "Remettre tous les raccourcis d'origine" }).click();
  await expect(dupliquer).toHaveValue("Ctrl+D");
  await expect(fenetre.getByRole("button", { name: /Revenir à Ctrl/ })).toHaveCount(0);
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("les raccourcis tiennent dans l'écran", async ({ page }, info) => {
    const s = await (await page.request.get("/api/settings", { headers: entetes })).json();
    await page.request.put("/api/settings", { headers: entetes, data: { ...s, shortcuts: { retablir: "Ctrl+Alt+Maj+Retour arrière", dupliquer: "Ctrl+Z" } } });
    await page.goto("/#token=e2e");
    const fenetre = await reglages(page, "Raccourcis clavier");
    await expect(fenetre.getByLabel("Rétablir", { exact: true })).toHaveValue("Ctrl+Alt+Maj+Retour arrière");
    await page.waitForTimeout(400);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.screenshot({ path: info.outputPath(`${LOT}-raccourcis-telephone.png`) });
  });
});
