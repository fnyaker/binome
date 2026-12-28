import { type Page, expect, test } from "@playwright/test";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { reglages } from "./rubriques";

// Saisie vocale (docs/voix.md) : micro simulé par Chromium (un la continu,
// voir playwright.config.ts), faux modèle servi en local, faux moteur qui
// répond toujours la même phrase.

const PHRASE = "bonjour depuis le micro";
const entetes = { "x-binome-token": "e2e" };
const champ = (p: Page) => p.locator('textarea[aria-label="Message"]');

async function regler(page: Page, patch: Record<string, unknown>) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, ...patch } });
  expect(res.ok()).toBeTruthy();
}

// Les modèles vont dans un dossier à part : le dossier personnel simulé reste
// celui qu'attend e2e/dossiers.spec.ts. Chaque test part sans modèle.
test.beforeEach(async ({ page }) => {
  const modelsDir = mkdtempSync(join(tmpdir(), "binome-e2e-modeles-"));
  await regler(page, { voiceEngine: "binome", voiceAutoSend: false, voiceShortcut: "Ctrl+Space", modelsDir });
});
test.afterEach(async ({ page }) => {
  await regler(page, { voiceAutoSend: false, modelsDir: null });
});

/** Le faux harness par défaut, puis un projet. */
async function projet(page: Page, nom: string) {
  await regler(page, { defaultHarness: "opencode" });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeAttached();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}

test("sans modèle, le micro propose d'en installer un, puis la dictée écrit dans le champ sans envoyer", async ({ page }) => {
  await projet(page, "Dictée");
  await page.getByRole("button", { name: "Dicter" }).click();

  // Aucun modèle : la proposition, avec le faux modèle du catalogue.
  const proposition = page.getByRole("dialog", { name: "Installer un modèle de transcription" });
  await expect(proposition).toContainText("Faux modèle");
  await expect(proposition).toContainText("à installer");
  await proposition.getByRole("button", { name: "Installer Faux modèle" }).click();
  await expect(proposition).toBeHidden();
  await expect(page.locator(".micro-note")).toHaveText("Modèle installé : tu peux dicter.");

  // Au bouton : enregistre, puis transcrit.
  await champ(page).fill("Note :");
  await page.getByRole("button", { name: "Dicter" }).click();
  const stop = page.getByRole("button", { name: "Arrêter la dictée" });
  await expect(stop).toHaveAttribute("aria-pressed", "true");
  await page.waitForTimeout(1200);
  await stop.click();
  await expect(champ(page)).toHaveValue(`Note : ${PHRASE}`);
  await expect(page.getByRole("button", { name: "Dicter" })).toBeEnabled();
  // Le texte attend dans le champ : rien n'est parti.
  await expect(page.locator("article.chat-message")).toHaveCount(0);

  // À la touche maintenue : la dictée suit le texte déjà là.
  await champ(page).focus();
  await page.keyboard.down("Control");
  await page.keyboard.down("Space");
  await expect(page.getByRole("button", { name: "Arrêter la dictée" })).toBeVisible();
  // Assez long pour qu'il reste du son si le micro simulé cale un moment :
  // d'un quart de seconde reçu, le moteur dit n'avoir rien entendu.
  await page.waitForTimeout(2500);
  await page.keyboard.up("Space");
  await page.keyboard.up("Control");
  await expect(champ(page)).toHaveValue(`Note : ${PHRASE} ${PHRASE}`);
  await expect(page.locator("article.chat-message")).toHaveCount(0);
});

const installer = async (page: Page) => {
  await page.request.post("/api/voix/modeles/faux", { headers: entetes });
  await expect
    .poll(async () => (await (await page.request.get("/api/voix", { headers: entetes })).json()).models[0].state)
    .toBe("installed");
};
const dicter = async (page: Page) => {
  await page.getByRole("button", { name: "Dicter" }).click();
  await expect(page.locator(".micro-etat")).toContainText("J'écoute.");
  await page.waitForTimeout(1200);
  await page.getByRole("button", { name: "Arrêter la dictée" }).click();
};

test("réseau coupé : la dictée est gardée sur l'appareil, et part une seule fois au retour", async ({ page }) => {
  await installer(page);
  await projet(page, "Coupure");
  const route = "**/api/voix/transcrire*";
  await page.route(route, (r) => r.abort());
  await dicter(page);
  const attente = page.locator(".micro-attente");
  await expect(attente).toContainText("1 dictée gardée sur cet appareil : elle part dès que le PC répond.");
  await dicter(page);
  await expect(attente).toContainText("2 dictées gardées");
  await expect(champ(page)).toHaveValue("");

  // La page rechargée, elles sont toujours là, et partent.
  // Le réseau revient pendant un essai qui échoue : on n'attend pas le suivant.
  await page.unroute(route);
  let lacher = () => {};
  const tenu = new Promise<void>((f) => (lacher = f));
  await page.route(route, async (r) => {
    await tenu;
    await r.abort();
  }, { times: 1 });
  const essai = page.waitForRequest(route);
  await page.reload();
  await essai;
  await page.evaluate(() => window.dispatchEvent(new Event("online")));
  lacher();
  await expect(champ(page)).toHaveValue(`${PHRASE} ${PHRASE}`, { timeout: 3500 });
  await expect(attente).toHaveCount(0);
  await page.waitForTimeout(6000);
  await expect(champ(page)).toHaveValue(`${PHRASE} ${PHRASE}`);

  // Ou on y renonce.
  await page.route(route, (r) => r.abort());
  await dicter(page);
  await attente.getByRole("button", { name: "Jeter" }).click();
  await expect(attente).toHaveCount(0);
});

