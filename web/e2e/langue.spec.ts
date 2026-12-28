import { expect, test } from "@playwright/test";

const ENTETES = { "x-binome-token": "e2e" };

// Le même moteur sert toute la suite : il finit en français, quoi qu'il arrive.
test.afterEach(async ({ request }) => {
  const reglages = await (await request.get("/api/settings", { headers: ENTETES })).json();
  const r = await request.put("/api/settings", { headers: ENTETES, data: { ...reglages, language: "fr" } });
  expect(r.ok()).toBe(true);
});

test("la langue se change dans les réglages, pour la page et pour le moteur", async ({ page }) => {
  await page.goto("/#token=e2e");
  await expect(page.locator("html")).toHaveAttribute("lang", "fr");
  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  const choix = page.getByLabel("Langue de Binome (language)");
  await expect(choix).toHaveValue("fr");
  await expect(page.getByText("La page se recharge.")).toBeVisible();

  await choix.selectOption("en");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  const refus = await page.request.put("/api/settings", {
    headers: ENTETES,
    data: { ...(await (await page.request.get("/api/settings", { headers: ENTETES })).json()), language: "tlh" },
  });
  expect(refus.status()).toBe(400);
  expect(await refus.text()).toContain("Binome doesn’t speak the language “tlh”.");
});
