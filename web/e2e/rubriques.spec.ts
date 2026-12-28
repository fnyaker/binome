import { type Locator, expect, test } from "@playwright/test";

import { RUBRIQUES_PROJET, type Rubrique, rubriquesApplication } from "../src/rubriques";
import { reglages, reglagesProjet } from "./rubriques";

// Les fenêtres de réglages : la liste des rubriques, au clavier et au doigt,
// et la recherche, qui doit trouver chaque réglage qu'elle cite.

test.beforeEach(async ({ page }) => {
  await page.goto("/#token=e2e");
});

/** Chaque réglage cité est dans sa rubrique. */
async function complete(fenetre: Locator, rubriques: Rubrique[]) {
  await expect(fenetre.getByRole("tab")).toHaveText(rubriques.map((r) => r.nom));
  for (const r of rubriques) {
    await fenetre.getByRole("tab", { name: r.nom, exact: true }).click();
    for (const { nom } of r.reglages) {
      const cle = JSON.stringify(nom);
      await expect(fenetre.locator(`[data-reglage=${cle}], [data-groupe=${cle}]`).first(), `${r.nom} : ${nom}`).toBeVisible();
    }
  }
}

test("chaque réglage que la recherche cite est dans sa rubrique", async ({ page }) => {
  const app = await reglages(page, "Général");
  await complete(app, rubriquesApplication(true));
  await page.keyboard.press("Escape");
  await page.locator(".new-project input").fill("Rubriques");
  await page.locator(".new-project button").click();
  await complete(await reglagesProjet(page, "Agents"), RUBRIQUES_PROJET);
});

test("la recherche ouvre la rubrique et montre le réglage", async ({ page }) => {
  const fenetre = await reglages(page, "Général");
  const recherche = fenetre.getByLabel("Chercher un réglage");
  await recherche.fill("MEMOIRE");
  await expect(fenetre.getByRole("tablist")).toBeHidden();
  await recherche.press("Enter");
  await expect(fenetre.getByRole("tab", { name: "Sécurité et conteneurs" })).toHaveAttribute("aria-selected", "true");
  await expect(fenetre.getByLabel("Mémoire par conteneur", { exact: true })).toBeFocused();
  await expect(fenetre.getByLabel("Mémoire par conteneur", { exact: true })).toBeInViewport();
  await expect(recherche).toHaveValue("");

  await recherche.fill("rien-de-tel");
  await expect(fenetre).toContainText("Aucun réglage ne correspond à « rien-de-tel ».");
  // Échap vide la recherche, puis ferme la fenêtre.
  await recherche.press("Escape");
  await expect(fenetre.getByRole("tablist")).toBeVisible();
  await recherche.press("Escape");
  await expect(fenetre).toBeHidden();
});

test("les flèches parcourent les rubriques", async ({ page }) => {
  const fenetre = await reglages(page, "Général");
  await fenetre.getByRole("tab", { name: "Général" }).press("ArrowDown");
  await expect(fenetre.getByRole("tab", { name: "Agents et modèles" })).toBeFocused();
  await expect(fenetre.getByRole("tabpanel", { name: "Agents et modèles" })).toBeVisible();
  await page.keyboard.press("End");
  await expect(fenetre.getByRole("tabpanel", { name: "Appareils" })).toBeVisible();
  await page.keyboard.press("ArrowDown");
  await expect(fenetre.getByRole("tabpanel", { name: "Général" })).toBeVisible();
});

test("les réglages des cartes se changent pour toute l'application", async ({ page }) => {
  const lire = async () => (await (await page.request.get("/api/settings", { headers: { "x-binome-token": "e2e" } })).json()).cardHistory;
  const fenetre = await reglages(page, "Cartes");
  await fenetre.getByLabel("Historique du code des cartes").uncheck();
  await expect.poll(lire).toBe(false);
  await fenetre.getByLabel("Historique du code des cartes").check();
  await expect.poll(lire).toBe(true);
});

test("retirer un agent demande une seconde fois", async ({ page }) => {
  await page.locator(".new-project input").fill("Retrait");
  await page.locator(".new-project button").click();
  const fenetre = await reglagesProjet(page, "Agents");
  await fenetre.getByLabel("Harness de l'agent").selectOption("opencode");
  await fenetre.getByRole("button", { name: "Ajouter un agent" }).click();
  const fiches = fenetre.locator("[data-agent]");
  const n = await fiches.count();
  await fiches.last().getByRole("button", { name: /^Retirer/ }).click();
  await expect(fiches).toHaveCount(n);
  await fiches.last().getByRole("button", { name: "Retirer du projet" }).click();
  await expect(fiches).toHaveCount(n - 1);
});

test.describe("sur téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la liste d'abord, puis la rubrique et son retour", async ({ page }) => {
    await page.getByTitle("Réglages", { exact: true }).tap();
    const fenetre = page.getByRole("dialog", { name: "Réglages" });
    await expect(fenetre.getByRole("tablist")).toBeVisible();
    await expect(fenetre.getByRole("tabpanel")).toBeHidden();
    await fenetre.getByRole("tab", { name: "Réseau" }).tap();
    await expect(fenetre.getByRole("tablist")).toBeHidden();
    expect((await fenetre.getByRole("tabpanel").boundingBox())!.width).toBe(390);
    await fenetre.getByRole("button", { name: "Retour aux rubriques" }).tap();
    await expect(fenetre.getByRole("tab", { name: "Réseau" })).toBeFocused();
  });

  test("le retour du navigateur ramène à la liste, puis ferme les Réglages", async ({ page }) => {
    // Sans harness par défaut, un nouveau projet n'a pas d'agent.
    const entetes = { "x-binome-token": "e2e" };
    const actuels = await (await page.request.get("/api/settings", { headers: entetes })).json();
    await page.request.put("/api/settings", { headers: entetes, data: { ...actuels, defaultHarness: "opencode" } });
    await page.locator(".new-project input").fill("Retours");
    await page.locator(".new-project button").tap();
    await expect(page.locator(".agent-pill")).toContainText("Assistant");
    const adresse = page.url();
    const fenetre = page.getByRole("dialog", { name: "Réglages", exact: true });
    const ouvrir = async () => {
      await page.getByRole("button", { name: "Ouvrir le panneau du projet" }).tap();
      await page.locator(".cote-pied").getByRole("button", { name: "Réglages" }).tap();
      await expect(fenetre.getByRole("tablist")).toBeVisible();
    };
    await ouvrir();
    await fenetre.getByRole("tab", { name: "Voix" }).tap();
    await expect(fenetre.getByRole("tablist")).toBeHidden();
    await page.goBack();
    await expect(fenetre.getByRole("tablist")).toBeVisible();
    await expect(fenetre.getByRole("tab", { name: "Voix" })).toBeFocused();
    await page.goBack();
    await expect(fenetre).toHaveCount(0);
    // Fermée depuis une rubrique, elle ne laisse rien derrière elle.
    await ouvrir();
    await fenetre.getByRole("tab", { name: "Voix" }).tap();
    await fenetre.getByTitle("Fermer").tap();
    await expect(fenetre).toHaveCount(0);
    expect(page.url()).toBe(adresse);
    await page.goBack();
    await expect(page.locator(".new-project input")).toBeVisible();
  });
});
