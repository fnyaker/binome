import { type Page, expect, test } from "@playwright/test";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Sauvegardes (docs/sauvegardes.md) : sauvegarder, se tromper, restaurer ;
// un projet plus récent que Binome s'ouvre en lecture seule.

async function nouveauProjet(page: Page, nom: string) {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

const sections = (page: Page) => page.locator(".section input.inline");

test("un projet revient à une sauvegarde", async ({ page }, info) => {
  const nom = `Sauvé ${info.project.name}`;
  await nouveauProjet(page, nom);
  await page.getByTitle("Nouvelle section").click();
  await sections(page).fill("À garder");
  await sections(page).press("Enter");

  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  const projet = page.locator(`.sauvegardes details[data-projet='${nom}']`);
  await expect(projet.locator("summary")).toContainText("pas encore sauvegardé");
  await projet.locator("summary").click();
  await projet.getByRole("button", { name: "Sauvegarder maintenant" }).click();
  await expect(page.locator(".sauvegardes [role=status]")).toHaveText(`« ${nom} » est sauvegardé.`);
  await page.keyboard.press("Escape");

  // L'erreur : une section de trop.
  await page.getByTitle("Nouvelle section").click();
  await expect(sections(page)).toHaveCount(2);

  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  await projet.locator("summary").click();
  await expect(projet.locator("li")).toHaveCount(1);
  await projet.locator("li").getByRole("button", { name: "Restaurer" }).click();
  await expect(page.locator(".sauvegardes [role=status]")).toContainText(`« ${nom} » est revenu au`);
  await expect(page.locator(".closed-banner")).toContainText("projet restauré depuis une sauvegarde");
  // Une restauration se défait, puis se refait.
  await expect(projet).toHaveAttribute("open", "");
  await page.getByRole("button", { name: "Annuler cette restauration" }).click();
  await expect(projet.locator("li[data-raison='avant-restauration']")).toHaveCount(2);
  await page.getByRole("button", { name: "Annuler cette restauration" }).click();
  await expect(projet.locator("li[data-raison='avant-restauration']")).toHaveCount(3);
  await page.keyboard.press("Escape");
  await page.locator(".closed-banner").getByRole("button", { name: "Retour aux projets" }).click();
  await page.getByRole("button", { name: nom, exact: true }).click();
  await expect(sections(page)).toHaveCount(1);
  await expect(sections(page)).toHaveValue("À garder");

  // L'état d'avant est là aussi ; effacer demande deux fois.
  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  await projet.locator("summary").click();
  const avant = projet.locator("li[data-raison='avant-restauration']").first();
  await expect(avant).toContainText("avant une restauration");
  await avant.getByRole("button", { name: "Effacer" }).click();
  await avant.getByRole("button", { name: "Effacer pour de bon" }).click();
  await expect(page.locator(".sauvegardes [role=status]")).toHaveText("Sauvegarde effacée.");
});

test("un projet plus récent que Binome s'ouvre en lecture seule", async ({ page }, info) => {
  const nom = `Futur ${info.project.name}`;
  // Le moteur garde un projet ouvert : on change celui qu'il n'a pas encore ouvert.
  await page.goto("/#token=e2e");
  const cree = await page.request.post("/api/projects", { headers: { "x-binome-token": "e2e" }, data: { name: nom } });
  const { id } = await cree.json();
  const dossier = join(process.env.BINOME_E2E_DATA!, id);
  expect(readdirSync(dossier)).toContain("project.json");
  const index = join(dossier, "project.json");
  writeFileSync(index, JSON.stringify({ ...JSON.parse(readFileSync(index, "utf8")), format: 999 }));
  await page.reload();
  await page.getByRole("button", { name: nom, exact: true }).click();
  await expect(page.locator(".closed-banner")).toContainText("Lecture seule");
  await page.getByTitle("Nouvelle section").click();
  await expect(sections(page)).toHaveCount(0);
});
