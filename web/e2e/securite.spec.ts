import { type Page, expect, test } from "@playwright/test";

// Sécurité (docs/securite.md) : arrêt d'urgence et approbations, sur le vrai
// moteur avec le faux harness. Les réglages changés le sont au niveau du
// projet : les autres tests gardent ceux de l'application.

const agent = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']");

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

async function projet(page: Page, nom: string) {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  // Écrire les réglages seulement s'il le faut : un autre test peut les changer en même temps.
  if (reglages.defaultHarness !== "opencode") {
    const res = await page.request.put("/api/settings", {
      headers: entetes,
      data: { ...reglages, defaultHarness: "opencode" },
    });
    expect(res.ok()).toBeTruthy();
  }
  await page.goto("/#token=e2e");
  // Toujours visible, même sur la liste des projets.
  await expect(page.getByRole("button", { name: "Arrêt d'urgence" })).toBeVisible();
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}

test("l'arrêt d'urgence arrête l'agent en plein tour, par le bouton puis par le raccourci", async ({ page }) => {
  await projet(page, "Urgence");
  await ecrire(page, "fais-le lent");
  await expect(agent(page)).toHaveAttribute("data-status", "streaming", { timeout: 15_000 });

  await page.getByRole("button", { name: "Arrêt d'urgence" }).click();
  await expect(agent(page)).toHaveAttribute("data-status", "cancelled");
  await expect(page.locator(".emergency-report")).toHaveText("Arrêté : 1 agent, 0 conteneur.");
  await expect(page.locator(".system-text").last()).toContainText("Rien ne repart seul");
  await expect(page.locator(".agent-pill")).toHaveAttribute("data-state", "idle");

  // L'humain relance en écrivant ; le raccourci arrête de nouveau.
  await ecrire(page, "encore lent");
  await expect(agent(page).nth(1)).toHaveAttribute("data-status", "streaming", { timeout: 15_000 });
  await page.locator("textarea[aria-label='Message']").focus();
  await page.keyboard.press("Control+Shift+Backspace");
  await expect(agent(page).nth(1)).toHaveAttribute("data-status", "cancelled");
});

test("une suppression attend l'accord, et « la première fois » retient l'accord", async ({ page }) => {
  await projet(page, "Approbation");

  // L'agent ajoute une note, puis demande à la supprimer : une carte s'affiche.
  await ecrire(page, 'outil:json ajouter_note {"texte":"à garder","x":40,"y":40}');
  await expect(agent(page).locator(".md")).toContainText("ajoutée", { timeout: 15_000 });
  const reponse = (await agent(page).locator(".md").textContent()) ?? "";
  const id = /Note (\S+) ajoutée/.exec(reponse)![1];
  await expect(page.locator(".element.note")).toHaveCount(1);
  await ecrire(page, `outil:json supprimer_element {"id":"${id}"}`);
  const carte = page.locator(".permission-card[data-kind='delete']");
  await expect(carte).toBeVisible({ timeout: 15_000 });
  await expect(carte.locator(".permission-kind")).toHaveText("Suppression");
  await expect(carte.locator(".permission-title")).toHaveText(`Supprimer la note « à garder » (${id})`);
  await expect(carte.locator(".permission-remember")).toHaveCount(0);
  await carte.getByRole("button", { name: "Refuser" }).click();
  await expect(carte).toHaveCount(0);
  await expect(agent(page).nth(1).locator(".md")).toContainText("L'humain a refusé", { timeout: 15_000 });
  await expect(page.locator(".element.note")).toHaveCount(1);

  // Le projet remplace le réglage de l'application : « la première fois ».
  await page.getByTitle("Réglages du projet").click();
  const reglages = page.getByRole("dialog", { name: "Réglages du projet" });
  const ligne = reglages.locator("tr[data-cle='approvals.permission']");
  await expect(ligne.locator(".chip")).toHaveText("hérité de l'application (demander à chaque fois)");
  await reglages.getByLabel("Approbation : demandes du harness (Projet)").selectOption("first");
  await expect(ligne.locator(".chip")).toHaveText("remplacé");
  await page.keyboard.press("Escape");

  await ecrire(page, "demande la permission");
  const demande = page.locator(".permission-card[data-kind='permission']");
  await expect(demande).toBeVisible({ timeout: 15_000 });
  await expect(demande.locator(".permission-remember")).toHaveText("Ton accord sera retenu pour cet agent.");
  await demande.getByRole("button", { name: "Autoriser" }).click();
  await expect(agent(page).nth(2).locator(".md")).toContainText("Autorisé", { timeout: 15_000 });
  // Retenu : la demande suivante passe seule.
  await ecrire(page, "demande encore la permission");
  await expect(agent(page).nth(3).locator(".md")).toContainText("Autorisé", { timeout: 15_000 });
  await expect(page.locator(".permission-card")).toHaveCount(0);

  // « Hériter » rend le réglage de l'application.
  await page.getByTitle("Réglages du projet").click();
  await reglages.getByRole("button", { name: "Hériter : Approbation : demandes du harness (Projet)" }).click();
  await expect(ligne.locator(".chip")).toHaveText("hérité de l'application (demander à chaque fois)");
  // Un agent remplace le projet, puis en hérite de nouveau.
  await reglages.getByLabel("Niveau des réglages").selectOption({ label: "Agent Assistant" });
  const memoire = reglages.locator("tr[data-cle='memory']");
  await expect(memoire.locator(".chip")).toHaveText("hérité de l'application (automatique (4 Go))");
  await reglages.getByLabel("Mémoire par conteneur (Mo) (Assistant)").selectOption("none");
  await expect(memoire.locator(".chip")).toHaveText("remplacé");
  await reglages.getByRole("button", { name: "Hériter : Mémoire par conteneur (Mo) (Assistant)" }).click();
  await expect(memoire.locator(".chip")).toHaveText("hérité de l'application (automatique (4 Go))");
  await expect
    .poll(async () => {
      const liste = await (await page.request.get("/api/projects", { headers: { "x-binome-token": "e2e" } })).json();
      const p = liste.find((p: { name: string }) => p.name === "Approbation");
      return "approvals" in p || "memory" in p.agents[0];
    })
    .toBe(false);
});
