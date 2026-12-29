import { type Page, expect, test } from "@playwright/test";

// Les petits gestes du canevas (docs/projet.md) : chercher un modèle, aller à
// une carte, demander à l'agent d'un clic droit, retrouver un raccourci.

async function projet(page: Page, nom: string) {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

test("un modèle se cherche et se pose au clavier, puis on va à sa carte", async ({ page }) => {
  await projet(page, "Chercher");
  await page.getByRole("button", { name: "+ Modèle" }).click();
  const cherche = page.getByRole("searchbox", { name: "Chercher un modèle" });
  await expect(cherche).toBeFocused();
  await cherche.fill("zzz");
  await expect(page.getByText("Aucun modèle ne correspond.")).toBeVisible();
  await cherche.fill("taches");
  // « Aucun modèle » se lit aussi avant que la liste soit arrivée.
  await expect(page.getByRole("button", { name: /^Poser / }).first()).toBeVisible();
  await page.keyboard.press("Enter");
  const carte = page.locator(".element.carte");
  await expect(carte).toHaveCount(1);
  await expect(page.getByRole("dialog")).toHaveCount(0);

  const taux = page.getByRole("button", { name: "Revenir à 100 %" });
  for (let i = 0; i < 6; i++) await page.getByRole("button", { name: "Réduire la vue" }).click();
  const loin = await taux.textContent();
  await carte.locator(".handle").dblclick({ position: { x: 8, y: 5 } });
  await expect(taux).not.toHaveText(loin!);
  for (let i = 0; i < 6; i++) await page.getByRole("button", { name: "Réduire la vue" }).click();
  await expect(taux).toHaveText(/^\d\d %$/);
  const avant = await taux.textContent();
  await page.keyboard.press("Shift+Digit2");
  await expect(taux).not.toHaveText(avant!);
});

test("un clic droit joint l'élément au message, « ? » montre les raccourcis", async ({ page }) => {
  await projet(page, "Clic droit");
  await page.getByRole("button", { name: "+ Note" }).click();
  // Le champ prend le curseur juste après : les premières lettres se perdraient.
  await expect(page.locator(".element.note textarea")).toBeFocused();
  await page.keyboard.type("Choisir le moteur");
  await page.keyboard.press("Escape");
  await page.locator(".element.note .handle").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Demander à l'agent" }).click();
  await expect(page.locator(".context-chips.pending")).toContainText("Choisir le moteur");
  await expect(page.locator(".chat-text")).toBeFocused();
  // Dans un champ, « ? » s'écrit.
  await page.keyboard.type("?");
  await expect(page.locator(".chat-text")).toHaveValue("?");
  await page.locator(".viewport").click({ position: { x: 20, y: 200 } });
  await page.keyboard.press("?");
  const fenetre = page.getByRole("dialog", { name: "Raccourcis clavier" });
  await expect(fenetre).toContainText("Ctrl+Shift+Backspace");
  await page.keyboard.press("Escape");
  await expect(fenetre).toHaveCount(0);
  await page.getByRole("button", { name: "Options du canevas" }).click();
  await page.getByRole("button", { name: "Raccourcis clavier" }).click();
  await expect(fenetre).toBeVisible();
});

test("une note neuve prend la frappe aussitôt, même si l'écran est lent", async ({ page }) => {
  await projet(page, "Frappe immédiate");
  // Une machine chargée met longtemps à donner l'image suivante.
  await page.evaluate(() => {
    window.requestAnimationFrame = (f) => window.setTimeout(() => f(performance.now()), 500);
  });
  await page.getByRole("button", { name: "+ Note" }).click();
  await page.keyboard.type("Choisir le moteur");
  await expect(page.locator(".element.note textarea")).toHaveValue("Choisir le moteur");
  // Le nom d'un sous-canevas aussi, et l'image suivante ne le resélectionne pas.
  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  await page.keyboard.type("Mot");
  await page.waitForTimeout(700);
  await page.keyboard.type("eur");
  await expect(page.getByLabel("Nom du sous-canevas")).toHaveValue("Moteur");
});

test("écrire dans une note à moitié hors de l'écran déplace la vue, pas la page dessous", async ({ page }) => {
  await projet(page, "Défile");
  const vue = page.locator(".viewport");
  const b = (await vue.boundingBox())!;
  // Une note posée au bord droit : il n'en reste qu'une bande.
  await page.mouse.dblclick(b.x + b.width / 2, b.y + 200);
  await page.keyboard.press("Escape");
  const note = page.locator(".element.note");
  const n = (await note.boundingBox())!;
  await page.mouse.move(b.x + 20, b.y + 500);
  await page.mouse.down();
  await page.mouse.move(b.x + 20 + b.x + b.width - n.x - 60, b.y + 500, { steps: 5 });
  await page.mouse.up();
  const avant = (await note.boundingBox())!;
  expect(avant.x + avant.width).toBeGreaterThan(b.x + b.width + 50);
  await page.mouse.dblclick(avant.x + 30, avant.y + 60);
  await page.keyboard.type("Une ligne assez longue pour aller au bord");
  await expect.poll(async () => (await note.boundingBox())!.x).toBeLessThan(avant.x);
  expect(await vue.evaluate((v) => [v.scrollLeft, v.scrollTop])).toEqual([0, 0]);
});
