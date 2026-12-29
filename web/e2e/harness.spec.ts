// Installer un harness et s'y connecter depuis les Réglages
// (docs/harness-serveur.md) : npm, node et les harness installés sont ceux de
// e2e/harnais. Rien ne sort du PC, aucun compte n'est vrai.

import { type Locator, type Page, expect, test } from "@playwright/test";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { entetes } from "./carte-code";
import { reglages } from "./rubriques";

const HOME = process.env.BINOME_E2E_HOME!;
const NPM = join(HOME, ".faux-npm");
const dire = (quoi: "lent" | "casse" | "accepte" | "colle") => writeFileSync(join(NPM, quoi), "");
const taire = (quoi: string) => rmSync(join(NPM, quoi), { force: true });

/** Comme avant : les autres tests comptent les harness du PC. */
async function nettoyer(page: Page) {
  for (const id of ["grok", "codex", "kilo"]) {
    await page.request.delete(`/api/harnesses/${id}/installation`, { headers: entetes });
    await page.request.delete(`/api/harnesses/${id}/connexion`, { headers: entetes });
  }
  // Un harness qui se ferme peut encore y écrire : on efface jusqu'à ce que rien n'y revienne.
  for (const d of [".faux-npm", ".npm-global", ".grok", ".codex", ".kilo"])
    await expect(() => rmSync(join(HOME, d), { recursive: true, force: true })).toPass({ timeout: 10_000 });
  const lus = async () => (await page.request.get("/api/harnesses", { headers: entetes })).json();
  await expect.poll(async () => (await lus()).scanning).toBe(false);
  await page.request.post("/api/harnesses/scan", { headers: entetes });
  await expect.poll(async () => (await lus()).harnesses.map((h: { id: string }) => h.id).filter((id: string) => ["grok", "codex", "kilo"].includes(id))).toEqual([]);
}

test.beforeEach(async ({ page }) => {
  mkdirSync(NPM, { recursive: true });
  await page.goto("/#token=e2e");
});
test.afterEach(({ page }) => nettoyer(page));

const rang = (f: Locator, id: string) => f.locator(`[data-installer="${id}"]`);
const fiche = (f: Locator, id: string) => f.locator(`[data-harness="${id}"]`);

/** La liste de ce qui s'installe, dépliée. */
async function ouvrir(page: Page): Promise<Locator> {
  const f = await reglages(page, "Agents et modèles");
  const liste = f.locator("details.installer");
  await expect(liste).toBeVisible();
  if ((await liste.getAttribute("open")) === null) await liste.locator("> summary").click();
  return f;
}

test("en installer plusieurs d'un coup, en annuler un, les autres se trouvent seuls", async ({ page }, info) => {
  const f = await reglages(page, "Agents et modèles");
  await expect(fiche(f, "opencode")).toBeVisible();
  // À côté de ceux qui sont là, une longue liste est repliée.
  await expect(rang(f, "grok")).toBeHidden();
  await f.locator("details.installer > summary").click();
  await expect(rang(f, "grok")).toContainText("xAI, npm, version 1.0.116");
  await expect(rang(f, "cursor")).toContainText("installeur de cursor.com, dernière version");
  await expect(rang(f, "gemini")).toContainText("Ne marche plus avec un compte Google personnel depuis le 18 juin 2026");
  dire("lent");
  const choisir = f.getByRole("button", { name: "Installer le choix" });
  await expect(choisir).toBeDisabled();
  for (const nom of ["Codex", "Kilo", "Grok Build"]) await f.getByRole("checkbox", { name: `Choisir ${nom}` }).check();
  await page.screenshot({ path: join(info.outputDir, "choix.png") });
  await f.getByRole("button", { name: "Installer les 3 choisis" }).click();
  await expect(rang(f, "codex")).toContainText("npm info reify @openai/codex dans ~/.npm-global");
  await expect(rang(f, "kilo")).toContainText("En attente");
  await page.screenshot({ path: join(info.outputDir, "installation.png") });
  await f.getByRole("button", { name: "Annuler l'installation de Kilo" }).click();
  await expect(rang(f, "kilo")).toContainText("Installation annulée");
  await expect(rang(f, "kilo").getByRole("button", { name: "Installer Kilo" })).toHaveText("Installer");

  // La page fermée, l'installation continue ; rouverte, elle se retrouve.
  await page.reload();
  const g = await ouvrir(page);
  await expect(rang(g, "codex").getByRole("button", { name: "Annuler" })).toBeVisible();
  taire("lent");
  await expect(fiche(g, "codex")).toContainText("Aucun compte connecté");
  await expect(fiche(g, "grok")).toContainText("Aucun compte connecté");
  await expect(rang(g, "grok")).toHaveCount(0);
  await expect(rang(g, "kilo")).toBeVisible();
});

test("un échec dit quoi faire, puis se reprend", async ({ page }, info) => {
  dire("casse");
  const f = await ouvrir(page);
  await rang(f, "grok").getByRole("button").click();
  await expect(rang(f, "grok")).toContainText("Le téléchargement a échoué.");
  await expect(rang(f, "grok")).toContainText("Vérifier que le serveur sort en HTTPS");
  await rang(f, "grok").getByText("Ce qu'a dit l'installeur").click();
  await expect(rang(f, "grok").locator("pre")).toContainText("ENOTFOUND");
  await page.screenshot({ path: join(info.outputDir, "echec.png") });
  taire("casse");
  await rang(f, "grok").getByRole("button", { name: "Installer Grok Build" }).click();
  await expect(fiche(f, "grok")).toContainText("Aucun compte connecté");
});

