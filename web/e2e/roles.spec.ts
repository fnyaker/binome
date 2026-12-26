import { type Page, expect, test } from "@playwright/test";

import { reglages, reglagesProjet } from "./rubriques";

// Rôles des agents (docs/roles.md) et instantanés (docs/contexte.md),
// avec le faux harness.

const entetes = { "x-binome-token": "e2e" };
const reponse = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']").last();

async function capture(p: Page, nom: string) {
  if (process.env.CAPTURES) await p.screenshot({ path: `${process.env.CAPTURES}/${nom}-${test.info().project.name}.png` });
}

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

async function projet(p: Page, nom: string) {
  const actuels = await (await p.request.get("/api/settings", { headers: entetes })).json();
  await p.request.put("/api/settings", { headers: entetes, data: { ...actuels, defaultHarness: "opencode" } });
  await p.goto("/#token=e2e");
  await p.locator(".new-project input").fill(nom);
  await p.locator(".new-project button").click();
  await expect(p.locator(".status.online")).toBeVisible();
  await expect(p.locator(".agent-pill")).toContainText("Assistant");
}

test("un rôle s'écrit dans les Réglages et se donne à un agent", async ({ page }) => {
  await projet(page, "Rôles");
  const dialogue = await reglages(page, "Rôles");
  await expect(dialogue.locator("[data-role]")).toHaveCount(4);
  await capture(page, "roles");
  await dialogue.getByRole("button", { name: "Ajouter un rôle" }).click();
  const nom = dialogue.getByLabel("Nom du rôle Nouveau rôle");
  await nom.fill("Testeur");
  await nom.press("Tab");
  await expect(dialogue.getByRole("alert")).toContainText("un rôle s'appelle déjà « Testeur »");
  await nom.fill("Poète");
  await nom.press("Tab");
  await expect(dialogue.getByLabel("Droits de Poète")).toBeVisible();
  await dialogue.getByLabel("Consigne de Poète").fill("Réponds en vers.");
  await dialogue.getByLabel("Harness conseillé pour Poète").selectOption("opencode");
  await dialogue.getByLabel("Modèle conseillé pour Poète").selectOption("fort", { timeout: 15_000 });
  await expect(dialogue.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialogue).toBeHidden();

  const duProjet = await reglagesProjet(page, "Agents");
  await duProjet.getByLabel("Rôle de Assistant").selectOption({ label: "Poète" });
  await expect(duProjet.getByLabel("Modèle de Assistant")).toHaveValue("fort");
  await duProjet.getByLabel("Harness de l'agent").selectOption("opencode");
  await duProjet.getByLabel("Rôle du nouvel agent").selectOption({ label: "Relecteur" });
  await duProjet.getByRole("button", { name: "Ajouter un agent" }).click();
  await expect(duProjet.getByLabel("Nom de l'agent Relecteur")).toBeVisible();
  await expect(duProjet.getByText("Enregistré automatiquement.")).toBeVisible();
  await capture(page, "roles-projet");
  await page.keyboard.press("Escape");
  await expect(page.locator(".project-agents li").first()).toContainText("Poète");
  await ecrire(page, "bonjour");
  await expect(reponse(page)).toContainText("[modèle fort]", { timeout: 15_000 });

  // Retiré, il quitte tous les projets ; l'agent reste.
  await reglages(page, "Rôles");
  await dialogue.getByRole("button", { name: "Retirer le rôle Poète" }).click();
  await dialogue.getByRole("button", { name: "Retirer de tous les projets" }).click();
  await expect(dialogue.locator("[data-role]")).toHaveCount(4);
  await page.keyboard.press("Escape");
  await expect(page.locator(".project-agents li").first()).not.toContainText("Poète");
});

test("un instantané se garde, et un nouvel agent en repart", async ({ page }) => {
  await projet(page, "Instantané");
  await ecrire(page, "bonjour");
  await expect(reponse(page)).toContainText("bonjour", { timeout: 15_000 });
  await page.getByLabel("Contexte de Assistant").click();
  const contexte = page.getByRole("dialog", { name: "Contexte de Assistant" });
  await contexte.getByRole("button", { name: "Prendre un instantané" }).click();
  const resume = contexte.locator('ul[aria-label="Résumés de passation"] li').first();
  await expect(resume).toContainText("instantané", { timeout: 15_000 });
  await resume.locator("summary").click();
  await capture(page, "instantane");
  await resume.getByRole("button", { name: "En faire un nouvel agent" }).click();
  await expect(contexte.getByRole("status")).toContainText("Assistant 2 repartira d'ici à son prochain message.");
  await resume.getByRole("button", { name: "Repartir d'ici" }).click();
  await resume.getByRole("button", { name: "Oublier la suite et repartir" }).click();
  await expect(contexte.getByRole("status")).toContainText("Assistant repartira d'ici");
  await page.setViewportSize({ width: 390, height: 844 });
  await capture(page, "instantane-telephone");
  await page.keyboard.press("Escape");
  await expect(page.locator(".agent-pill", { hasText: "Assistant 2" })).toBeVisible();
});
