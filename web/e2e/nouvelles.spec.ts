import { type Page, expect, test } from "@playwright/test";

import { reglages } from "./rubriques";

// Le centre de notifications et le résumé au retour (docs/notifications.md),
// avec les faux harness.

const LOT = "ecosysteme";
const entetes = { "x-binome-token": "e2e" };
const HEURE = 3_600_000;

async function projet(page: Page, nom: string) {
  const r = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...r, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
  // Avant la connexion, un message ne part pas.
  await expect(page.locator(".status.online")).toBeAttached();
  return new URL(page.url()).searchParams.get("projet")!;
}

const ecrire = async (page: Page, texte: string) => {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
};
const reponses = (page: Page) => page.locator("article.chat-message[data-author-kind='agent'][data-status='done']");
/** L'humain a quitté ce projet il y a deux heures. */
const partir = (page: Page, id: string) =>
  page.addInitScript(
    ([id, h]) => {
      // Une seule fois : les pages suivantes gardent la vraie visite.
      if (sessionStorage.getItem("parti")) return;
      sessionStorage.setItem("parti", "1");
      localStorage.setItem(`binome.visite:${id}`, JSON.stringify({ vu: Date.now() - 2 * Number(h) }));
    },
    [id, String(HEURE)],
  );
/** Une capture une fois la fenêtre posée. */
const capture = async (page: Page, path: string) => {
  await page.evaluate(() => Promise.all(document.getAnimations().filter((a) => a.effect?.getComputedTiming().iterations === 1).map((a) => a.finished.catch(() => null))));
  await page.screenshot({ path });
};
const cloche = (page: Page) => page.getByRole("button", { name: /^Notifications/ }).first();
const fenetre = (page: Page) => page.getByRole("dialog", { name: "Notifications" });

test("la cloche dit ce qui attend dans chaque projet et y mène", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await projet(page, "Jeu de pêche");
  await ecrire(page, "une permission svp");
  await expect(page.locator(".permission-card").first()).toBeVisible({ timeout: 15_000 });
  await expect(cloche(page)).toHaveAccessibleName(/, \d+ à voir/, { timeout: 15_000 });

  await page.getByRole("button", { name: "← Projets" }).click();
  await expect(cloche(page)).toHaveAccessibleName(/, \d+ à voir/);
  await cloche(page).click();
  const f = fenetre(page);
  const ligne = f.getByRole("region", { name: "Jeu de pêche" }).getByRole("button", { name: /Assistant attend ton autorisation/ });
  await expect(ligne).toContainText("nouveau");
  // La cloche se relit : ce qui n'a pas changé garde sa place, et le clavier la sienne.
  await ligne.focus();
  const relue = page.waitForResponse("**/api/notifications");
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await relue;
  await page.evaluate(() => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok))));
  await expect(ligne).toBeFocused();
  // Vue ici : la cloche s'éteint, la demande reste.
  await page.keyboard.press("Escape");
  await expect(cloche(page)).toHaveAccessibleName("Notifications");
  await cloche(page).click();
  await expect(ligne).not.toContainText("nouveau");
  await ligne.click();
  await expect(page).toHaveURL(/projet=/);
  await expect(page.locator(".permission-card").first()).toBeVisible();
  await page.locator(".permission-card").first().getByRole("button", { name: "Refuser" }).click();
});

