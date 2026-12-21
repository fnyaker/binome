import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.goto("/#token=e2e");
});

test("le thème choisi dans les réglages est gardé", async ({ page }) => {
  await page.getByTitle("Réglages").click();
  const dialog = page.getByRole("dialog", { name: "Réglages" });
  await dialog.locator("label", { hasText: "Thème" }).locator("select").selectOption("encre");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "encre");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "encre");
  // Les autres tests suivent le thème du navigateur : on revient à Système.
  await page.getByTitle("Réglages").click();
  await dialog.locator("label", { hasText: "Thème" }).locator("select").selectOption("system");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
});

test("le choix des conteneurs est gardé, avec les moteurs détectés", async ({ page }) => {
  await page.getByTitle("Réglages").click();
  const dialog = page.getByRole("dialog", { name: "Réglages" });
  const choix = dialog.locator("label", { hasText: "Conteneurs" }).locator("select");
  await expect(choix).toHaveValue("auto");
  await expect(choix.locator("option")).toHaveText([
    "Automatique (Podman, sinon Docker)",
    "Podman",
    "Docker",
    "Sur le PC, sans conteneur",
  ]);
  // Le faux podman de e2e/harnais est le moteur détecté.
  await expect(dialog.locator(".container-status")).toContainText(/Podman détecté : .*harnais\/podman/);

  await choix.selectOption("off");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.reload();
  await page.getByTitle("Réglages").click();
  await expect(choix).toHaveValue("off");
  // Les autres tests passent par le conteneur : on remet le choix automatique.
  await choix.selectOption("auto");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await expect(choix).toHaveValue("auto");
});

test("supprimer un projet demande la phrase de confirmation", async ({ page }) => {
  await page.locator(".new-project input").fill("Essai suppression");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await page.getByRole("button", { name: "← Projets" }).click();

  await page.getByTitle("Supprimer Essai suppression").click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.locator(".phrase")).toHaveText("supprimer essai");
  const confirm = dialog.getByRole("button", { name: "Supprimer le projet" });
  await dialog.getByLabel("Phrase de confirmation").fill("supprimer");
  await expect(confirm).toBeDisabled();
  await dialog.getByLabel("Phrase de confirmation").fill("Supprimer essai");
  await confirm.click();
  await expect(dialog).toBeHidden();
  await expect(page.locator(".projects")).not.toContainText("Essai suppression");
});

test("on supprime ce qu'on crée : section, sous-canevas", async ({ page }) => {
  await page.locator(".new-project input").fill("Ménage");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();

  await page.locator(".sidebar h3 button[title='Nouvelle section']").click();
  const head = page.locator(".section-head").first();
  await head.hover();
  await head.getByTitle(/Supprimer la section/).click();
  await expect(page.locator(".section")).toHaveCount(0);

  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  await expect(page.locator(".element.portal")).toHaveCount(1);
  const entry = page.locator(".tree li").nth(1);
  await entry.hover();
  await entry.getByTitle(/Supprimer/).click();
  await expect(page.locator(".element.portal")).toHaveCount(0);
  await expect(page.locator(".tree li")).toHaveCount(1);
});

test("un harness peut fournir plusieurs agents, renommés et réglés dans le projet", async ({ page }) => {
  // Réglages : opencode (le faux harness du PC isolé) devient le harness par défaut.
  await page.getByTitle("Réglages").click();
  const reglages = page.getByRole("dialog", { name: "Réglages" });
  await expect(reglages.getByText("Modèles locaux", { exact: true })).toHaveCount(0);
  await reglages.getByLabel("opencode par défaut").check();
  await expect(reglages.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");

  // Un nouveau projet reçoit l'agent « Assistant » de ce harness.
  await page.locator(".new-project input").fill("Agents");
  await page.locator(".new-project button").click();
  const agents = page.locator(".project-agents");
  await expect(agents).toContainText("Assistant");
  await expect(agents).toContainText("(par défaut)");

  // Réglages du projet : second agent du même harness.
  await page.getByTitle("Réglages du projet").click();
  const projet = page.getByRole("dialog", { name: "Réglages du projet" });
  await projet.getByLabel("Harness de l'agent").selectOption("opencode");
  await projet.getByRole("button", { name: "Ajouter un agent" }).click();
  const nom = projet.getByLabel("Nom de l'agent Assistant 2");
  await expect(nom).toBeVisible();
  await nom.fill("Critique");
  await nom.blur();
  await expect(projet.getByLabel("Nom de l'agent Critique")).toBeVisible();
  await projet.getByLabel("Modèle de Critique").selectOption({ label: "Fort" });

  // Un nom déjà pris (insensible à la casse) est refusé, sous le champ.
  const critique = projet.getByLabel("Nom de l'agent Critique");
  await critique.fill("assistant");
  await critique.blur();
  await expect(projet.locator(".error small")).toContainText("deux agents");
  await page.keyboard.press("Escape");

  await expect(agents).toContainText("Critique");
  await expect(agents).toContainText("Fort");
});
