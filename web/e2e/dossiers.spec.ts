import { expect, test } from "@playwright/test";

import { reglages as ouvrir, reglagesProjet, rubrique } from "./rubriques";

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
  const dialog = await ouvrir(page, "Dossiers et sauvegardes");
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
  await ouvrir(page, "Dossiers et sauvegardes");
  await expect(dossiers.getByLabel("Nom du dossier Docs")).toHaveValue("Docs");
  await expect(dossiers.getByLabel("Docs en écriture")).toBeChecked();
  await expect(dossiers.locator("[data-dossier='Docs'] .chemin")).toHaveText(/\/Documents$/);
  await page.keyboard.press("Escape");

  // Un projet hérite de Docs et ajoute Code ; l'agent n'en voit qu'un.
  await page.locator(".new-project input").fill("Dossiers");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projet = await reglagesProjet(page, "Dossiers");
  const siens = projet.locator("section.folders");
  await expect(siens.locator("[data-dossier='Docs']")).toContainText("Hérité de l'application");
  await siens.getByRole("button", { name: "Ajouter un dossier" }).click();
  const choix = siens.getByRole("group", { name: "Choisir un dossier à partager" });
  await choix.getByRole("button", { name: "Code" }).click();
  await choix.getByRole("button", { name: "Choisir ce dossier" }).click();
  await expect(siens.getByLabel("Nom du dossier Code")).toHaveValue("Code");
  await expect(siens.getByLabel("Code en écriture")).not.toBeChecked();

  await rubrique(projet, "Agents");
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

test("un changement fait pendant que les réglages se relisent n'est pas perdu", async ({ page }) => {
  const entetes = { "x-binome-token": "e2e" };
  await page.goto("/#token=e2e");
  const dialog = await ouvrir(page, "Dossiers et sauvegardes");
  const dossiers = dialog.locator("section.folders");
  await expect(dossiers).toContainText("Aucun dossier partagé.");
  // La relecture qui suit l'ajout, puis le renommage, traînent en route.
  const barriere = () => {
    let ouvrir = () => {};
    const passage = new Promise<void>((ok) => (ouvrir = ok));
    return { ouvrir, passage };
  };
  const lecture = barriere();
  const ecriture = barriere();
  const relectures: Promise<void>[] = [];
  let ecritures = 0;
  await page.route("**/api/settings", async (route) => {
    if (route.request().method() === "GET") {
      const response = await route.fetch();
      const suite = lecture.passage.then(() => route.fulfill({ response }));
      relectures.push(suite);
      return suite;
    }
    if (++ecritures > 1) await ecriture.passage;
    await route.continue();
  });
  await dossiers.getByRole("button", { name: "Ajouter un dossier" }).click();
  const selecteur = dossiers.getByRole("group", { name: "Choisir un dossier à partager" });
  await selecteur.getByRole("button", { name: "Documents" }).click();
  await selecteur.getByRole("button", { name: "Choisir ce dossier" }).click();
  await expect.poll(() => relectures.length).toBe(1);
  const nom = dossiers.getByLabel("Nom du dossier Documents");
  await nom.fill("Docs");
  await nom.blur();
  await expect(dossiers.getByLabel("Docs en écriture")).toBeVisible();
  // L'état d'avant le renommage arrive : il ne le remplace pas.
  lecture.ouvrir();
  await relectures[0];
  await page.evaluate(() => new Promise((ok) => setTimeout(ok, 200)));
  await dossiers.locator("[data-dossier] input[type=checkbox]").check();
  ecriture.ouvrir();
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await expect
    .poll(async () => {
      const s = await (await page.request.get("/api/settings", { headers: entetes })).json();
      return s.extraFolders.map((f: { name: string; write: boolean }) => [f.name, f.write]);
    })
    .toEqual([["Docs", true]]);

  // Les autres tests n'ont pas de dossier partagé.
  const apres = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...apres, extraFolders: [] } });
});

test("le projet choisit son dossier de travail, puis revient à espace-agents", async ({ page }) => {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Travail");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projet = await reglagesProjet(page, "Dossiers");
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

test("le nom tapé pendant que l'ajout s'enregistre encore n'est pas perdu", async ({ page }) => {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, extraFolders: [] } });
  await page.goto("/#token=e2e");
  const dialog = await ouvrir(page, "Dossiers et sauvegardes");
  const dossiers = dialog.locator("section.folders");
  // Le moteur relit les réglages après les avoir écrits : sa réponse tarde.
  let lacher!: () => void;
  const retenue = new Promise<void>((ok) => (lacher = ok));
  await page.route("**/api/settings", async (route) => {
    if (route.request().method() === "GET") await retenue;
    await route.continue();
  });
  await dossiers.getByRole("button", { name: "Ajouter un dossier" }).click();
  const selecteur = dossiers.getByRole("group", { name: "Choisir un dossier à partager" });
  await selecteur.getByRole("button", { name: "Documents" }).click();
  const relu = page.waitForResponse((r) => r.url().endsWith("/api/settings") && r.request().method() === "GET");
  await selecteur.getByRole("button", { name: "Choisir ce dossier" }).click();
  const nom = dossiers.getByLabel("Nom du dossier Documents");
  await nom.fill("Docs");
  lacher();
  await (await relu).finished();
  await expect(nom).toHaveValue("Docs");
  await expect(nom).toBeFocused();
  await nom.blur();
  await expect(dossiers.getByLabel("Nom du dossier Docs")).toHaveValue("Docs");
});
