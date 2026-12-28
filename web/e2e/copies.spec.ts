import { type Page, expect, test } from "@playwright/test";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { carte, envoyer, projetAvecCode } from "./carte-code";

// Les copies de travail (docs/copies.md) sur le vrai moteur : l'humain donne
// sa copie à l'agent, relit ce qui revient, le reprend, l'annule.

test.use({ viewport: { width: 1600, height: 1000 } });

const capture = async (page: Page, nom: string) => {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};
const onglet = (page: Page, nom: RegExp) => carte(page).getByRole("tab", { name: nom });
const copie = (page: Page) => carte(page).locator(".code-version");

/** Depuis le guide de l'onglet vide : le réglage s'ouvre au bon endroit. */
async function donnerSaCopie(page: Page) {
  await onglet(page, /Copies/).click();
  await expect(carte(page).getByText("Les agents travaillent tous dans le dossier du projet.")).toBeVisible();
  await capture(page, "copies-guide");
  await carte(page).getByRole("button", { name: "Régler les copies" }).click();
  const choix = page.getByRole("dialog").getByLabel("Dossier de travail des agents (projet)");
  await expect(choix).toBeInViewport();
  await choix.selectOption("copy");
  await expect(page.getByRole("dialog").getByText("Enregistré automatiquement.")).toBeVisible();
  await capture(page, "copies-reglage");
  await page.keyboard.press("Escape");
  await expect(carte(page).getByText("Aucune copie pour l'instant.")).toBeVisible();
}

test("le travail d'un agent attend dans sa copie, se reprend et s'annule", async ({ page }) => {
  const travail = await projetAvecCode(page, "Copies reprises", { "a.txt": "un\n", "src/b.txt": "b\n" });
  const lire = (f: string) => readFileSync(join(travail, f), "utf8");
  await donnerSaCopie(page);
  await envoyer(page, "code:ecrit a.txt deux\\n\necrit src/neuf.txt neuf\\n");
  await expect(copie(page).locator(".code-mention")).toHaveText("À relire");
  await expect(onglet(page, /Copies/)).toContainText("1");
  expect(lire("a.txt")).toBe("un\n");
  expect(existsSync(join(travail, "src/neuf.txt"))).toBe(false);

  // Un fichier d'abord, relu avant.
  await copie(page).locator(".code-ligne.sous", { hasText: "a.txt" }).click();
  await expect(carte(page).locator(".diff-ligne.plus")).toContainText("deux");
  await capture(page, "copies-difference");
  await carte(page).getByRole("button", { name: "Reprendre ce fichier" }).click();
  await expect.poll(() => lire("a.txt")).toBe("deux\n");
  await expect(copie(page).locator(".code-ligne.sous")).toHaveCount(1);

  // Puis le reste, annulé d'un clic : il revient à relire.
  await copie(page).getByRole("button", { name: "Tout reprendre" }).click();
  await expect.poll(() => existsSync(join(travail, "src/neuf.txt"))).toBe(true);
  await expect(copie(page).locator(".code-mention")).toHaveText("Rien de neuf");
  await capture(page, "copies-reprise");
  await carte(page).locator(".code-avis").getByRole("button", { name: "Annuler" }).click();
  await expect.poll(() => existsSync(join(travail, "src/neuf.txt"))).toBe(false);
  expect(lire("a.txt")).toBe("deux\n");
});

test("un conflit se marque dans la copie et se confie à l'agent, puis la copie s'efface", async ({ page }) => {
  const travail = await projetAvecCode(page, "Copies en conflit", { "a.txt": "un\n" });
  await donnerSaCopie(page);
  await envoyer(page, "code:ecrit a.txt de lui\\n");
  await expect(copie(page).locator(".code-mention")).toHaveText("À relire");
  writeFileSync(join(travail, "a.txt"), "de moi\n");
  await expect(copie(page)).toContainText("1 fichier du projet a changé depuis.");
  await copie(page).getByRole("button", { name: "Tout reprendre" }).click();
  await expect(carte(page).getByRole("alert")).toContainText("a.txt");
  await capture(page, "copies-conflit");
  await copie(page).getByRole("button", { name: "Mettre à jour" }).click();
  const avis = carte(page).locator(".code-avis");
  await expect(avis).toContainText("Conflits marqués dans a.txt.");
  await avis.getByRole("button", { name: "Les confier à Assistant" }).click();
  await expect(page.locator("article.chat-message").filter({ hasText: "Règle les conflits marqués dans : a.txt." })).not.toHaveCount(0);

  await expect(copie(page).getByRole("button", { name: "Effacer la copie" })).toBeEnabled();
  await copie(page).getByRole("button", { name: "Effacer la copie" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Effacer" }).click();
  await expect(copie(page)).toHaveCount(0);
  expect(readFileSync(join(travail, "a.txt"), "utf8")).toBe("de moi\n");
});

test("sur téléphone : la copie, puis le fichier, puis retour", async ({ browser }) => {
  const contexte = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await contexte.newPage();
  await projetAvecCode(page, "Copies au doigt", { "a.txt": "un\n" });
  await donnerSaCopie(page);
  await envoyer(page, "code:ecrit a.txt deux\\n\necrit b.txt b\\n");
  await expect(copie(page).locator(".code-mention")).toHaveText("À relire");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole("tab", { name: "Cartes" }).click();
  await page.locator(".liste-cartes button").first().click();
  await expect(page.getByRole("tab", { name: "Git", exact: true })).toBeInViewport({ ratio: 1 });
  await expect(page.getByRole("button", { name: "Suivre" })).toBeInViewport({ ratio: 1 });
  await capture(page, "copies-telephone");
  await page.locator(".code-ligne.sous", { hasText: "a.txt" }).click();
  await expect(page.locator(".diff-ligne.plus")).toContainText("deux");
  await expect(page.getByRole("button", { name: "Reprendre ce fichier" })).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await capture(page, "copies-telephone-fichier");
  await page.getByRole("button", { name: "Fermer le fichier" }).click();
  await expect(page.locator(".code-version")).toBeVisible();
  await contexte.close();
});
