import { type Page, expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { projetAvecCode } from "./carte-code";

// Le mode tournoi (docs/tournoi.md) sur le vrai moteur : la même tâche à deux
// modèles, leur travail comparé, l'un gardé, puis annulé.

test.use({ viewport: { width: 1600, height: 1000 } });

const capture = async (page: Page, nom: string) => {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};

test("deux modèles font la même tâche, et l'humain garde un travail", async ({ page }) => {
  const travail = await projetAvecCode(page, "Tournoi", { "a.txt": "un\n" });
  const lire = () => readFileSync(join(travail, "a.txt"), "utf8");
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: "Poser Tournoi", exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const carte = page.locator(".tournoi");
  const lancer = carte.getByRole("button", { name: /^Lancer/ });
  await expect(lancer).toBeDisabled();
  await expect(carte.getByText("Écris d'abord la tâche.")).toBeVisible();

  // Deux modèles au moins ; un troisième s'ajoute et se retire.
  await expect(carte.getByRole("button", { name: "Retirer : modèle 1" })).toBeDisabled();
  await carte.getByRole("button", { name: "Ajouter un modèle" }).click();
  await expect(lancer).toHaveText("Lancer 3 modèles");
  await carte.getByRole("button", { name: "Retirer : modèle 3" }).click();
  await carte.getByLabel("La tâche").fill("code:ecrit a.txt deux\\n");
  await carte.getByLabel("Qui départage").selectOption("livre:departager");
  await expect(carte.getByRole("checkbox")).not.toBeChecked();
  await capture(page, "tournoi-preparer");
  await carte.getByLabel("Qui départage").selectOption("");

  // Ce qu'on prépare reste dans la carte. Un autre onglet le montre d'abord :
  // recharger dans l'instant couperait l'envoi au moteur, sur une machine lente.
  const autre = await page.context().newPage();
  await autre.goto("/#token=e2e");
  await expect(async () => {
    await autre.goto(page.url());
    await expect(autre.locator(".tournoi").getByLabel("La tâche")).toHaveValue("code:ecrit a.txt deux\\n", { timeout: 3000 });
  }).toPass();
  await autre.close();
  await page.reload();
  await expect(carte.getByLabel("La tâche")).toHaveValue("code:ecrit a.txt deux\\n");
  await lancer.click();

  const coureurs = carte.locator(".tournoi-coureur");
  await expect(coureurs).toHaveCount(2);
  await expect(carte.locator(".tournoi-coureur[data-etat='fini']")).toHaveCount(2, { timeout: 20_000 });
  await expect(coureurs.first().locator(".tournoi-fichiers")).toContainText("a.txt");
  expect(lire()).toBe("un\n");
  await capture(page, "tournoi-comparer");

  // La différence d'un fichier, chez l'un puis chez l'autre.
  await coureurs.first().locator(".code-ligne.sous").click();
  await expect(carte.locator(".diff-ligne.plus")).toContainText("deux");
  const memes = carte.getByRole("group", { name: "Le même fichier chez" }).getByRole("button");
  await memes.nth(1).click();
  await expect(memes.nth(1)).toHaveAttribute("aria-pressed", "true");
  await expect(carte.locator(".diff-ligne.plus")).toContainText("deux");
  await capture(page, "tournoi-difference");
  await carte.getByRole("button", { name: "Tous les modèles" }).click();

  await coureurs.nth(1).getByRole("button", { name: "Garder ce travail" }).click();
  await expect(coureurs.nth(1).getByText("Dans le projet")).toBeVisible();
  expect(lire()).toBe("deux\n");
  await capture(page, "tournoi-garde");
  await carte.getByRole("button", { name: "Annuler ce choix" }).click();
  await expect.poll(lire).toBe("un\n");

  await carte.getByRole("button", { name: "Effacer l'autre copie" }).click();
  await carte.getByRole("button", { name: "Effacer pour de bon" }).click();
  await expect(coureurs.first().getByRole("button", { name: "Garder ce travail" })).toHaveCount(0);

  // Un autre tournoi repart de la même tâche.
  await carte.getByRole("button", { name: "Nouveau tournoi" }).click();
  await expect(carte.getByLabel("La tâche")).toHaveValue("code:ecrit a.txt deux\\n");
  await carte.getByLabel("La tâche").fill("code:ecrit a.txt deux\\n\n\nattend jamais");
  await lancer.click();
  await expect(carte.locator(".tournoi-coureur[data-etat='court']")).toHaveCount(2);
  await capture(page, "tournoi-court");
  await carte.getByRole("button", { name: "Arrêter", exact: true }).click();
  await carte.getByRole("button", { name: "Arrêter le tournoi" }).click();
  await expect(carte.locator(".tournoi-coureur[data-etat='arrete']")).toHaveCount(2);
});

test("au téléphone, la carte se lit en une colonne", async ({ page }) => {
  await projetAvecCode(page, "Tournoi au téléphone", { "a.txt": "un\n" });
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: "Poser Tournoi", exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const carte = page.locator(".tournoi");
  await carte.getByLabel("La tâche").fill("code:ecrit a.txt deux\\n");
  await carte.getByRole("button", { name: /^Lancer/ }).click();
  await expect(carte.locator(".tournoi-coureur[data-etat='fini']")).toHaveCount(2, { timeout: 20_000 });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole("tab", { name: "Cartes" }).or(page.getByRole("button", { name: "Cartes", exact: true })).first().click();
  const liste = page.getByRole("button", { name: /Tournoi/ });
  if (!(await carte.isVisible())) await liste.last().click();
  await expect(carte.locator(".tournoi-coureur")).toHaveCount(2);
  expect(await carte.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
  await capture(page, "tournoi-telephone");
});
