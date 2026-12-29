import { expect, test } from "@playwright/test";
import { join } from "node:path";

import { reglages as ouvrir, reglagesProjet } from "./rubriques";

test.beforeEach(async ({ page }) => {
  await page.goto("/#token=e2e");
});

test("le thème choisi dans les réglages est gardé", async ({ page }) => {
  const dialog = await ouvrir(page, "Général");
  await dialog.getByLabel("Thème").selectOption("encre");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "encre");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "encre");
  // Les autres tests suivent le thème du navigateur : on revient à Système.
  await ouvrir(page, "Général");
  await dialog.getByLabel("Thème").selectOption("system");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
});

test("le choix des conteneurs est gardé, avec les moteurs détectés", async ({ page }) => {
  const dialog = await ouvrir(page, "Sécurité et conteneurs");
  const choix = dialog.getByLabel("Conteneurs", { exact: true });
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
  await ouvrir(page, "Sécurité et conteneurs");
  await expect(choix).toHaveValue("off");
  // Les autres tests passent par le conteneur : on remet le choix automatique.
  await choix.selectOption("auto");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await expect(choix).toHaveValue("auto");
});

test("avec une deuxième machine, un harness et un agent choisissent où travailler", async ({ page }, info) => {
  // Une seule machine : rien à choisir.
  let dialog = await ouvrir(page, "Agents et modèles");
  await expect(dialog.getByLabel("Modèle de opencode")).toBeVisible();
  await expect(dialog.getByLabel("Machine de opencode")).toHaveCount(0);
  await page.keyboard.press("Escape");

  // Lue une fois : relayée à chaque demande, la réponse se perdrait quand la
  // page se recharge en plein milieu.
  const vu = await (await page.request.get("/api/harnesses", { headers: { "x-binome-token": "e2e" } })).json();
  const avecPc = { ...vu, machines: [{ nom: "pc", allumee: false }, ...vu.machines] };
  await page.route("**/api/harnesses", (route) => route.fulfill({ json: avecPc }));
  await page.reload();
  dialog = await ouvrir(page, "Agents et modèles");
  const duHarness = dialog.getByLabel("Machine de opencode");
  await expect(duHarness).toHaveValue("");
  await duHarness.selectOption({ label: "De préférence sur « pc » (éteinte)" });
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.reload();
  dialog = await ouvrir(page, "Agents et modèles");
  await expect(duHarness).toHaveValue("prefere:pc");
  await dialog.getByLabel("opencode par défaut").check();
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.keyboard.press("Escape");

  // Un agent suit son harness, et peut s'en écarter.
  await page.locator(".new-project input").fill("Machines");
  await page.locator(".new-project button").click();
  let projet = await reglagesProjet(page, "Agents");
  const deLAgent = projet.getByLabel("Machine de Assistant");
  await expect(deLAgent.locator("option").first()).toHaveText("Comme son harness (De préférence sur « pc » (éteinte))");
  await deLAgent.selectOption("seulement:serveur");
  await expect(projet.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.reload();
  projet = await reglagesProjet(page, "Agents");
  await expect(deLAgent).toHaveValue("seulement:serveur");
  await page.screenshot({ path: join(info.outputDir, "machine-agent.png") });
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "← Projets" }).click();

  dialog = await ouvrir(page, "Agents et modèles");
  await duHarness.selectOption("");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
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
  const reglages = await ouvrir(page, "Agents et modèles");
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
  const projet = await reglagesProjet(page, "Agents");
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

test("un agent se règle pour ses fils : combien à la fois, et quels efforts", async ({ page }) => {
  const entetes = { "x-binome-token": "e2e" };
  const actuels = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...actuels, defaultHarness: "opencode" } });
  await page.locator(".new-project input").fill("Fils réglés");
  await page.locator(".new-project button").click();
  await expect(page.locator(".project-agents")).toContainText("Assistant");
  const projet = await reglagesProjet(page, "Agents");

  const fils = projet.getByLabel("Travaux en parallèle de Assistant");
  await expect(fils).toHaveValue("");
  await expect(fils).toHaveAttribute("placeholder", "4 (par défaut)");
  await fils.fill("0");
  await fils.blur();
  await expect(fils).toHaveValue("1");

  const min = projet.getByLabel("Effort permis de Assistant, de");
  const max = projet.getByLabel("Effort permis de Assistant, à");
  const imposer = projet.getByLabel("Imposer la plage d'effort de Assistant");
  await expect(imposer).toBeDisabled();
  await max.selectOption({ label: "Bas" });
  await imposer.check();
  // Une borne qui passe l'autre l'emmène.
  await min.selectOption({ label: "Haut" });
  await expect(max).toHaveValue("haut");
  await expect(projet.getByText("Enregistré automatiquement.")).toBeVisible();

  // Tout est gardé, puis revient au défaut.
  await page.reload();
  const relu = await reglagesProjet(page, "Agents");
  await expect(fils).toHaveValue("1");
  await expect(min).toHaveValue("haut");
  await expect(imposer).toBeChecked();
  await fils.fill("");
  await fils.blur();
  await min.selectOption("");
  await max.selectOption("");
  await expect(imposer).toBeDisabled();
  await expect(imposer).not.toBeChecked();
  await expect(relu.getByText("Enregistré automatiquement.")).toBeVisible();
  await page.reload();
  await reglagesProjet(page, "Agents");
  await expect(fils).toHaveValue("");
  await expect(max).toHaveValue("");
});
