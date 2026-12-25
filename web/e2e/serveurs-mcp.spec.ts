import { expect, test } from "@playwright/test";

import { reglages as ouvrir, reglagesProjet } from "./rubriques";

// Serveurs MCP ajoutés par l'humain (voir docs/serveurs-mcp.md).

const entetes = { "x-binome-token": "e2e" };

test("on propose un serveur MCP, puis le projet en colle un et choisit ses agents", async ({ page }) => {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", {
    headers: entetes,
    data: { ...reglages, defaultHarness: "opencode", mcpServers: [] },
  });
  expect(res.ok()).toBeTruthy();
  await page.goto("/#token=e2e");

  // Réglages : une commande, refusée puis corrigée.
  await ouvrir(page, "Serveurs MCP");
  const section = page.locator("section.serveurs-mcp");
  await expect(section).toContainText("Aucun serveur ajouté.");
  await section.getByRole("button", { name: "Ajouter un serveur" }).click();
  await section.getByLabel("Nom").fill("binome");
  await section.getByLabel("Commande", { exact: true }).fill("uvx 'serveur cao'");
  await section.getByLabel("Variables").fill("CLE=${secret:CLE_CAO}");
  await section.getByLabel("Ports du PC").fill("9875");
  await expect(section.getByLabel("Donner à tous les agents")).not.toBeChecked();
  await section.getByRole("button", { name: "Enregistrer le serveur" }).click();
  await expect(section.getByRole("alert")).toContainText("choisis un autre nom");
  await section.getByLabel("Nom").fill("cao");
  await section.getByRole("button", { name: "Enregistrer le serveur" }).click();
  const cao = section.locator("[data-serveur=cao]");
  await expect(cao).toContainText("uvx 'serveur cao'");
  await expect(section.getByLabel("cao à tous les agents")).not.toBeChecked();
  await page.keyboard.press("Escape");

  // Le projet : hérité et non coché ; un second collé, donné d'office.
  await page.locator(".new-project input").fill("Atelier CAO");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await reglagesProjet(page, "Serveurs MCP");
  await expect(cao).toContainText("Hérité de l'application");
  const recoitCao = section.getByLabel("Assistant reçoit cao");
  await expect(recoitCao).not.toBeChecked();
  await section.getByRole("button", { name: "Coller une configuration" }).click();
  await section.getByRole("textbox", { name: "Configuration" }).fill('{ "mcpServers": { "web": { "url": "http://localhost:9876/mcp" } } }');
  await section.getByRole("button", { name: "Ajouter ces serveurs" }).click();
  await expect(section.locator("[data-serveur=web]")).toContainText("http://localhost:9876/mcp");
  await expect(section.getByLabel("Assistant reçoit web")).toBeChecked();
  await recoitCao.check();

  // Renommer garde la sélection.
  await section.getByRole("button", { name: "Modifier web" }).click();
  await expect(section.getByLabel("Adresse", { exact: true })).toHaveValue("http://localhost:9876/mcp");
  await section.getByLabel("Nom").fill("atelier");
  await section.getByRole("button", { name: "Enregistrer le serveur" }).click();
  await expect(section.getByLabel("Assistant reçoit atelier")).toBeChecked();
  await expect(recoitCao).toBeChecked();
  await page.keyboard.press("Escape");

  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const projet = projets.find((p: { name: string }) => p.name === "Atelier CAO");
  expect(projet.mcpServers.map((s: { name: string }) => s.name)).toEqual(["atelier"]);
  expect(projet.agents[0].mcp).toEqual(["cao", "atelier"]);
});