test("au retour, un résumé s'ouvre, s'écarte, et couvre d'autres périodes", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const id = await projet(page, "Atelier du soir");
  await ecrire(page, 'outil:json creer_carte {"titre":"Compteur","html":"<p>42</p>","x":0,"y":0}');
  await expect(reponses(page)).toHaveCount(1, { timeout: 15_000 });
  await ecrire(page, "une permission svp");
  await expect(page.locator(".permission-card").first()).toBeVisible({ timeout: 15_000 });
  const carte = (await (await page.request.get(`/api/projects/${id}/resume`, { headers: entetes })).json()).changements;
  expect(carte.map((l: { texte: string }) => l.texte)).toContain("Assistant a répondu.");

  await partir(page, id);
  await page.reload();
  const avis = page.locator(".retour");
  await expect(avis).toContainText("Pendant ton absence :", { timeout: 15_000 });
  await expect(avis).toContainText("1 chose t'attend");
  await capture(page, info.outputPath(`${LOT}-retour.png`));
  await avis.getByRole("button", { name: "Voir le résumé" }).click();
  const f = fenetre(page);
  await expect(f.getByRole("tab", { name: "Résumé du projet" })).toHaveAttribute("aria-selected", "true");
  await expect(f.getByLabel("Période")).toHaveValue("absence");
  await expect(f.getByRole("region", { name: "T'attend" })).toContainText("Assistant attend ton autorisation.");
  await expect(f.getByRole("region", { name: "A changé" })).toContainText("Assistant a répondu.");
  await expect(f.getByRole("region", { name: "A changé" })).toContainText("Assistant a changé le canevas");
  await expect(f.getByRole("region", { name: "Statistiques" })).toContainText("Assistant");
  await capture(page, info.outputPath(`${LOT}-resume.png`));

  // Au clavier : l'autre onglet, puis retour.
  await f.getByRole("tab", { name: "Résumé du projet" }).focus();
  await page.keyboard.press("ArrowLeft");
  await expect(f.getByRole("tab", { name: "Notifications" })).toBeFocused();
  await expect(f.getByRole("region", { name: "Atelier du soir" })).toBeVisible();
  await capture(page, info.outputPath(`${LOT}-notifications.png`));
  await page.keyboard.press("ArrowRight");

  // Le moteur se tait : la fenêtre le dit, et réessaie.
  await page.route("**/resume?**", (r) => r.fulfill({ status: 500, body: "panne" }));
  await f.getByLabel("Période").selectOption("semaine");
  await expect(f.getByRole("alert")).toContainText("Résumé indisponible");
  await page.unroute("**/resume?**");
  await f.getByRole("button", { name: "Réessayer" }).click();
  await expect(f.getByRole("region", { name: "A changé" })).toContainText("Assistant a répondu.");
  // Une ligne mène à la réponse.
  await f.getByRole("button", { name: /Assistant a répondu/ }).click();
  await expect(f).toBeHidden();

  // L'avis ne revient pas tant qu'on ne repart pas ; on peut l'écarter.
  await page.reload();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
  await expect(avis).toBeHidden();
  await page.evaluate(() => sessionStorage.removeItem("parti"));
  await page.reload();
  await avis.getByRole("button", { name: "Écarter le résumé" }).click({ timeout: 15_000 });
  await expect(avis).toBeHidden();

  // Éteint sur cet appareil : plus d'avis.
  const r = await reglages(page, "Appareils");
  await r.getByLabel("Résumé à mon retour").selectOption("jamais");
  await page.evaluate(() => sessionStorage.removeItem("parti"));
  await page.reload();
  await expect(cloche(page)).toBeVisible();
  await page.mouse.move(300, 300);
  await expect(page.locator(".permission-card").first()).toBeVisible();
  await expect(avis).toBeHidden();
  await page.locator(".permission-card").first().getByRole("button", { name: "Refuser" }).click();
});

test("sans rien de neuf, et quand le moteur se tait", async ({ page }) => {
  await page.route("**/api/notifications", (r) => r.fulfill({ json: [] }));
  await page.goto("/#token=e2e");
  await cloche(page).click();
  await expect(fenetre(page)).toContainText("Rien ne t'attend et rien n'a échoué depuis 24 heures.");
  // Il répond de nouveau au clic, pas avant : la cloche se relit aussi toute
  // seule, et l'alerte partirait sous la souris.
  await page.evaluate(() => document.addEventListener("click", () => (document.body.dataset.clic = "oui"), { capture: true }));
  await page.route("**/api/notifications", async (r) => {
    const clic = await page.evaluate(() => document.body.dataset.clic);
    await r.fulfill(clic ? { json: [] } : { status: 500, body: "" });
  });
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(fenetre(page).getByRole("alert")).toContainText("Le moteur ne répond pas");
  await fenetre(page).getByRole("button", { name: "Réessayer" }).click();
  await expect(fenetre(page).getByRole("alert")).toBeHidden();
});

test.describe("sur téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("la cloche et le résumé tiennent dans l'écran", async ({ page }, info) => {
    const id = await projet(page, "Dans le train");
    await ecrire(page, "bonjour");
    await expect(reponses(page)).toHaveCount(1, { timeout: 15_000 });
    await partir(page, id);
    await page.reload();
    const avis = page.locator(".retour");
    await expect(avis).toBeVisible({ timeout: 15_000 });
    await capture(page, info.outputPath(`${LOT}-retour-telephone.png`));
    await avis.getByRole("button", { name: "Voir le résumé" }).tap();
    const f = fenetre(page);
    await expect(f.getByRole("region", { name: "A changé" })).toBeVisible();
    await capture(page, info.outputPath(`${LOT}-resume-telephone.png`));
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await f.getByRole("button", { name: /Assistant a répondu/ }).tap();
    await expect(f).toBeHidden();
    await expect(cloche(page)).toBeVisible();
  });
});
