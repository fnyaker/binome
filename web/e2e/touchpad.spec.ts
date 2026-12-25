import { type Locator, type Page, expect, test } from "@playwright/test";

// La molette et le touchpad sur le canevas (docs/canevas-et-sous-agents.md,
// « La vue ») : les vrais événements du navigateur, jusque dans le cadre d'une
// carte, qui est une autre page.

test.use({ viewport: { width: 1600, height: 950 } });

const entetes = { "x-binome-token": "e2e" };

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

async function creerCarte(page: Page, args: unknown) {
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json creer_carte ${JSON.stringify(args)}`);
  await page.locator('button[aria-label="Envoyer"]').click();
}

const taux = (page: Page) => page.locator(".zoom-taux");
const boite = async (l: Locator) => (await l.boundingBox())!;
const centre = async (l: Locator) => {
  const b = await boite(l);
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
};
/** Laisse finir le geste en cours (molette.ts). */
const pause = (page: Page) => page.waitForTimeout(350);

/** Le pointeur à un endroit, puis la molette ou les doigts. */
async function rouler(page: Page, ou: { x: number; y: number }, dx: number, dy: number, ctrl = false) {
  await page.mouse.move(ou.x, ou.y);
  await pause(page);
  if (ctrl) await page.keyboard.down("Control");
  await page.mouse.wheel(dx, dy);
  if (ctrl) await page.keyboard.up("Control");
}

/** `l` s'est déplacé de (dx, dy) depuis `avant`. */
async function deplacee(l: Locator, avant: { x: number; y: number }, dx: number, dy: number) {
  await expect
    .poll(async () => {
      const b = await boite(l);
      return [Math.round(b.x - avant.x), Math.round(b.y - avant.y)];
    })
    .toEqual([dx, dy]);
}

async function fond(page: Page) {
  const v = await boite(page.locator(".viewport"));
  return { x: v.x + v.width - 120, y: v.y + 120 };
}

test("deux doigts déplacent, pincer zoome vers le pointeur, la molette zoome encore", async ({ page }) => {
  await nouveauProjet(page, "Touchpad");
  await page.getByRole("button", { name: "+ Note" }).click();
  await page.keyboard.press("Escape");
  const note = page.locator(".element.note");
  const vide = await fond(page);

  const avant = await boite(note);
  await rouler(page, vide, 60, 40);
  await deplacee(note, avant, -60, -40);
  await expect(taux(page)).toHaveText("100 %");

  // Pincer : le coin de la note, sous le pointeur, reste en place.
  const coin = await boite(note);
  await rouler(page, coin, 0, -10, true);
  await expect(taux(page)).toHaveText("111 %");
  await deplacee(note, coin, 0, 0);

  // Un cran de souris zoome, comme avant.
  await rouler(page, vide, 0, 120);
  await expect(taux(page)).toHaveText("92 %");

  // Le navigateur, lui, n'a pas zoomé sa page.
  expect(await page.evaluate(() => window.visualViewport!.scale)).toBe(1);
});

test("un long texte défile sous les doigts sans pousser la vue", async ({ page }) => {
  await nouveauProjet(page, "Touchpad texte");
  await page.getByRole("button", { name: "+ Note" }).click();
  // Tapé trop tôt, « Entrée » appuierait encore sur « + Note ».
  await expect(page.locator(".element.note textarea")).toBeFocused();
  await page.keyboard.type("ligne\n".repeat(40));
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  const note = page.locator(".element.note");
  const texte = note.locator("textarea");
  await texte.evaluate((e) => (e.scrollTop = 0));
  const avant = await boite(note);
  await rouler(page, await centre(texte), 2, 30);
  await expect.poll(() => texte.evaluate((e) => e.scrollTop)).toBeGreaterThan(0);
  await deplacee(note, avant, 0, 0);
});

test("au-dessus d'une carte : pincer zoome le canevas, deux doigts le déplacent, sa liste défile", async ({ page }) => {
  await nouveauProjet(page, "Touchpad cartes");
  await creerCarte(page, {
    titre: "Liste",
    html: '<ul id="liste" style="height:60px;overflow:auto">' + "<li>ligne</li>".repeat(30) + "</ul><p>fond</p>",
    x: 0,
    y: 0,
  });
  const carte = page.locator(".element.carte");
  const cadre = page.frameLocator(".element.carte iframe");
  await expect(cadre.locator("#liste")).toBeVisible();
  const ailleurs = await centre(cadre.locator("p"));

  // Pincer au-dessus de la carte : le canevas, pas la page.
  await rouler(page, ailleurs, 0, -10, true);
  await expect(taux(page)).toHaveText("111 %");
  expect(await page.evaluate(() => window.visualViewport!.scale)).toBe(1);

  // Deux doigts : la vue suit, à la même vitesse qu'à côté, zoom compris.
  const avant = await boite(carte);
  await rouler(page, await centre(cadre.locator("p")), 30, 20);
  await deplacee(carte, avant, -30, -20);

  // La molette seule d'une souris n'y zoome toujours pas.
  await rouler(page, await centre(cadre.locator("p")), 0, 120);
  await pause(page);
  await expect(taux(page)).toHaveText("111 %");

  // La liste de la carte défile d'abord.
  const la = await boite(carte);
  await rouler(page, await centre(cadre.locator("#liste")), 0, 20);
  await expect.poll(() => cadre.locator("#liste").evaluate((e) => e.scrollTop)).toBeGreaterThan(0);
  await deplacee(carte, la, 0, 0);
});

test("un vrai pincement du navigateur zoome le canevas", async ({ page }) => {
  await nouveauProjet(page, "Touchpad pincement");
  await page.getByRole("button", { name: "+ Note" }).click();
  await page.keyboard.press("Escape");
  const cdp = await page.context().newCDPSession(page);
  const { x, y } = await fond(page);
  await cdp.send("Input.synthesizePinchGesture", { x, y, scaleFactor: 1.5, gestureSourceType: "mouse" });
  await expect.poll(async () => parseInt(await taux(page).innerText())).toBeGreaterThan(120);
  expect(await page.evaluate(() => window.visualViewport!.scale)).toBe(1);
});

test("le réglage de l'appareil tranche quand la détection se trompe", async ({ page }) => {
  await nouveauProjet(page, "Touchpad réglage");
  await page.getByRole("button", { name: "+ Note" }).click();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  await page.getByRole("tab", { name: "Appareils" }).click();
  await page.getByLabel("Défilement sur le canevas").selectOption({ label: "Le défilement déplace" });
  await page.keyboard.press("Escape");
  const note = page.locator(".element.note");
  const avant = await boite(note);
  await rouler(page, await fond(page), 0, 120);
  await deplacee(note, avant, 0, -120);
  await expect(taux(page)).toHaveText("100 %");
});
