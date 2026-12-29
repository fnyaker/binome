import { expect, test } from "@playwright/test";
import { createHash } from "node:crypto";
import { type Server, createServer } from "node:http";
import type { AddressInfo } from "node:net";

import { reglages, reglagesProjet } from "./rubriques";

// Relier un service par sa propre page (docs/services-relies.md) : un faux
// service, avec sa page d'accord, sur cette machine. Jamais un vrai compte.

const entetes = { "x-binome-token": "e2e" };
let serveur: Server;
let base: string;
let defi = "";
let revoque: string | null = null;

test.beforeAll(async () => {
  serveur = createServer(async (q, r) => {
    const u = new URL(q.url!, base);
    let corps = "";
    for await (const c of q) corps += c;
    const json = (v: unknown, code = 200, plus = {}) => {
      r.writeHead(code, { "content-type": "application/json", ...plus });
      r.end(JSON.stringify(v));
    };
    switch (u.pathname) {
      case "/mcp": {
        const { id, method } = JSON.parse(corps);
        if (!q.headers.authorization) return json({}, 401, { "www-authenticate": `Bearer resource_metadata="${base}/fiche"` });
        if (id === undefined) return r.writeHead(202).end();
        const outils = [
          { name: "chercher", description: "Cherche une tâche", annotations: { readOnlyHint: true } },
          { name: "effacer", description: "Efface une tâche" },
        ];
        return json({ jsonrpc: "2.0", id, result: method === "initialize" ? { protocolVersion: "2025-11-25", capabilities: {} } : { tools: outils } });
      }
      case "/fiche":
        return json({ resource: `${base}/mcp`, authorization_servers: [base] });
      case "/.well-known/oauth-authorization-server":
        return json({
          issuer: base,
          authorization_endpoint: `${base}/accord`,
          token_endpoint: `${base}/jetons`,
          registration_endpoint: `${base}/enregistrer`,
          revocation_endpoint: `${base}/revoquer`,
          code_challenge_methods_supported: ["S256"],
        });
      case "/enregistrer":
        return json({ client_id: "binome-e2e" }, 201);
      case "/accord": {
        defi = u.searchParams.get("code_challenge")!;
        const retour = `${u.searchParams.get("redirect_uri")}?code=oui&state=${u.searchParams.get("state")}`;
        r.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        return r.end(`<h1>Suivi</h1><a href="${retour.replace("&", "&amp;")}">Autoriser Binome</a>`);
      }
      case "/jetons": {
        const verificateur = new URLSearchParams(corps).get("code_verifier") ?? "";
        const bon = createHash("sha256").update(verificateur).digest("base64url") === defi;
        return bon ? json({ access_token: "acces-e2e", expires_in: 3600, workspace_name: "Atelier d'Ada" }) : json({ error: "invalid_grant" }, 400);
      }
      case "/revoquer":
        revoque = new URLSearchParams(corps).get("token");
        return json({});
    }
    json({}, 404);
  });
  await new Promise<void>((ok) => serveur.listen(0, "127.0.0.1", ok));
  base = `http://127.0.0.1:${(serveur.address() as AddressInfo).port}`;
});
test.afterAll(() => void serveur.close());

