import { type Page, expect, test } from "@playwright/test";

// Deux personnes sur le même projet (docs/acces-distant.md, « À plusieurs »),
// chacune dans son navigateur, avec son nom.

const LOT = "ecosysteme";
const entetes = { "x-binome-token": "e2e" };

const ecrire = async (page: Page, texte: string) => {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
};

test("chacun a son nom : présents, fil, gestes et accords", async ({ page: tom, browser }, info) => {
  await tom.setViewportSize({ width: 1440, height: 900 });
  const r = await (await tom.request.get("/api/settings", { headers: entetes })).json();
  await tom.request.put("/api/settings", { headers: entetes, data: { ...r, defaultHarness: "opencode" } });
  const nom = `À deux ${info.project.name}`;
  const { id } = await (await tom.request.post("/api/projects", { headers: entetes, data: { name: nom } })).json();
  await tom.goto(`/?projet=${id}#token=e2e`);
  const presents = tom.locator(".peers");
  await expect(presents).toContainText("Humain (toi)");
  // Seul, rien ne le presse de dire son nom.
  await expect(presents.getByRole("button", { name: /Dis ton nom/ })).toBeHidden();

  const contexte = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const lea = await contexte.newPage();
  await lea.addInitScript(() => localStorage.setItem("binome.name", "Léa"));
  await lea.goto(`/?projet=${id}#token=e2e`);
  await expect(lea.locator(".peers")).toContainText("Humain");
  await expect(presents).toContainText("Léa", { timeout: 15_000 });

  // Une autre personne arrive : Tom dit son nom, Léa le voit tout de suite.
  await expect(presents.getByRole("button", { name: /Dis ton nom/ })).toBeVisible();
  await tom.screenshot({ path: info.outputPath(`${LOT}-nom.png`) });
  await presents.getByRole("button", { name: /Dis ton nom/ }).click();
  await presents.getByLabel("Ton nom").fill("Tom");
  await presents.getByLabel("Ton nom").press("Enter");
  await expect(presents).toContainText("Tom (toi)");
  await expect(lea.locator(".peers")).toContainText("Tom");
  await expect(lea.locator(".peers")).not.toContainText("Humain");
  // Échap laisse le nom comme il était.
  await presents.getByRole("button", { name: "Changer ton nom" }).click();
  await presents.getByLabel("Ton nom").fill("Autre");
  await presents.getByLabel("Ton nom").press("Escape");
  await expect(presents).toContainText("Tom (toi)");

  // Le fil et l'accord portent le nom de chacun.
  await ecrire(tom, "une permission svp");
  await expect(lea.locator("article.chat-message[data-author-kind='human']").first()).toContainText("Tom");
  await lea.locator(".permission-card").first().getByRole("button", { name: "Autoriser" }).click();
  await expect(tom.locator(".permission-card")).toHaveCount(0);
  await tom.getByRole("button", { name: "Journal d'audit" }).click();
  await expect(tom.getByRole("dialog", { name: "Journal d'audit" })).toContainText("accordée par Léa");
  await tom.evaluate(() => new Promise((r) => setTimeout(r, 400)));
  await tom.screenshot({ path: info.outputPath(`${LOT}-a-deux.png`) });
  await tom.keyboard.press("Escape");

  // Un geste de Léa sur le canevas, par une route HTTP : le résumé de Tom la nomme.
  await lea.getByRole("button", { name: "Équipe et coûts" }).click();
  await expect(lea.getByRole("group", { name: /Équipe/ }).first()).toBeVisible();
  await tom.getByRole("button", { name: /^Notifications/ }).first().click();
  const f = tom.getByRole("dialog", { name: "Notifications" });
  await f.getByRole("tab", { name: "Résumé du projet" }).click();
  await expect(f.getByRole("region", { name: "A changé" })).toContainText("Léa a changé le canevas");
  await expect(f.getByRole("region", { name: "A changé" })).not.toContainText("Humain");
  await contexte.close();
});
