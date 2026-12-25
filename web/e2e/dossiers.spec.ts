import { expect, test } from "@playwright/test";

// Dossiers supplémentaires partagés avec les agents (voir docs/dossiers.md).
// Le dossier personnel du moteur (playwright.config.ts) contient Documents,
// Code et un .ssh caché.

const entetes = { "x-binome-token": "e2e" };

test("on partage un dossier avec le sélecteur, puis le projet en ajoute un", async ({ page }) => {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", {
    headers: entetes,
    data: { ...reglages, defaultHarness: "opencode", extraFolders: [] },
  });
  expect(res.ok()).toBeTruthy();
  await page.goto("/#token=e2e");

  // Réglages : ajouter Documents, choisi dans le sélecteur.
  await page.getByTitle("Réglages").click();
  const dialog = page.getByRole("dialog", { name: "Réglages" });
  const dossiers = dialog.locator("section.folders");
  await expect(dossiers).toContainText("Aucun dossier partagé.");
  await dossiers.getByRole("button", { name: "Ajouter un dossier" }).click();
  const selecteur = dossiers.getByRole("group", { name: "Choisir un dossier à partager" });
  await expect(selecteur.locator(".picker-list li")).toHaveText(["Binome — refusé", "Code", "Documents"]);

  // Le dossier personnel entier ne se choisit pas, un dossier refusé dit pourquoi.
  const choisir = selecteur.getByRole("button", { name: "Choisir ce dossier" });
  await expect(choisir).toBeDisabled();
  await expect(selecteur).toContainText("Ouvre le dossier à choisir.");
  await selecteur.getByRole("button", { name: "Binome" }).click();
  await expect(selecteur).toContainText("ne peut pas être partagé");
  await expect(choisir).toBeDisabled();
  await selecteur.getByRole("button", { name: "Dossier parent" }).click();
  await selecteur.getByRole("button", { name: "Documents" }).click();
  await expect(selecteur.locator(".picker-path")).toHaveText(/\/Documents$/);
  await expect(selecteur.locator(".picker-list li")).toHaveText(["Dossier parent", "notes"]);
  await selecteur.getByRole("button", { name: "Choisir ce dossier" }).click();
  await expect(selecteur).toBeHidden();
  await expect(dossiers.getByRole("alert")).toHaveCount(0);
  const nom = dossiers.getByLabel("Nom du dossier Documents");
  await expect(nom).toHaveValue("Documents");
  await expect(dossiers.getByLabel("Documents en écriture")).not.toBeChecked();

  // Renommer, puis cocher « écriture ».
  await nom.fill("Docs");
  await nom.blur();
  await dossiers.getByLabel("Docs en écriture").check();
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.reload();
  await page.getByTitle("Réglages").click();
  await expect(dossiers.getByLabel("Nom du dossier Docs")).toHaveValue("Docs");
  await expect(dossiers.getByLabel("Docs en écriture")).toBeChecked();
  await expect(dossiers.locator("td.mono")).toHaveText(/\/Documents$/);
  await page.keyboard.press("Escape");

  // Un projet hérite de Docs et ajoute Code ; l'agent n'en voit qu'un.
  await page.locator(".new-project input").fill("Dossiers");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await page.getByTitle("Réglages du projet").click();
  const projet = page.getByRole("dialog", { name: "Réglages du projet" });
  const siens = projet.locator("section.folders");
  await expect(siens.locator("tr", { hasText: "Docs" })).toContainText("hérité des réglages");
  await siens.getByRole("button", { name: "Ajouter un dossier" }).click();
  const choix = siens.getByRole("group", { name: "Choisir un dossier à partager" });
  await choix.getByRole("button", { name: "Code" }).click();
  await choix.getByRole("button", { name: "Choisir ce dossier" }).click();
  await expect(siens.getByLabel("Nom du dossier Code")).toHaveValue("Code");
  await expect(siens.getByLabel("Code en écriture")).not.toBeChecked();

  await projet.getByLabel("Dossiers de Assistant").selectOption("selection");
  await expect(projet.getByLabel("Assistant voit Docs")).toBeChecked();
  await projet.getByLabel("Assistant voit Docs").uncheck();
  await expect(projet.getByLabel("Assistant voit Code")).toBeChecked();
  // Le choix est enregistré dans le projet.
  await expect
    .poll(async () => {
      const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
      const p = projets.find((x: { name: string }) => x.name === "Dossiers");
      return [p.extraFolders?.map((f: { name: string }) => f.name), p.agents[0].folders];
    })
    .toEqual([["Code"], ["Code"]]);

  // L'agent liste ce qu'il voit (le faux harness appelle l'outil lister_dossiers).
  await page.keyboard.press("Escape");
  await page.locator('textarea[aria-label="Message"]').fill("outil:json lister_dossiers {}");
  await page.locator('button[aria-label="Envoyer"]').click();
  const reponse = page.locator(".chat-message", { hasText: "Dossier de travail : /projet" });
  await expect(reponse).toContainText("Code : /dossiers/Code, lecture seule", { timeout: 15_000 });
  await expect(reponse).not.toContainText("Docs");

  // Les autres tests n'ont pas de dossier partagé.
  const apres = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...apres, extraFolders: [] } });
});

test("le projet choisit son dossier de travail, puis revient à espace-agents", async ({ page }) => {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Travail");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await page.getByTitle("Réglages du projet").click();
  const projet = page.getByRole("dialog", { name: "Réglages du projet" });
  const travail = projet.locator(".workdir");
  await expect(travail).toHaveText("espace-agents, dans le dossier du projet");
  await projet.getByRole("button", { name: "Choisir un dossier de travail" }).click();
  const choix = projet.getByRole("group", { name: "Choisir le dossier de travail" });
  await choix.getByRole("button", { name: "Code" }).click();
  await choix.getByRole("button", { name: "Choisir ce dossier" }).click();
  await expect(travail).toHaveText(/\/Code$/);
  await projet.getByRole("button", { name: "Revenir à espace-agents" }).click();
  await expect(travail).toHaveText("espace-agents, dans le dossier du projet");
});
