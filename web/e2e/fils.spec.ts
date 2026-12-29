import { join } from "node:path";

import { type Page, expect, test } from "@playwright/test";

import { reglagesProjet } from "./rubriques";

// Les fils (docs/fils.md) : un même agent dans plusieurs, ceux que les agents
// ouvrent, et « Demander à l'agent », avec le faux harness `opencode`.

const messages = (p: Page) => p.locator("article.chat-message");
const agent = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']");
/** La liste des fils, dans la barre latérale. */
const cote = (p: Page) => p.locator(".sidebar .fils");
const rang = (p: Page, nom: string) => cote(p).locator(".fil-rang", { has: p.getByText(nom, { exact: true }) });
const affiche = (p: Page) => p.locator(".chat-panel .fil-choix > button .fil-nom");

async function ouvrirFil(p: Page, nom: string, agents: string[] = ["Assistant"]) {
  await p.locator(".chat-panel").getByRole("button", { name: "Nouveau fil" }).click();
  const fenetre = p.getByRole("dialog", { name: "Nouveau fil" });
  for (const a of ["Assistant", "Critique"]) await fenetre.getByLabel(a, { exact: true }).setChecked(agents.includes(a));
  await fenetre.getByLabel("Nom du fil").fill(nom);
  await fenetre.getByRole("button", { name: "Ouvrir le fil" }).click();
  await expect(affiche(p)).toHaveText(nom);
}

const capture = async (p: Page, nom: string) => {
  if (!process.env.CAPTURES) return;
  // La fenêtre ou le volet finit de s'ouvrir.
  await p.waitForTimeout(500);
  await p.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

/** Projet avec deux agents du faux harness : « Assistant » et « Critique ». */
async function projet(page: Page, nom: string) {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", {
    headers: entetes,
    data: { ...reglages, defaultHarness: "opencode" },
  });
  expect(res.ok()).toBeTruthy();
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");

  const dialogue = await reglagesProjet(page, "Agents");
  await dialogue.getByLabel("Harness de l'agent").selectOption("opencode");
  await dialogue.getByRole("button", { name: "Ajouter un agent" }).click();
  const champ = dialogue.getByLabel("Nom de l'agent Assistant 2");
  await champ.fill("Critique");
  await champ.blur();
  await expect(dialogue.getByLabel("Nom de l'agent Critique")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".agent-pill")).toHaveCount(2);
}

test("un même agent travaille dans deux fils à la fois, sans les mélanger", async ({ page }) => {
  await page.setViewportSize({ width: 1400, height: 850 });
  await projet(page, "Fils");
  await ouvrirFil(page, "Bras");
  await ecrire(page, "raconte lentement");
  await expect(rang(page, "Bras").locator(".fil-quoi")).toContainText("Assistant : ", { timeout: 15_000 });
  await ouvrirFil(page, "Pince");
  await expect(messages(page)).toHaveCount(0);
  await expect(page.locator(".agent-pill", { hasText: "Assistant" })).toContainText("Travaille dans « Bras »");
  await expect(rang(page, "Bras").getByRole("img", { name: "Au travail" })).toBeVisible();
  await capture(page, "fils-bureau");

  // Bras finit de son côté : le compteur le dit, ici rien n'a bougé.
  await expect(rang(page, "Bras").getByLabel(/non lus?/)).toBeVisible({ timeout: 20_000 });
  await expect(messages(page)).toHaveCount(0);
  await ecrire(page, "Bonjour");
  await expect(agent(page).locator(".md")).toContainText("Reçu : Bonjour", { timeout: 15_000 });

  await rang(page, "Bras").click();
  await expect(affiche(page)).toHaveText("Bras");
  await expect(agent(page)).toHaveCount(1);
  await expect(rang(page, "Bras").getByLabel(/non lus?/)).toHaveCount(0);
  await rang(page, "Fil principal").click();
  await expect(messages(page)).toHaveCount(0);

  // Au rechargement, tout est là ; la liste s'ouvre aussi sous le nom du fil.
  await page.reload();
  await expect(page.locator(".status.online")).toBeVisible();
  await page.locator(".chat-panel .fil-choix > button").click();
  await page.locator(".menu-volet .fil-rang", { hasText: "Pince" }).click();
  await expect(affiche(page)).toHaveText("Pince");
  await expect(messages(page)).toHaveCount(2);
});

test("on arrête un fil, on le ferme et on le rouvre", async ({ page }) => {
  await projet(page, "Fils fermés");
  await ouvrirFil(page, "Essai");
  await ecrire(page, "sois lent");
  const arret = page.getByRole("button", { name: "Arrêter ce fil" });
  await arret.click({ timeout: 15_000 });
  await expect(arret).toHaveCount(0);
  await expect(agent(page).first()).toHaveAttribute("data-status", "cancelled");

  await page.getByRole("button", { name: "Fermer le fil" }).click();
  await expect(page.locator(".fil-ferme")).toContainText("Fil fermé.");
  await expect(cote(page).locator(".fils-replies > summary")).toHaveText("Fermés (1)");
  await page.locator(".fil-ferme").getByRole("button", { name: "Rouvrir" }).click();
  await expect(page.locator(".fil-ferme")).toHaveCount(0);
  await expect(cote(page).locator(".fils-replies")).toHaveCount(0);

  // Y écrire le rouvre aussi.
  await page.getByRole("button", { name: "Fermer le fil" }).click();
  await expect(page.locator(".fil-ferme")).toBeVisible();
  await ecrire(page, "Encore");
  await expect(page.locator(".fil-ferme")).toHaveCount(0);
  await expect(agent(page).last().locator(".md")).toContainText("Reçu : Encore", { timeout: 15_000 });
});

