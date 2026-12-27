import { type APIRequestContext, expect, test } from "@playwright/test";

import { reglages } from "./rubriques";

// L'entretien (docs/entretien.md) : la place sur le disque, avec les images du
// faux Podman (playwright.config.ts).

const LOT = "entretien";
const entetes = { "x-binome-token": "e2e" };

async function projetJete(request: APIRequestContext, nom: string) {
  const r = await request.post("/api/projects", { headers: entetes, data: { name: nom } });
  const { id } = await r.json();
  const fin = await request.delete(`/api/projects/${id}`, { headers: entetes, data: { confirm: "supprimer essai" } });
  expect(fin.status()).toBe(204);
}

test("la place sur le disque se lit et se nettoie ligne par ligne", async ({ page, request }, info) => {
  const nom = `essai ${info.project.name}`;
  await projetJete(request, nom);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#token=e2e");
  const fenetre = await reglages(page, "Entretien");
  const poste = (cle: string) => fenetre.locator(`[data-poste=${cle}]`);
  await expect(fenetre.locator(".entretien-tete").first().getByRole("status")).toContainText(/Binome garde .* Il reste/);

  await poste("images").locator("summary").click();
  await expect(poste("images")).toContainText("Codex");
  await expect(poste("images")).not.toContainText("postgres");
  const prise = poste("images").locator("li", { hasText: "Recettes des projets" });
  await expect(prise).toContainText("Un conteneur en est fait en ce moment.");
  await expect(prise.getByRole("button")).toHaveCount(0);

  await poste("corbeille").locator("summary").click();
  const ligne = poste("corbeille").locator("li", { hasText: nom });
  await ligne.getByRole("button", { name: `Nettoyer ${nom}` }).click();
  await expect(ligne.getByRole("group")).toContainText("Ce qui sera perdu. Le projet et ses fichiers, pour de bon");
  await expect(ligne.getByRole("button", { name: "Garder" })).toBeFocused();
  await page.screenshot({ path: info.outputPath(`${LOT}-place.png`) });
  // Garder ne touche à rien.
  await ligne.getByRole("button", { name: "Garder" }).click();
  await ligne.getByRole("button", { name: `Nettoyer ${nom}` }).click();
  await ligne.getByRole("button", { name: "Nettoyer pour de bon" }).click();
  await expect(fenetre.getByText(`${nom} : c'est nettoyé.`)).toBeVisible();
  await expect(ligne).toHaveCount(0);
  await expect(poste("corbeille"), "la liste reste ouverte").toHaveAttribute("open", "");

  await page.route("**/api/place", (r) => r.fulfill({ status: 500, body: "Le disque ne répond pas." }));
  await fenetre.getByRole("button", { name: "Peser à nouveau" }).click();
  await expect(fenetre.getByRole("alert").first()).toContainText("Le disque ne répond pas.");
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("la place tient dans l'écran", async ({ page }, info) => {
    await page.goto("/#token=e2e");
    const fenetre = await reglages(page, "Entretien");
    const poste = fenetre.locator("[data-poste=images]");
    await poste.locator("summary").click();
    await poste.locator("li", { hasText: "Codex" }).getByRole("button").first().click();
    await expect(poste.getByRole("group")).toContainText("Binome ne se sert plus de cette version.");
    await page.waitForTimeout(400);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.screenshot({ path: info.outputPath(`${LOT}-place-telephone.png`) });
  });
});
