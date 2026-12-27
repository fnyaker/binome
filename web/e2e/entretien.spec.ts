import { readFileSync } from "node:fs";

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
  await expect(fenetre.locator("[data-groupe=\"Place sur le disque\"]").getByRole("status")).toContainText(/Binome garde .* Il reste/);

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

test("une version plus récente se dit, et ne s'installe que d'un geste", async ({ page, context }, info) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#token=e2e");
  const fenetre = await reglages(page, "Entretien");
  const binome = fenetre.locator("[data-version-binome]");
  await fenetre.getByRole("button", { name: "Vérifier maintenant" }).click();
  await expect(binome).toContainText("Plus récent");
  await expect(binome.locator("pre")).toContainText("git pull");
  await binome.getByRole("button", { name: "Copier les commandes" }).click();
  await expect(binome.getByRole("button", { name: "Commandes copiées" })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toMatch(/^cd '.*'\ngit pull\ncd web && npm install && npm run build && cd \.\.\ncargo run --release -p binome$/);

  const harness = fenetre.locator("[data-harness=opencode]");
  await expect(harness).toContainText("la 99.1.0 est publiée");
  await page.screenshot({ path: info.outputPath(`${LOT}-versions.png`) });
  await harness.getByRole("button", { name: "Passer opencode à la dernière version" }).click();
  await expect(harness).toContainText("À jour");
  await expect(harness).toContainText("opencode-ai 99.1.0");
  await harness.getByRole("button", { name: "Revenir aux versions d'origine de opencode" }).click();
  await expect(harness).toContainText("la 99.1.0 est publiée");
  await fenetre.getByLabel("Chercher des mises à jour").selectOption("manual");
  await expect(fenetre.getByLabel("Chercher des mises à jour")).toHaveValue("manual");
  await fenetre.getByLabel("Chercher des mises à jour").selectOption("daily");
  await page.keyboard.press("Escape");

  // La cloche le dit aussi, et mène au réglage.
  await page.reload();
  await page.getByRole("button", { name: /^Notifications/ }).click();
  const centre = page.getByRole("dialog", { name: "Notifications" });
  await centre.getByRole("button", { name: /Une version plus récente de Binome existe/ }).click();
  await expect(page.getByRole("dialog", { name: "Réglages" }).getByRole("button", { name: "Vérifier maintenant" })).toBeVisible();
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

  test("le journal technique tient dans l'écran", async ({ page }, info) => {
    await page.goto("/#token=e2e");
    const fenetre = await reglages(page, "Diagnostic");
    const journal = fenetre.getByRole("region", { name: "Journal technique du moteur" });
    await expect(fenetre.locator("[data-point]").first()).toBeVisible();
    await expect(journal).toContainText(/INFO/);
    await journal.scrollIntoViewIfNeeded();
    await page.waitForTimeout(400);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.screenshot({ path: info.outputPath(`${LOT}-journal-telephone.png`) });
  });
  test("les mises à jour tiennent dans l'écran", async ({ page }, info) => {
    await page.goto("/#token=e2e");
    const fenetre = await reglages(page, "Entretien");
    await fenetre.getByRole("button", { name: "Vérifier maintenant" }).click();
    await expect(fenetre.locator("[data-version-binome] pre")).toBeVisible();
    await page.waitForTimeout(400);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.screenshot({ path: info.outputPath(`${LOT}-versions-telephone.png`) });
  });
});

test("le journal technique se lit, se filtre, s'exporte et s'efface", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#token=e2e");
  const fenetre = await reglages(page, "Diagnostic");
  const journal = fenetre.getByRole("region", { name: "Journal technique du moteur" });
  await journal.scrollIntoViewIfNeeded();
  await expect(journal).toContainText(/INFO/);
  await page.waitForTimeout(300);
  await page.screenshot({ path: info.outputPath(`${LOT}-journal.png`) });
  const attendu = page.waitForEvent("download");
  await fenetre.getByRole("button", { name: "Exporter", exact: true }).click();
  const fichier = await attendu;
  expect(fichier.suggestedFilename()).toMatch(/^binome-journal-\d{4}-\d\d-\d\d\.txt$/);
  const texte = readFileSync((await fichier.path())!, "utf8");
  expect(texte).toMatch(/^Journal technique de Binome /);
  expect(texte, "le dossier personnel est masqué").not.toContain("binome-e2e-home-");
  await fenetre.getByLabel("Montrer dans le journal technique").selectOption("problemes");
  await expect(journal).not.toContainText("INFO");
  await fenetre.getByLabel("Montrer dans le journal technique").selectOption("tout");
  await fenetre.getByRole("button", { name: "Effacer", exact: true }).click();
  await fenetre.getByRole("button", { name: "Effacer le journal" }).click();
  // Le moteur y écrit encore : il est court, pas forcément vide.
  await expect.poll(async () => (await journal.locator("p").count()) < 20).toBe(true);

  const place = fenetre.getByLabel("Place du journal technique (Mo, 0 : pas de journal)");
  await place.fill("0");
  await place.press("Tab");
  await expect(journal).toContainText("Le journal est éteint.");
  await place.fill("5");
  await place.press("Tab");
  await expect(journal).not.toContainText("Le journal est éteint.");

  await page.route("**/api/journal-technique", (r) => r.fulfill({ status: 500, body: "Le trousseau ne répond pas." }));
  await fenetre.getByRole("button", { name: "Relire" }).click();
  await expect(fenetre.getByRole("alert")).toContainText("Le trousseau ne répond pas.");
});