/** Installe par la route, et attend sa fiche. */
async function installe(page: Page, id: string): Promise<Locator> {
  await page.request.post(`/api/harnesses/${id}/installation`, { headers: entetes });
  const f = await reglages(page, "Agents et modèles");
  await expect(fiche(f, id)).toContainText("Aucun compte connecté");
  return f;
}

test("la connexion s'ouvre sur place, et l'état se met à jour seul", async ({ page }, info) => {
  let f = await installe(page, "codex");
  const c = () => fiche(f, "codex");
  await c().getByRole("button", { name: "Se connecter" }).click();
  await expect(c()).toContainText("Le terminal montre une adresse et un code.");
  await expect(c()).toContainText("réglages de sécurité de ChatGPT");
  await page.screenshot({ path: join(info.outputDir, "avant-connexion.png") });
  await c().getByRole("button", { name: "Annuler" }).click();
  await c().getByRole("button", { name: "Se connecter" }).click();
  await c().getByRole("button", { name: "Ouvrir la connexion" }).click();
  await expect(c().locator(".terminal-ou")).toHaveText("Connexion de Codex");
  const lien = c().getByRole("link", { name: "Ouvrir auth.exemple" });
  const adresse = `https://auth.exemple/activate?client_id=binome-essai&scope=profil%20modeles&state=${"a".repeat(10)}fin`;
  await expect(lien).toHaveAttribute("href", adresse);
  await expect(c().locator(".connexion-acces")).toContainText("WXYZ-1234");
  await page.screenshot({ path: join(info.outputDir, "connexion.png") });
  // Rechargée, la page la retrouve.
  await page.reload();
  f = await reglages(page, "Agents et modèles");
  await expect(c().locator(".connexion-acces")).toContainText("WXYZ-1234");
  dire("accepte");
  await expect(c()).toContainText("Compte connecté");
  await expect(c().locator(".connexion")).toHaveCount(0);
  await expect(c().getByRole("button", { name: "Changer de compte" })).toBeVisible();
  await page.screenshot({ path: join(info.outputDir, "connecte.png") });
});

test("un code faux se lit, et l'on recommence ou l'on ferme", async ({ page }) => {
  dire("colle");
  const f = await installe(page, "grok");
  const c = fiche(f, "grok");
  await c.getByRole("button", { name: "Se connecter" }).click();
  await c.getByRole("button", { name: "Ouvrir la connexion" }).click();
  await expect(c.locator(".xterm-rows")).toContainText("Paste the code here");
  await page.keyboard.type("faux");
  await page.keyboard.press("Enter");
  await expect(c).toContainText("aucun compte n'est connecté");
  await expect(c.locator(".xterm-rows")).toContainText("Invalid code.");
  await c.getByRole("button", { name: "Recommencer" }).click();
  await expect(c.locator(".terminal-ou")).toHaveText("Connexion de Grok Build");
  await expect(c.locator(".xterm-rows")).toContainText("Paste the code here");
  // Échap est au terminal, pas à la fenêtre.
  await page.keyboard.press("Escape");
  await expect(f).toBeVisible();
  await c.getByRole("button", { name: "Fermer ce terminal" }).click();
  await c.getByRole("button", { name: "Fermer et tout arrêter" }).click();
  await expect(c.locator(".connexion")).toHaveCount(0);
  await expect(c.getByRole("button", { name: "Se connecter" })).toBeVisible();
});

test("un appareil sans le droit lit pourquoi, et n'a pas de bouton", async ({ page }) => {
  await page.route("**/api/harnesses/catalogue", async (route) => {
    const r = await route.fetch();
    await route.fulfill({ response: r, json: { ...(await r.json()), refus: "Cela se fait seulement sur le PC." } });
  });
  const f = await reglages(page, "Agents et modèles");
  await expect(f.locator('[data-groupe="Installer un harness"]')).toContainText("Cela se fait seulement sur le PC.");
  await expect(fiche(f, "opencode")).toContainText("Aucun compte connecté");
  await expect(f.getByRole("button", { name: /^(Installer|Se connecter)/ })).toHaveCount(0);
});

test("l'accueil et la recherche y mènent", async ({ page }) => {
  await page.getByRole("button", { name: "Installer un harness…" }).click();
  const f = page.getByRole("dialog", { name: "Réglages", exact: true });
  await expect(f.locator('[data-groupe="Installer un harness"]')).toBeInViewport();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+K");
  await page.keyboard.type("installer un harness");
  await expect(page.getByRole("option", { name: /Installer un harness/ }).first()).toBeVisible();
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("tout tient dans l'écran, et l'adresse s'ouvre d'un doigt", async ({ page }, info) => {
    const tient = async () => expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    dire("lent");
    const f = await ouvrir(page);
    await rang(f, "codex").getByRole("button", { name: "Installer Codex" }).tap();
    await expect(rang(f, "codex")).toContainText("npm info reify");
    await rang(f, "codex").scrollIntoViewIfNeeded();
    await tient();
    await page.screenshot({ path: join(info.outputDir, "tel-installation.png") });
    taire("lent");
    const c = fiche(f, "codex");
    await c.getByRole("button", { name: "Se connecter" }).tap();
    await page.screenshot({ path: join(info.outputDir, "tel-avant.png") });
    await c.getByRole("button", { name: "Ouvrir la connexion" }).tap();
    const lien = c.getByRole("link", { name: "Ouvrir auth.exemple" });
    // Coupée au bord d'un écran étroit, l'adresse reste entière.
    await expect(lien).toHaveAttribute("href", /state=a{10}fin$/);
    expect((await lien.boundingBox())!.height).toBeGreaterThanOrEqual(40);
    await expect(c.getByRole("group", { name: "Touches du terminal" })).toBeVisible();
    await tient();
    await page.screenshot({ path: join(info.outputDir, "tel-connexion.png") });
    dire("accepte");
    await expect(c).toContainText("Compte connecté");
  });
});