test("un service se relie sur sa page, se donne à un agent, puis se délie", async ({ page, context }, info) => {
  await page.request.delete("/api/services/suivi", { headers: entetes });
  const avant = await (await page.request.get("/api/settings", { headers: entetes })).json();
  expect((await page.request.put("/api/settings", { headers: entetes, data: { ...avant, defaultHarness: "opencode" } })).ok()).toBeTruthy();
  await page.goto("/#token=e2e");
  const section = (await reglages(page, "Services reliés")).locator("section.services");
  await expect(section.locator("[data-service=google]")).toContainText("Ton mail, ton agenda et tes fichiers.");

  await section.getByRole("button", { name: "Relier un autre service" }).click();
  const formulaire = section.getByRole("form", { name: "Relier un autre service" });
  await formulaire.getByRole("button", { name: "Continuer" }).click();
  await expect(formulaire.getByRole("alert")).toHaveText("Donne un nom et l'adresse du service.");
  await formulaire.getByLabel("Nom").fill("Suivi");
  await formulaire.getByLabel("Adresse", { exact: true }).fill(`${base}/rien`);
  // Une adresse qui ne va pas : l'onglet se referme et la raison se lit.
  await formulaire.getByRole("button", { name: "Continuer" }).click();
  await expect(formulaire.getByRole("alert")).toContainText("vérifie son chemin");
  await expect.poll(() => context.pages().length).toBe(1);

  await formulaire.getByLabel("Adresse", { exact: true }).fill(`${base}/mcp`);
  await expect(formulaire.getByLabel("Laisser les agents y écrire")).not.toBeChecked();
  await expect(formulaire.getByLabel("Donner à tous les agents")).not.toBeChecked();
  const attente = context.waitForEvent("page");
  await formulaire.getByRole("button", { name: "Continuer" }).click();
  const onglet = await attente;
  await onglet.waitForURL(`${base}/accord?**`);
  const suivi = section.locator("[data-service=suivi]");
  await expect(suivi).toContainText("En attente de ton accord");
  await expect(suivi.getByRole("link", { name: "Ouvrir la page de suivi" })).toHaveAttribute("href", onglet.url());
  await page.screenshot({ path: info.outputPath("attente.png") });
  await onglet.getByRole("link", { name: "Autoriser Binome" }).click();
  await expect(onglet.getByRole("heading")).toHaveText("suivi est relié");
  await onglet.close();

  // L'écran suit tout seul.
  await expect(section.getByRole("status")).toHaveText("suivi est relié.");
  await expect(suivi).toContainText("Atelier d'Ada, lecture seule, aux agents choisis");
  await page.screenshot({ path: info.outputPath("relie.png") });

  // Dans « Serveurs MCP » : il s'essaie, sans se modifier.
  const fenetre = page.getByRole("dialog", { name: "Réglages", exact: true });
  await fenetre.getByRole("tab", { name: "Serveurs MCP" }).click();
  const ligne = page.locator("section.serveurs-mcp [data-serveur=suivi]");
  await expect(ligne).toContainText("Service relié, lecture seule");
  await expect(ligne.getByRole("button", { name: "Retirer suivi" })).toHaveCount(0);
  await ligne.getByRole("button", { name: "Essayer suivi" }).click();
  await expect(ligne.locator(".essai-mcp li")).toHaveText(["chercher Cherche une tâche"]);
  await page.keyboard.press("Escape");

  await page.locator(".new-project input").fill("Projet relié");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await reglagesProjet(page, "Serveurs MCP");
  const recoit = page.getByLabel("Assistant reçoit suivi");
  await expect(recoit).not.toBeChecked();
  await recoit.check();
  await expect(page.getByRole("dialog", { name: "Réglages du projet" }).getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");

  await reglages(page, "Services reliés");
  await suivi.getByRole("button", { name: "Délier suivi" }).click();
  await suivi.getByRole("button", { name: "Délier pour de bon" }).click();
  await expect(section.getByRole("status")).toHaveText("suivi n'est plus relié.");
  await expect(suivi).toHaveCount(0);
  await expect.poll(() => revoque).toBe("acces-e2e");
});

test("Google guide jusqu'à son identifiant, et l'attente s'annule, au téléphone aussi", async ({ page }, info) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const etat = { attend: false, aColler: true };
  const google = () => ({
    id: "google",
    nom: "Google",
    livre: true,
    parties: ["Mail", "Agenda", "Drive"].map((nom) => ({ id: nom.toLowerCase(), nom, reliee: false })),
    relie: false,
    aRelier: false,
    compte: null,
    ecriture: false,
    tous: false,
    client: false,
    attend: etat.attend,
    erreur: null as string | null,
  });
  let service: Omit<ReturnType<typeof google>, "compte"> & { compte: string | null } = google();
  const rendre = () => ({
    json: {
      services: [service],
      aColler: etat.aColler,
      retour: "http://127.0.0.1:7070/api/services/retour",
      google: { page: "https://console.cloud.google.com/auth", retour: "https://pc.exemple.ts.net/api/services/retour" },
    },
  });
  await page.route("**/api/services", (r) => r.fulfill(rendre()));
  let demande: Record<string, unknown> = {};
  await page.route("**/api/services/google/relier", (r) => {
    const relier = r.request().method() === "POST";
    if (relier) demande = r.request().postDataJSON();
    etat.attend = relier;
    service = google();
    return r.fulfill(relier ? { json: { page: `${base}/rien` } } : rendre());
  });
  const collees: string[] = [];
  await page.route("**/api/services/coller", (r) => {
    collees.push(r.request().postDataJSON().adresse);
    if (collees.length === 1) return r.fulfill({ status: 400, body: "Ce n'est pas l'adresse de la page de retour" });
    etat.attend = false;
    service = { ...google(), relie: true, compte: "ada@exemple.fr", client: true };
    return r.fulfill(rendre());
  });
  await page.goto("/#token=e2e");
  const section = (await reglages(page, "Services reliés")).locator("section.services");
  await section.getByRole("button", { name: "Relier Google" }).click();
  const formulaire = section.getByRole("form", { name: "Relier Google" });
  await expect(formulaire.getByRole("link", { name: "Ouvre la page de Google" })).toHaveAttribute("href", "https://console.cloud.google.com/auth");
  await expect(formulaire.locator("code")).toHaveText("https://pc.exemple.ts.net/api/services/retour");
  await formulaire.getByRole("button", { name: "Continuer chez Google" }).click();
  await expect(formulaire.getByRole("alert")).toContainText("identifiant");
  await formulaire.getByLabel("Drive").uncheck();
  await formulaire.getByLabel("Identifiant").fill("moi.apps");
  await formulaire.getByLabel("Secret").fill("secret-e2e");
  await page.screenshot({ path: info.outputPath("google.png"), fullPage: true });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false);
  await formulaire.getByRole("button", { name: "Continuer chez Google" }).click();
  await expect(section.getByRole("button", { name: "Annuler" })).toBeVisible();
  expect(demande).toEqual({ parties: ["mail", "agenda"], ecriture: false, tous: false, client: { id: "moi.apps", secret: "secret-e2e" } });
  await section.getByRole("button", { name: "Annuler" }).click();
  await expect(section.getByRole("button", { name: "Relier Google" })).toBeVisible();

  // Le navigateur n'est pas sur la machine de Binome : l'adresse se colle.
  await section.getByRole("button", { name: "Relier Google" }).click();
  await formulaire.getByLabel("Identifiant").fill("moi.apps");
  await formulaire.getByLabel("Secret").fill("secret-e2e");
  await formulaire.getByRole("button", { name: "Continuer chez Google" }).click();
  const champ = section.getByLabel("Après ton accord");
  await champ.fill("n'importe quoi");
  await section.getByRole("button", { name: "Terminer" }).click();
  await expect(section.getByRole("alert")).toContainText("Ce n'est pas l'adresse");
  await page.screenshot({ path: info.outputPath("coller.png") });
  await champ.fill("http://127.0.0.1:7070/api/services/retour?code=a");
  await section.getByRole("button", { name: "Terminer" }).click();
  await expect(section.getByRole("status")).toHaveText("Google est relié.");
  await expect(section).toContainText("ada@exemple.fr");
  expect(collees[1]).toContain("code=a");
});
