import { type Page, expect, test } from "@playwright/test";

// La mise en page (docs/theme.md) : rien ne déborde, rien ne se recouvre, et le
// canevas garde une place utile, du petit portable au grand écran.

async function projet(page: Page, nom: string) {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

test("l'accueil montre les projets d'abord, et un projet s'ouvre d'un clic sur sa ligne", async ({ page }) => {
  await projet(page, "Ligne entière");
  await page.getByRole("button", { name: "← Projets" }).click();
  const ligne = page.locator(".projects li", { hasText: "Ligne entière" }).first();
  await expect(ligne).toContainText("à l'instant");
  const y = async (s: string) => (await page.locator(s).first().boundingBox())!.y;
  expect(await y(".projects")).toBeLessThan(await y(".agents"));
  // Au bout de la ligne, loin du nom.
  const b = (await ligne.boundingBox())!;
  await page.mouse.click(b.x + b.width * 0.6, b.y + b.height / 2);
  await expect(page.locator(".project-name")).toHaveValue("Ligne entière");
});

for (const [largeur, hauteur] of [
  [1600, 900],
  [1440, 900],
  [1100, 700],
  [800, 700],
]) {
  test(`${largeur}x${hauteur} : le canevas garde sa place, l'arrêt d'urgence ne couvre rien`, async ({ page }) => {
    await page.setViewportSize({ width: largeur, height: hauteur });
    await projet(page, `Place ${largeur}`);
    const boite = async (s: string) => (await page.locator(s).boundingBox())!;
    const verifier = async (ou: string) => {
      expect(await page.evaluate(() => document.documentElement.scrollWidth), ou).toBeLessThanOrEqual(largeur);
      const [arret, barre, reglages] = [await boite(".emergency"), await boite(".sidebar"), await boite(".cote-pied")];
      expect(arret.x + arret.width, ou).toBeLessThanOrEqual(barre.x + barre.width);
      expect(reglages.y + reglages.height, ou).toBeLessThanOrEqual(arret.y);
    };
    await verifier("sans document");
    expect((await boite(".canvas-area")).width).toBeGreaterThanOrEqual(360);

    await page.getByTitle("Nouvelle section").click();
    await page.getByTitle("Nouveau document").click();
    await verifier("avec un document");
    // Le document à côté du canevas, ou à sa place : jamais un canevas en miettes.
    const [canevas, doc] = [await boite(".canvas-area"), await boite(".doc-panel")];
    expect(canevas.width).toBeGreaterThanOrEqual(360);
    if (doc.x === canevas.x) expect(doc.width).toBe(canevas.width);
    else expect(doc.x).toBeGreaterThanOrEqual(canevas.x + canevas.width - 1);
  });
}

test("le compte rendu de l'arrêt d'urgence ne couvre aucun bouton et se referme", async ({ page }) => {
  await projet(page, "Compte rendu");
  await page.getByRole("button", { name: "Arrêt d'urgence" }).click();
  await expect(page.locator(".emergency-report")).toBeVisible();
  const boite = async (s: string) => (await page.locator(s).boundingBox())!;
  const [rendu, barre, pied, ligne] = await Promise.all([".emergency-compte", ".sidebar", ".cote-pied", ".emergency-suite .emergency-all"].map(boite));
  expect(rendu.y + rendu.height).toBeLessThanOrEqual(pied.y);
  expect(rendu.x + rendu.width).toBeLessThanOrEqual(barre.x + barre.width);
  expect(ligne.x + ligne.width).toBeLessThanOrEqual(barre.x + barre.width);
  await page.getByRole("button", { name: "Fermer le compte rendu" }).click();
  await expect(page.locator(".emergency-report")).toHaveCount(0);
});