test("un agent ouvre un fil pour lui-même, et la réponse lui revient", async ({ page }) => {
  await projet(page, "Fils des agents");
  // Ce que chacun coûte se lit avant.
  await ecrire(page, "outil:agents @Assistant");
  const liste = agent(page).filter({ hasText: "(toi)" }).locator(".md");
  await expect(liste).toContainText("Critique", { timeout: 15_000 });
  await expect(liste).toContainText("prix");

  await ecrire(page, 'outil:json ouvrir_fil {"agents":["moi"],"mission":"Mesure la pince","nom":"Mesures"} @Assistant');
  await expect(rang(page, "Mesures")).toBeVisible({ timeout: 15_000 });
  await rang(page, "Mesures").click();
  await expect(page.locator(".fil-particulier")).toContainText("Ouvert par Assistant");
  await expect(messages(page).first().locator(".md")).toContainText("Mesure la pince");
  await expect(agent(page).last().locator(".md")).toContainText("Reçu :", { timeout: 15_000 });
  await capture(page, "fils-agent");
});

test("les réglages d'un fil, dans sa fenêtre", async ({ page }) => {
  await projet(page, "Réglages de fil");
  await page.locator(".sidebar").getByRole("button", { name: "Nouveau fil" }).click();
  const fenetre = page.getByRole("dialog", { name: "Nouveau fil" });
  await fenetre.getByLabel("Nom du fil").fill("Relecture");
  await fenetre.getByLabel("Dossier de travail").selectOption("copie");
  await fenetre.getByLabel("Effort").selectOption({ index: 1 });
  await capture(page, "fils-nouveau");
  await fenetre.getByLabel("Assistant", { exact: true }).uncheck();
  await expect(fenetre.getByRole("button", { name: "Ouvrir le fil" })).toBeDisabled();
  await fenetre.getByLabel("Critique", { exact: true }).check();
  await page.keyboard.press("Escape");
  await expect(fenetre).toHaveCount(0);
  await expect(affiche(page)).toHaveText("Fil principal");

  await page.locator(".sidebar").getByRole("button", { name: "Nouveau fil" }).click();
  await fenetre.getByLabel("Nom du fil").fill("Relecture");
  await fenetre.getByLabel("Dossier de travail").selectOption("copie");
  await fenetre.getByLabel("Effort").selectOption({ index: 1 });
  await page.keyboard.press("Enter");
  await expect(affiche(page)).toHaveText("Relecture");
  await expect(page.locator(".fil-particulier")).toContainText("Copie à relire");
  await expect(page.locator(".fil-particulier")).toContainText("Effort");
  await expect(page.locator(".chat-panel .agent-pill")).toHaveCount(1);
});

test("« Demander à l'agent » joint un élément du canevas", async ({ page }) => {
  await projet(page, "Contexte joint");
  await page.locator(".viewport").dblclick({ position: { x: 300, y: 200 } });
  await expect(page.locator(".element textarea").first()).toBeFocused();
  await page.keyboard.type("Idée de test");
  await page.locator(".element .handle").first().click();
  await page.getByRole("button", { name: "Demander à l'agent" }).click();
  const jointe = page.locator('.context-chips.pending[aria-label="Contexte à joindre"] .context-chip');
  await expect(jointe).toHaveCount(1);
  await expect(jointe).toContainText("Idée de test");
  await expect(page.locator('textarea[aria-label="Message"]')).toBeFocused();
  await ecrire(page, "Que penses-tu de ça ? @Assistant");
  await expect(page.locator(".context-chips.pending")).toHaveCount(0);
  const question = messages(page).filter({ hasText: "Que penses-tu" }).first();
  await expect(question.locator('.context-chips[aria-label="Contexte joint"] .context-chip')).toContainText("Idée de test");
  await expect(agent(page).last().locator(".md")).toContainText("Contexte : 1 élément(s)", { timeout: 15_000 });
});

test("sur téléphone, le nom du fil ouvre la liste", async ({ page }) => {
  await projet(page, "Fils au pouce");
  await ouvrirFil(page, "Bras du robot, version longue du nom");
  await ecrire(page, "raconte lentement");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole("tab", { name: "Fil" }).click();
  await expect(affiche(page)).toBeVisible();
  const deborde = () => page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  expect(await deborde()).toBeLessThanOrEqual(0);
  await page.locator(".chat-panel .fil-choix > button").click();
  const liste = page.locator(".menu-volet .fils");
  await expect(liste).toBeInViewport({ ratio: 1 });
  await capture(page, "fils-telephone");
  await liste.getByRole("button", { name: "Fil principal" }).click();
  await expect(liste).toHaveCount(0);
  await expect(affiche(page)).toHaveText("Fil principal");
  await page.locator(".chat-panel").getByRole("button", { name: "Nouveau fil" }).click();
  await expect(page.getByRole("dialog", { name: "Nouveau fil" })).toBeVisible();
  await capture(page, "fils-telephone-nouveau");
  expect(await deborde()).toBeLessThanOrEqual(0);
});
