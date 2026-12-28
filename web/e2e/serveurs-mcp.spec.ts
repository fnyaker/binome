import { expect, test } from "@playwright/test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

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
  await expect(page.getByRole("dialog", { name: "Réglages du projet" }).getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");

  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const projet = projets.find((p: { name: string }) => p.name === "Atelier CAO");
  expect(projet.mcpServers.map((s: { name: string }) => s.name)).toEqual(["atelier"]);
  expect(projet.agents[0].mcp).toEqual(["cao", "atelier"]);
});

test("un enregistrement lent ne referme pas le formulaire ouvert entre-temps", async ({ page }) => {
  const serveurs = ["a", "b"].map((name) => ({ name, kind: "http", url: `http://localhost/${name}`, everyone: false }));
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, mcpServers: serveurs } });
  expect(res.ok()).toBeTruthy();
  await page.goto("/#token=e2e");
  await ouvrir(page, "Serveurs MCP");
  const section = page.locator("section.serveurs-mcp");
  const formulaire = section.getByRole("form", { name: "Serveur MCP" });

  // Le moteur ne répond que quand le test le dit.
  let repondre = () => {};
  const retenir = () => {
    const feu = new Promise<void>((ok) => (repondre = ok));
    return page.route("**/api/settings", async (route) => {
      if (route.request().method() === "PUT") await feu;
      await route.continue();
    });
  };
  const enregistre = () => page.waitForResponse((r) => r.url().endsWith("/api/settings") && r.request().method() === "PUT");

  // Une case cochée pendant qu'on modifie un serveur.
  await section.getByRole("button", { name: "Modifier a" }).click();
  await section.getByLabel("Nom").fill("commence");
  let reponse = enregistre();
  await section.getByLabel("b à tous les agents").check();
  await reponse;
  await expect(section.getByLabel("b à tous les agents")).toBeChecked();
  await expect(section.getByLabel("Nom")).toHaveValue("commence");

  // Un enregistrement lent, et un autre formulaire ouvert avant sa réponse.
  await section.getByRole("button", { name: "Annuler" }).click();
  await section.getByRole("button", { name: "Modifier a" }).click();
  await retenir();
  reponse = enregistre();
  await section.getByRole("button", { name: "Enregistrer le serveur" }).click();
  await section.getByRole("button", { name: "Modifier b" }).click();
  await section.getByLabel("Nom").fill("suite");
  repondre();
  await (await reponse).finished();
  await page.unroute("**/api/settings");
  // Le temps que la page traite la réponse : c'est là qu'il se refermait.
  await page.evaluate(() => new Promise((ok) => setTimeout(ok, 300)));
  await expect(section.getByLabel("Nom")).toHaveValue("suite");

  // Sans rien d'autre d'ouvert, il se referme ; retirer le serveur aussi.
  await section.getByRole("button", { name: "Enregistrer le serveur" }).click();
  await expect(formulaire).toBeHidden();
  await section.getByRole("button", { name: "Modifier suite" }).click();
  await section.getByRole("button", { name: "Retirer suite" }).click();
  await section.getByRole("button", { name: "Retirer pour de bon" }).click();
  await expect(formulaire).toBeHidden();
  await expect(section.locator("[data-serveur=suite]")).toBeHidden();
});

test("essayer un serveur montre ses outils, ou pourquoi il ne marche pas", async ({ page }) => {
  // Un petit serveur MCP : une ligne JSON par message.
  const script = join(mkdtempSync(join(tmpdir(), "binome-e2e-mcp-")), "serveur.js");
  writeFileSync(
    script,
    `require("readline").createInterface({ input: process.stdin }).on("line", (l) => {
      const { id, method } = JSON.parse(l);
      const result = method === "initialize"
        ? { protocolVersion: "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "essai", version: "1" } }
        : { tools: [{ name: "percer", description: "Perce la pièce", inputSchema: { type: "object" } }] };
      if (id !== undefined) console.log(JSON.stringify({ jsonrpc: "2.0", id, result }));
    });`,
  );
  await page.goto("/#token=e2e");
  const section = (await ouvrir(page, "Serveurs MCP")).locator("section.serveurs-mcp");
  await section.getByRole("button", { name: "Ajouter un serveur" }).click();
  const commande = section.getByLabel("Commande", { exact: true });
  await section.getByLabel("Nom").fill("perceuse");
  await commande.fill("binome-commande-absente");
  await section.getByRole("button", { name: "Essayer la connexion" }).click();
  await expect(section.getByRole("alert")).toContainText("« binome-commande-absente » n'est pas installé sur ce PC.");
  await commande.fill(`${process.execPath} ${script}`);
  await section.getByRole("button", { name: "Essayer la connexion" }).click();
  await expect(section.locator(".essai-mcp")).toContainText("Ça marche : 1 outil.");
  await expect(section.locator(".essai-mcp li")).toHaveText("percer Perce la pièce");
  await section.getByRole("button", { name: "Enregistrer le serveur" }).click();

  // Enregistré, il s'essaie depuis sa ligne ; le retirer demande deux fois.
  await section.getByRole("button", { name: "Essayer perceuse" }).click();
  await expect(section.locator(".essai-mcp")).toContainText("Ça marche");
  await section.getByRole("button", { name: "Retirer perceuse" }).click();
  await expect(section.locator("[data-serveur=perceuse]")).toBeVisible();
  await section.getByRole("button", { name: "Retirer pour de bon" }).click();
  await expect(section.locator("[data-serveur=perceuse]")).toHaveCount(0);
});
