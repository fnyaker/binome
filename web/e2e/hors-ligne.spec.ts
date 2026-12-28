import { type BrowserContext, type Page, expect, test } from "@playwright/test";

import { reglages } from "./rubriques";

// Sans Internet (docs/entretien.md § 4) : l'état se montre et dit ce qui marche ;
// aucun écran ne demande quoi que ce soit ailleurs que sur ce PC.

const LOT = "entretien";
const entetes = { "x-binome-token": "e2e" };
const COUPE = {
  internet: false,
  marche: ["Canevas, cartes, documents et code", "Modèles locaux : Ollama", "Dictée au micro"],
  attend: ["Réponses de opencode et Qwen Code, sauf réglés sur un modèle local", "Téléchargements : modèles, images de conteneurs, paquets"],
};

const ICI = /^(127\.0\.0\.1|localhost|.+\.localhost)$/;

/** Coupe Internet pour ce navigateur ; rend les adresses demandées ailleurs. */
async function couper(context: BrowserContext): Promise<string[]> {
  const ailleurs: string[] = [];
  await context.route(
    (url) => /^https?:$/.test(url.protocol) && !ICI.test(url.hostname),
    (r) => {
      ailleurs.push(r.request().url());
      return r.abort("internetdisconnected");
    },
  );
  return ailleurs;
}

async function projet(page: Page, nom: string): Promise<string> {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toHaveCount(1);
  return new URL(page.url()).searchParams.get("projet")!;
}

test("l'état se montre sur l'accueil et dans un projet, et s'en va tout seul", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  let connexion: object = COUPE;
  await page.route("**/api/connexion", (r) => r.fulfill({ json: connexion }));
  await page.goto("/#token=e2e");
  const etat = page.getByRole("button", { name: /^Sans Internet/ });
  await expect(etat).toBeVisible();
  await projet(page, `Coupé ${info.project.name}`);
  await expect(etat).toBeVisible();
  await etat.click();
  const detail = page.getByRole("dialog", { name: "Sans Internet" });
  await expect(detail).toContainText("Marche encore");
  await expect(detail).toContainText("Modèles locaux : Ollama");
  await expect(detail).toContainText("Attend Internet");
  await page.waitForTimeout(300);
  await page.screenshot({ path: info.outputPath(`${LOT}-hors-ligne.png`) });
  connexion = { internet: true, marche: [], attend: [] };
  await page.evaluate(() => window.dispatchEvent(new Event("online")));
  await expect(detail).toContainText("Internet est revenu");
  await expect(etat).toHaveCount(0);
});

test("aucun écran ne demande rien à Internet", async ({ page, context }, info) => {
  test.setTimeout(90_000);
  await page.setViewportSize({ width: 1600, height: 1000 });
  const ailleurs = await couper(context);
  const id = await projet(page, `Seul ${info.project.name}`);
  const modeles = ["code", "kanban", "tableau", "graphique", "croquis", "diagramme", "vue-3d", "fichier", "connaissances", "methodes", "equipe"];
  const poses: string[] = [];
  for (const [i, m] of modeles.entries()) {
    const data = { canevas: "root", x: (i % 5) * 460, y: Math.floor(i / 5) * 420 };
    const r = await page.request.post(`/api/projects/${id}/modeles/livre/${m}/poser`, { headers: entetes, data });
    if (r.ok()) poses.push(m);
  }
  expect(poses.length, poses.join(", ")).toBeGreaterThanOrEqual(6);
  await page.keyboard.press("Shift+Digit1");
  await expect(page.locator(".element.carte").first()).toBeVisible();
  await page.waitForTimeout(3000);
  // Les polices viennent du PC : sans elles, le texte tomberait sur une autre.
  const polices = await page.evaluate(async () => {
    await document.fonts.ready;
    return [...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family.replace(/["']/g, ""));
  });
  expect(polices.join(" ")).toContain("Instrument Sans");

  await page.getByTitle("Nouvelle section").click();
  await page.getByTitle("Nouveau document").click();
  await page.waitForTimeout(500);
  const fenetre = await reglages(page, "Général");
  for (const onglet of await fenetre.getByRole("tab").all()) {
    await onglet.click();
    await page.waitForTimeout(150);
  }
  expect(ailleurs).toEqual([]);
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("l'état tient dans la barre du haut", async ({ page }, info) => {
    await page.route("**/api/connexion", (r) => r.fulfill({ json: COUPE }));
    await page.goto("/#token=e2e");
    await expect(page.locator(".home").getByRole("button", { name: /^Sans Internet/ })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.locator(".new-project input").fill("Un nom de projet assez long");
    await page.locator(".new-project button").click();
    const etat = page.locator(".barre-haut").getByRole("button", { name: /^Sans Internet/ });
    await expect(etat).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.waitForTimeout(400);
    await page.screenshot({ path: info.outputPath(`${LOT}-hors-ligne-telephone.png`) });
    await etat.tap();
    await expect(page.getByRole("dialog", { name: "Sans Internet" })).toContainText("Marche encore");
  });
});
