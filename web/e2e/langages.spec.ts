// Les diagnostics dans la carte Code (docs/code.md § 6), avec un faux serveur
// de langage posé dans le projet : le réglage trouvé par la recherche, les
// lignes soulignées, la liste qui y mène, et le téléphone.

import { type Page, expect, test } from "@playwright/test";
import { chmodSync, copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { carte, entetes, projetAvecCode } from "./carte-code";
import { reglagesProjet } from "./rubriques";

const FAUX = join(import.meta.dirname, "harnais/langage/pylsp");
const TEXTE = "import os\n\nprint(ERREUR)\nAVIS = 1\n";

async function regler(page: Page, change: Record<string, unknown>) {
  const lus = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...lus, ...change } });
}

async function projet(page: Page, nom: string) {
  const travail = await projetAvecCode(page, nom, { "a.py": TEXTE });
  mkdirSync(join(travail, ".venv/bin"), { recursive: true });
  copyFileSync(FAUX, join(travail, ".venv/bin/pylsp"));
  chmodSync(join(travail, ".venv/bin/pylsp"), 0o755);
  return travail;
}

test.beforeEach(({ page }) => regler(page, { codeDiagnostics: false }));
test.afterEach(({ page }) => regler(page, { codeDiagnostics: false }));

test("les erreurs du code se voient une fois allumées", async ({ page }, info) => {
  const travail = await projet(page, `Diagnostics ${info.project.name}`);
  const c = carte(page);
  await c.getByRole("tab", { name: "Fichiers" }).click();
  await c.getByText("a.py", { exact: true }).click();
  await expect(c.locator(".cm-content")).toContainText("print(ERREUR)");
  await expect(c.getByRole("region", { name: "Diagnostics" })).toHaveCount(0);

  const reglages = await reglagesProjet(page, "Comportement");
  await reglages.getByRole("searchbox").fill("pyright");
  const case_ = reglages.getByRole("checkbox", { name: "Diagnostics du code" });
  await expect(case_).toBeVisible();
  await page.screenshot({ path: join(info.outputDir, "diagnostics-reglage.png") });
  await case_.check();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  const d = c.getByRole("region", { name: "Diagnostics" });
  await expect(d.getByRole("status")).toHaveText("1 erreur, 1 avertissement");
  await expect(c.locator(".cm-lintRange-error")).toHaveText("ERREUR");
  await expect(c.locator(".cm-lintRange-warning")).toHaveText("AVIS");
  await d.getByRole("button").first().click();
  await d.getByRole("button", { name: /Jamais utilisé/ }).click();
  await expect(c.locator(".cm-activeLine")).toHaveText("AVIS = 1");
  await page.screenshot({ path: join(info.outputDir, "diagnostics-liste.png") });

  // Un agent corrige : la carte suit.
  writeFileSync(join(travail, "a.py"), "print(1)\n");
  await expect(d.getByRole("status")).toHaveText("Rien à signaler");
  await expect(c.locator(".cm-lintRange")).toHaveCount(0);
  // Le serveur tombe : la raison se lit.
  writeFileSync(join(travail, "a.py"), "TOMBE\n");
  await expect(d.getByRole("status")).toHaveText("Le serveur de langage s'est arrêté : mémoire abîmée");
  await page.screenshot({ path: join(info.outputDir, "diagnostics-tombe.png") });
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la liste tient dans la largeur", async ({ page }, info) => {
    await regler(page, { codeDiagnostics: true });
    await page.setViewportSize({ width: 1280, height: 720 });
    await projet(page, `Diagnostics tél ${info.project.name}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
    await page.locator(".liste-cartes li").getByRole("button").first().tap();
    const c = page.locator(".code");
    await c.getByRole("tab", { name: "Fichiers" }).tap();
    await c.getByText("a.py", { exact: true }).tap();
    const d = c.getByRole("region", { name: "Diagnostics" });
    await expect(d.getByRole("status")).toHaveText("1 erreur, 1 avertissement");
    await d.getByRole("button").first().tap();
    await expect(d.getByRole("button", { name: /Nom inconnu/ })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.screenshot({ path: join(info.outputDir, "diagnostics-telephone.png") });
  });
});
