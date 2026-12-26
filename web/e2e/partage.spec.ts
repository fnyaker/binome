import { expect, test } from "@playwright/test";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { reglages, reglagesProjet } from "./rubriques";

// Exporter, importer, partager (docs/partage.md).

const entetes = { "x-binome-token": "e2e" };
const LOT = "ecosysteme";

async function projet(page: import("@playwright/test").Page, nom: string): Promise<string> {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const liste = await (await page.request.get("/api/projects", { headers: entetes })).json();
  return liste.find((p: { name: string }) => p.name === nom).id;
}

test("un projet sort dans un fichier et revient depuis l'accueil", async ({ page }, info) => {
  const nom = `Voyage ${info.project.name}`;
  const id = await projet(page, nom);
  const data = { canevas: "root", titre: "Valise" };
  await page.request.post(`/api/projects/${id}/modeles/livre/kanban/poser`, { headers: entetes, data });
  await expect(page.locator(".element.carte")).toHaveCount(1);
  const fenetre = await reglagesProjet(page, "Export et modèle");
  await expect(fenetre.getByLabel("Avec la conversation")).not.toBeChecked();
  await page.screenshot({ path: info.outputPath(`${LOT}-export.png`) });
  const [telecharge] = await Promise.all([page.waitForEvent("download"), fenetre.getByRole("button", { name: "Exporter" }).click()]);
  expect(telecharge.suggestedFilename()).toBe(`${nom}.binome`);
  await expect(fenetre.locator(".echange-bilan")).toContainText("est enregistré");
  const chemin = info.outputPath("projet.binome");
  await telecharge.saveAs(chemin);

  await page.goto("/#token=e2e");
  await page.getByRole("button", { name: "Importer un projet…" }).click();
  const importer = page.getByRole("dialog", { name: "Importer un projet" });
  // Un fichier qui n'en est pas un ne crée rien.
  const faux = info.outputPath("faux.binome");
  writeFileSync(faux, "bonjour");
  await importer.locator("input[type=file]").setInputFiles(faux);
  await expect(importer.getByRole("alert")).toContainText("abîmé");
  await importer.locator("input[type=file]").setInputFiles(chemin);
  await expect(importer.getByRole("status")).toContainText("est importé");
  await page.screenshot({ path: info.outputPath(`${LOT}-import.png`) });
  await importer.getByRole("button", { name: `Ouvrir « ${nom} (importé) »` }).click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".element.carte")).toHaveCount(1);
});

test("une carte et un rôle passent d'un projet à l'autre", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const avant = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const id = await projet(page, `Donne ${info.project.name}`);
  const pose = await page.request.post(`/api/projects/${id}/modeles/livre/kanban/poser`, {
    headers: entetes,
    data: { canevas: "root", titre: `Courses ${info.project.name}` },
  });
  expect(pose.ok()).toBeTruthy();
  await page.locator(".element.carte").first().waitFor();
  await page.locator(".element.carte .handle").first().click();
  await page.locator(".element.carte").first().getByRole("button", { name: /Réglages/ }).first().click();
  const carte = page.getByRole("dialog", { name: /Réglages de la carte/ });
  const [telecharge] = await Promise.all([
    page.waitForEvent("download"),
    carte.getByRole("button", { name: "Partager dans un fichier" }).click(),
  ]);
  // Chromium n'ouvre pas ici un chemin accentué, comme celui de ce test.
  const chemin = join(mkdtempSync(join(tmpdir(), "partage-")), "carte.binome.json");
  await telecharge.saveAs(chemin);
  // Le rôle d'un ami, dans le même fichier.
  const fichier = JSON.parse(readFileSync(chemin, "utf8"));
  fichier.roles = [{ id: "x", name: `Jardinier ${info.project.name}`, prompt: "Tu arroses." }];
  writeFileSync(chemin, JSON.stringify(fichier));

  await projet(page, `Reçoit ${info.project.name}`);
  await page.getByRole("button", { name: /Modèles|modèle/ }).first().click();
  const modeles = page.getByRole("dialog", { name: "Modèles" });
  await modeles.getByRole("button", { name: "Ouvrir un fichier partagé…" }).click();
  const ouvrir = page.getByRole("dialog", { name: "Ouvrir un fichier partagé" });
  await ouvrir.locator("input[type=file]").setInputFiles(chemin);
  await expect(ouvrir.getByRole("checkbox", { name: /Courses/ })).toBeChecked();
  await page.screenshot({ path: info.outputPath(`${LOT}-partage.png`) });
  await ouvrir.getByRole("button", { name: "Garder (2)" }).click();
  await expect(ouvrir.getByRole("status")).toContainText("Gardés : Courses");
  await ouvrir.getByRole("button", { name: "Fermer" }).last().click();
  await expect(modeles.getByRole("button", { name: `Poser Courses ${info.project.name}` })).toBeVisible();
  await page.keyboard.press("Escape");
  const roles = await reglages(page, "Rôles");
  await expect(roles.getByLabel(`Nom du rôle Jardinier ${info.project.name}`)).toBeVisible();
  // Les rôles sont ceux de tout le banc : les autres tests retrouvent les leurs.
  await page.goto("about:blank");
  await page.request.put("/api/settings", { headers: entetes, data: avant });
});

test("au téléphone, l'import tient dans l'écran", async ({ page }, info) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/#token=e2e");
  await page.getByRole("button", { name: "Importer un projet…" }).click();
  const bouton = page.getByRole("button", { name: "Choisir un fichier…" });
  await expect(bouton).toBeVisible();
  await page.waitForTimeout(400);
  await page.screenshot({ path: info.outputPath(`${LOT}-import-telephone.png`) });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
