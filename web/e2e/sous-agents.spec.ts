import { expect, test } from "@playwright/test";

import { reglagesProjet } from "./rubriques";

// Agents dupliquables et sous-agents (voir docs/canevas-et-sous-agents.md).

test("un agent crée un sous-agent à partir d'un dupliquable", async ({ page }) => {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", {
    headers: entetes,
    data: { ...reglages, defaultHarness: "opencode" },
  });
  expect(res.ok()).toBeTruthy();
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Sous-agents");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");

  // Réglages du projet : « Assistant » devient dupliquable, un second agent s'ajoute.
  const projet = await reglagesProjet(page, "Agents");
  await projet.getByLabel("Assistant dupliquable").check();
  await projet.getByLabel("Harness de l'agent").selectOption("opencode");
  await projet.getByRole("button", { name: "Ajouter un agent" }).click();
  const nom = projet.getByLabel("Nom de l'agent Assistant 2");
  await nom.fill("Critique");
  await nom.blur();
  await expect(projet.getByLabel("Nom de l'agent Critique")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".project-agents")).toContainText("dupliquable");
  // Le moteur a reçu le nouveau nom : sinon le message irait à Assistant.
  await expect(page.locator(".project-agents")).toContainText("Critique");

  // Le second agent appelle l'outil `creer_sous_agent` (faux harness).
  // (Le faux harness lit `outil:` au début du message : la mention vient après.)
  await page.locator('textarea[aria-label="Message"]').fill(
    'outil:json creer_sous_agent {"base":"Assistant","mission":"Bonjour"} @Critique',
  );
  await page.locator('button[aria-label="Envoyer"]').click();

  // Le sous-agent apparaît en direct dans la barre latérale.
  const sous = page.locator(".project-agents li", { hasText: "Assistant 2" });
  await expect(sous.locator(".subagent")).toContainText("sous-agent de Critique");
  // Son nom se lit en entier, sur une ligne.
  const largeur = await sous.locator(".agent-name").evaluate((e) => [e.scrollWidth - e.clientWidth, e.getClientRects().length]);
  expect(largeur).toEqual([0, 1]);

  // Critique le tue : il disparaît de la barre latérale.
  await page.locator('textarea[aria-label="Message"]').fill(
    'outil:json tuer_sous_agent {"nom":"Assistant 2"} @Critique',
  );
  await page.locator('button[aria-label="Envoyer"]').click();
  await expect(page.locator(".project-agents li", { hasText: "Assistant 2" })).toHaveCount(0);
});

test("un agent pose une note sur le canevas par l'outil ajouter_note", async ({ page }) => {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Canevas des agents");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();

  await page.locator('textarea[aria-label="Message"]').fill(
    'outil:json ajouter_note {"texte":"Posée par l\'agent"}',
  );
  await page.locator('button[aria-label="Envoyer"]').click();
  // La note arrive en direct sur le canevas.
  await expect(page.getByPlaceholder("Écris une idée, une question, une hypothèse…")).toHaveValue("Posée par l'agent");
});
