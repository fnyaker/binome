import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.goto("/#token=e2e");
});

test("le thème choisi dans les réglages est gardé", async ({ page }) => {
  await page.getByTitle("Réglages").click();
  const dialog = page.getByRole("dialog", { name: "Réglages" });
  await dialog.locator("label", { hasText: "Thème" }).locator("select").selectOption("dark");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
});

test("supprimer un projet demande la phrase de confirmation", async ({ page }) => {
  await page.locator(".new-project input").fill("Essai suppression");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await page.getByRole("button", { name: "← Projets" }).click();

  await page.getByTitle("Supprimer Essai suppression").click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.locator(".phrase")).toHaveText("supprimer essai");
  const confirm = dialog.getByRole("button", { name: "Supprimer le projet" });
  await dialog.getByLabel("Phrase de confirmation").fill("supprimer");
  await expect(confirm).toBeDisabled();
  await dialog.getByLabel("Phrase de confirmation").fill("Supprimer essai");
  await confirm.click();
  await expect(dialog).toBeHidden();
  await expect(page.locator(".projects")).not.toContainText("Essai suppression");
});

test("on supprime ce qu'on crée : section, sous-canevas", async ({ page }) => {
  await page.locator(".new-project input").fill("Ménage");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();

  await page.locator(".sidebar h3 button[title='Nouvelle section']").click();
  const head = page.locator(".section-head").first();
  await head.hover();
  await head.getByTitle(/Supprimer la section/).click();
  await expect(page.locator(".section")).toHaveCount(0);

  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  await expect(page.locator(".element.portal")).toHaveCount(1);
  const entry = page.locator(".tree li").nth(1);
  await entry.hover();
  await entry.getByTitle(/Supprimer/).click();
  await expect(page.locator(".element.portal")).toHaveCount(0);
  await expect(page.locator(".tree li")).toHaveCount(1);
});
