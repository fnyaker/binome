import { type Page, expect, test } from "@playwright/test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { options, son } from "./navigateur";
import { reglages } from "./rubriques";

// La conversation vocale continue (docs/conversation-vocale.md) : le micro
// simulé lit en boucle une phrase puis un silence ; le faux moteur transcrit
// toujours les mêmes mots.

const MICRO = join(mkdtempSync(join(tmpdir(), "binome-e2e-conversation-")), "micro.wav");
writeFileSync(MICRO, son(48_000, [[1, false], [1.2, true], [4, false]]));
test.use({ launchOptions: { executablePath: process.env.PW_CHROMIUM || undefined, args: options(MICRO) } });

const PHRASE = "bonjour depuis le micro";
/** Le micro simulé peut avoir commencé sa phrase avant qu'on l'écoute : elle
 * revient au tour suivant du son (6,2 s), puis se transcrit. */
const DEUX_TOURS = { timeout: 15_000 };
const entetes = { "x-binome-token": "e2e" };

async function regler(page: Page, patch: Record<string, unknown>) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, ...patch } });
  expect(res.ok()).toBeTruthy();
}

async function projet(page: Page, nom: string) {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}

test.beforeEach(async ({ page }) => {
  await regler(page, {
    voiceEngine: "binome",
    defaultHarness: "opencode",
    modelsDir: mkdtempSync(join(tmpdir(), "binome-e2e-modeles-")),
  });
});
test.afterEach(async ({ page }) => regler(page, { modelsDir: null }));

async function installer(page: Page) {
  await page.request.post("/api/voix/modeles/faux", { headers: entetes });
  await expect
    .poll(async () => (await (await page.request.get("/api/voix", { headers: entetes })).json()).models[0].state)
    .toBe("installed");
}

test("parler suffit : la demande part seule, l'agent répond, le délai se lit", async ({ page }) => {
  await projet(page, "Conversation");
  const bouton = page.locator("button.converser");
  // Sans modèle, elle en propose un, installé en un clic.
  await bouton.click();
  const manque = page.getByRole("dialog", { name: "Installer un modèle de transcription" });
  await expect(manque).toContainText("Pour converser, il manque un modèle");
  await manque.getByRole("button", { name: "Installer Faux modèle" }).click();
  await expect(page.locator(".micro-note")).toHaveText("Modèle installé : tu peux converser.");

  await bouton.click();
  await expect(bouton).toHaveAttribute("aria-pressed", "true");
  // Le micro est pris : la dictée attend.
  await expect(page.getByRole("button", { name: "Dicter" })).toBeDisabled();
  const conversation = page.getByRole("region", { name: "Conversation vocale" });
  await expect(conversation.locator(".conversation-texte")).toHaveText(PHRASE, DEUX_TOURS);
  const demande = page.locator('article.chat-message[data-author-kind="human"]').first();
  await expect(demande).toContainText(PHRASE);
  await expect(demande).toContainText("Dit à voix haute");
  await expect(page.locator('article.chat-message[data-author-kind="agent"]').first()).toBeVisible();
  await expect(conversation.locator(".conversation-mesure")).toContainText(/Premier mot \d+,\d s après ta phrase/);
  // Fermer le micro : plus rien ne part.
  await bouton.click();
  await expect(conversation).toBeHidden();
  await expect(bouton).toHaveAttribute("aria-pressed", "false");
});

test("replier le panneau ferme le micro et remet dans le champ la demande pas encore partie", async ({ page }) => {
  await installer(page);
  await regler(page, { voiceDelay: 5000 });
  await projet(page, "Repli");
  await page.locator("button.converser").click();
  await expect(page.locator(".conversation-texte")).toContainText(PHRASE, DEUX_TOURS);
  await page.getByRole("button", { name: "Replier la conversation" }).click();
  await page.getByRole("button", { name: "Ouvrir la conversation" }).click();
  await expect(page.locator(".chat-panel textarea")).toHaveValue(new RegExp(PHRASE));
  await expect(page.locator("article.chat-message")).toHaveCount(0);
  await regler(page, { voiceDelay: 500 });
});

test("en mode Noter, les phrases vont dans la carte Idées, qu'on trie ensuite", async ({ page }) => {
  await installer(page);
  await projet(page, "Notes");
  const bouton = page.locator("button.converser");
  await bouton.click();
  const conversation = page.getByRole("region", { name: "Conversation vocale" });
  await conversation.getByRole("button", { name: "Noter", exact: true }).click();
  // La phrase, son silence et le temps d'annuler prennent déjà près de 4 s ; une
  // phrase manquée ne revient qu'au tour suivant du son, 6 s plus tard.
  await expect(conversation).toContainText("Noté dans la carte Idées", { timeout: 15_000 });
  await bouton.click();
  await expect(conversation).toBeHidden();
  await expect(page.locator("article.chat-message")).toHaveCount(0);

  const idees = page.frameLocator('.element.carte iframe[title="Idées"]');
  const premiere = idees.locator("#idees li").first();
  await expect(premiere).toContainText(PHRASE, DEUX_TOURS);
  await premiere.getByRole("button", { name: "Garder" }).click();
  await idees.getByRole("button", { name: /Gardées \(1\)/ }).click();
  await expect(idees.locator("#idees li").first().getByRole("button", { name: "Confier à l'agent" })).toBeVisible();
  // Au clavier aussi.
  await idees.getByLabel("Nouvelle idée").fill("un mode zen");
  await idees.getByLabel("Nouvelle idée").press("Enter");
  await expect(idees.locator("#idees li", { hasText: "un mode zen" })).toBeVisible();
});

test("les Réglages règlent la conversation, le projet peut les remplacer", async ({ page }) => {
  await page.goto("/#token=e2e");
  const voix = (await reglages(page, "Voix")).locator("section.voix");
  await voix.getByLabel("Conversation : silence").fill("1.5");
  await voix.getByLabel("Conversation : silence").press("Tab");
  await voix.getByLabel("Dire pour arrêter les agents").fill("halte, stop");
  await voix.getByLabel("Dire pour arrêter les agents").press("Tab");
  await expect
    .poll(async () => {
      const s = await (await page.request.get("/api/settings", { headers: entetes })).json();
      return [s.voicePause, s.voiceWords.stop];
    })
    .toEqual([1500, ["halte", "stop"]]);
  await regler(page, { voicePause: 800 });
});