test("annuler une dictée, refuser le micro, ne rien dire : chaque cas a sa suite", async ({ page, context }) => {
  await installer(page);
  await projet(page, "Micro absent");
  let envois = 0;
  page.on("request", (r) => (envois += Number(r.url().includes("/transcrire"))));
  await page.getByRole("button", { name: "Dicter" }).click();
  await expect(page.locator(".micro-etat")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".micro-etat")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Dicter" })).toBeVisible();
  expect(envois).toBe(0);

  await page.route("**/api/voix/transcrire*", (r) =>
    r.fulfill({ json: { text: "", heard: false, language: "fr", duration: 1, elapsedMs: 1, model: "faux" } }),
  );
  await dicter(page);
  await expect(page.locator(".micro-note")).toContainText("Rien entendu. Vérifie que le bon micro est choisi");

  await context.clearPermissions();
  await page.evaluate(() => {
    navigator.mediaDevices.getUserMedia = () => Promise.reject(new DOMException("Permission denied", "NotAllowedError"));
  });
  await page.getByRole("button", { name: "Dicter" }).click();
  await expect(page.locator(".micro-note")).toContainText("autorise-le pour cette page");
  await page.locator("button.converser").click();
  await expect(page.locator(".micro-note").last()).toContainText("autorise-le pour cette page");
  await expect(page.getByRole("button", { name: "Dicter" })).toBeEnabled();
});

test("un téléchargement qui échoue se dit et se reprend", async ({ page }) => {
  await projet(page, "Reprise");
  const st = await (await page.request.get("/api/voix", { headers: entetes })).json();
  st.models[0] = { ...st.models[0], state: "error", received: 150_000, message: "connexion coupée" };
  await page.route("**/api/voix?projet=*", (r) => r.fulfill({ json: st }));
  await page.reload();
  await page.getByRole("button", { name: "Dicter" }).click();
  const manque = page.getByRole("dialog", { name: "Installer un modèle de transcription" });
  await expect(manque).toContainText("erreur : connexion coupée");
  await page.unroute("**/api/voix?projet=*");
  await manque.getByRole("button", { name: "Installer Faux modèle" }).click();
  await expect(page.locator(".micro-note")).toHaveText("Modèle installé : tu peux dicter.");
});

test.describe("au pouce", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("maintenir le gros bouton dicte, relâcher l'arrête", async ({ page }) => {
    await installer(page);
    await projet(page, "Pouce");
    const bouton = page.getByRole("button", { name: "Dicter" });
    await expect(bouton).toBeVisible();
    const b = (await bouton.boundingBox())!;
    expect(b.height).toBeGreaterThanOrEqual(56);
    expect(b.width).toBeGreaterThan(110);
    const cdp = await page.context().newCDPSession(page);
    const point = { x: b.x + b.width / 2, y: b.y + b.height / 2, id: 0 };
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [point] });
    await expect(page.locator(".micro-etat")).toContainText("J'écoute.");
    await page.waitForTimeout(1200);
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await expect(champ(page)).toHaveValue(PHRASE);
    await expect(page.locator(".micro-etat")).toHaveCount(0);
  });
});

test("fil replié, la touche le rouvre et dicte", async ({ page }) => {
  await installer(page);
  await projet(page, "Repli");
  await expect(page.getByRole("button", { name: "Dicter" })).toBeEnabled();
  // Relire l'état prend du temps : la touche n'attend pas.
  await page.route("**/api/voix?*", async (r) => {
    await new Promise((f) => setTimeout(f, 800));
    await r.continue().catch(() => {});
  });
  await page.getByRole("button", { name: "Replier la conversation" }).click();
  await expect(champ(page)).toHaveCount(0);
  await page.keyboard.down("Control");
  await page.keyboard.down("Space");
  await expect(page.locator(".micro-etat")).toContainText("J'écoute.");
  await page.waitForTimeout(1200);
  await page.keyboard.up("Space");
  await page.keyboard.up("Control");
  await expect(champ(page)).toHaveValue(PHRASE);
  // Replié puis rouvert au bouton, rien ne s'enregistre tout seul.
  await page.getByRole("button", { name: "Replier la conversation" }).click();
  await page.getByRole("button", { name: "Ouvrir la conversation" }).click();
  await expect(page.getByRole("button", { name: "Dicter" })).toBeEnabled();
  await page.waitForTimeout(300);
  await expect(page.locator(".micro-etat")).toHaveCount(0);
});

test("un réglage refusé le dit sur sa ligne, et reprend sa valeur", async ({ page }) => {
  await page.goto("/#token=e2e");
  const fenetre = await reglages(page, "Voix");
  const dossier = fenetre.getByLabel("Dossier des modèles");
  const avant = await dossier.inputValue();
  await dossier.fill("pas/absolu");
  await dossier.press("Tab");
  await expect(fenetre.locator('[data-reglage="Dossier des modèles"]').getByRole("alert")).toContainText("doit être un chemin absolu");
  await expect(dossier).toHaveValue(avant);
});

test("les Réglages listent les modèles et règlent la voix", async ({ page }) => {
  await page.goto("/#token=e2e");
  const voix = (await reglages(page, "Voix")).locator("section.voix");
  await expect(voix.locator('.modele[data-id="faux"]')).toContainText("à installer");
  await voix.getByRole("button", { name: "Installer Faux modèle" }).click();
  await expect(voix.locator('.modele[data-id="faux"]')).toContainText("installé");
  await voix.getByLabel("Voix : envoi automatique").check();
  await expect
    .poll(async () => (await (await page.request.get("/api/settings", { headers: entetes })).json()).voiceAutoSend)
    .toBe(true);
  await voix.getByRole("button", { name: "Supprimer Faux modèle" }).click();
  await expect(voix.locator('.modele[data-id="faux"]')).toContainText("à installer");
});
