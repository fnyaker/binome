// Récupérer et signer, dans l'onglet Git de la carte Code (docs/code.md § 4).
// Le distant est un dépôt de ce PC, joint par un faux client SSH.

import { expect, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { carte, entetes, projetAvecCode } from "./carte-code";
import { reglages, reglagesProjet } from "./rubriques";

const git = (dossier: string, ...args: string[]) =>
  execFileSync("git", ["-c", "user.name=Lou", "-c", "user.email=lou@exemple.fr", ...args], { cwd: dossier, encoding: "utf8" }).trim();

/** Un distant vide, et de quoi y pousser comme quelqu'un d'autre. */
function distant() {
  const dossier = mkdtempSync(join(tmpdir(), "binome-e2e-git-"));
  const nu = join(dossier, "projet.git");
  git(dossier, "init", "-q", "--bare", "-b", "main", nu);
  const pousser = (nom: string, texte: string) => {
    const clone = mkdtempSync(join(dossier, "clone-"));
    git(dossier, "clone", "-q", nu, clone);
    writeFileSync(join(clone, nom), texte);
    git(clone, "add", ".");
    git(clone, "commit", "-qm", `Ajoute ${nom}`);
    git(clone, "push", "-q");
  };
  return { adresse: `lou@exemple.fr:${nu}`, pousser };
}

test.beforeEach(async ({ page }) => {
  const lus = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const gitIdentity = { name: "Camille", email: "camille@exemple.fr" };
  await page.request.put("/api/settings", { headers: entetes, data: { ...lus, gitIdentity } });
});

test("récupérer avance la branche, et une divergence se confie", async ({ page }, info) => {
  const d = distant();
  const travail = await projetAvecCode(page, `Récupérer ${info.project.name}`, { "a.txt": "un\n" });
  const c = carte(page);
  await c.getByRole("tab", { name: "Git", exact: true }).click();
  await c.getByRole("button", { name: "Créer le dépôt" }).click();
  await c.getByLabel("Message du commit").fill("Premier");
  await c.getByRole("button", { name: "Commiter 1 fichier" }).click();
  await expect(c.locator(".code-version")).toContainText("Premier");
  await expect(c.getByRole("button", { name: "Récupérer", exact: true })).toHaveCount(0);
  await c.getByRole("button", { name: "Pousser" }).click();
  await c.getByLabel("Où pousser").fill(d.adresse);
  await c.getByRole("button", { name: "Pousser" }).click();
  await expect(c.locator(".git-pousser")).toContainText("À jour avec origin");

  // Regarder compte, sans toucher aux fichiers.
  d.pousser("b.txt", "b\n");
  await c.getByRole("button", { name: "Regarder s'il y a du neuf à récupérer" }).click();
  await expect(c.locator(".git-pousser")).toContainText("1 commit à récupérer");
  // Un fichier pas encore commité serait écrasé : refusé, et nommé.
  writeFileSync(join(travail, "b.txt"), "à moi");
  await c.getByRole("button", { name: "Récupérer", exact: true }).click();
  await expect(c).toContainText("Récupérer écraserait ce que tu n'as pas encore commité : b.txt");
  await page.screenshot({ path: join(info.outputDir, "git-refus.png") });
  execFileSync("rm", [join(travail, "b.txt")]);
  await c.getByRole("button", { name: "Récupérer", exact: true }).click();
  await expect(c.locator(".git-pousser")).toContainText("À jour avec origin");
  await expect(c.locator(".code-version").first()).toContainText("Ajoute b.txt");

  // Chacun avance de son côté.
  d.pousser("c.txt", "c\n");
  writeFileSync(join(travail, "d.txt"), "d\n");
  await c.getByLabel("Message du commit").fill("Le mien");
  await c.getByRole("button", { name: "Commiter 1 fichier" }).click();
  await c.getByRole("button", { name: "Récupérer", exact: true }).click();
  await expect(c.locator(".git-divergence")).toContainText("Les deux ont avancé");
  await expect(c.getByRole("button", { name: "Pousser", exact: true })).toHaveCount(0);
  await page.screenshot({ path: join(info.outputDir, "git-divergence.png") });
  await c.getByRole("button", { name: /Confier la fusion/ }).click();
  await expect(page.locator(".chat-message").last()).toContainText("Fusionne « origin/main » dans « main »");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole("tab", { name: "Cartes" }).click();
  await page.locator(".liste-cartes button").first().click();
  await expect(page.locator(".git-divergence")).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.screenshot({ path: join(info.outputDir, "git-telephone.png") });
});

test("l'auteur des commits se change au moment de commiter et dans les réglages", async ({ page }, info) => {
  await projetAvecCode(page, `Signer ${info.project.name}`, { "a.txt": "un\n" });
  const c = carte(page);
  await c.getByRole("tab", { name: "Git", exact: true }).click();
  await c.getByRole("button", { name: "Créer le dépôt" }).click();
  await expect(c.locator(".git-signe")).toContainText("Signé Camille (camille@exemple.fr)");
  await c.getByRole("button", { name: "Changer" }).click();
  await expect(c.getByLabel("Ton nom")).toHaveValue("Camille");
  await c.getByLabel("Ton nom").fill("Camille au travail");
  await c.getByLabel("Pour ce projet seulement").check();
  await c.getByLabel("Message du commit").fill("Premier");
  await page.screenshot({ path: join(info.outputDir, "git-auteur.png") });
  await c.getByRole("button", { name: "Commiter 1 fichier" }).click();
  await expect(c.locator(".code-version")).toContainText("Camille au travail");
  const lire = async () => (await (await page.request.get("/api/settings", { headers: entetes })).json()).gitIdentity;
  expect(await lire()).toEqual({ name: "Camille", email: "camille@exemple.fr" });

  const projet = await reglagesProjet(page, "Comportement");
  const ligne = projet.locator('[data-cle="gitIdentity"]');
  await expect(ligne.getByLabel("Nom de l'auteur")).toHaveValue("Camille au travail");
  await ligne.scrollIntoViewIfNeeded();
  await page.screenshot({ path: join(info.outputDir, "reglage-auteur-projet.png") });
  await ligne.getByRole("button", { name: /^Hériter/ }).click();
  await expect(ligne.getByLabel("Nom de l'auteur")).toHaveValue("Camille");
  await page.keyboard.press("Escape");

  const app = await reglages(page, "Code et terminal");
  await page.screenshot({ path: join(info.outputDir, "reglages-code.png") });
  await app.getByLabel("Nom de l'auteur").fill("");
  await app.getByLabel("Adresse de l'auteur").fill("");
  await app.getByLabel("Adresse de l'auteur").blur();
  await expect.poll(lire).toBeUndefined();
});
