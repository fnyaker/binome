import { type Page, expect, test } from "@playwright/test";

// Réseau filtré, coffre à secrets et journal d'audit (docs/securite.md), sur
// le vrai moteur avec le faux harness et le faux moteur de conteneurs ; le
// coffre est en mémoire (`BINOME_TROUSSEAU=memoire`, playwright.config.ts).

const agent = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']");
const entetes = { "x-binome-token": "e2e" };

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

async function projet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  if (reglages.defaultHarness !== "opencode") {
    const res = await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
    expect(res.ok()).toBeTruthy();
  }
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}

test("un domaine refusé se propose dans le fil, « Autoriser ce domaine » l'ouvre, le journal le garde", async ({ page }) => {
  await projet(page, "Réseau filtré");

  // Liste blanche par défaut : exemple.invalid n'est dans aucune liste cochée.
  await ecrire(page, "reseau:exemple.invalid:443");
  await expect(agent(page).locator(".md")).toHaveText("Réseau : HTTP/1.1 403 Forbidden", { timeout: 15_000 });
  const carte = page.locator(".permission-card[data-kind='network']");
  await expect(carte).toBeVisible();
  await expect(carte.locator(".permission-kind")).toHaveText("Accès réseau nouveau");
  await expect(carte.locator(".permission-title")).toHaveText("Accès réseau refusé : exemple.invalid");
  await carte.getByRole("button", { name: "Autoriser ce domaine" }).click();
  await expect(carte).toHaveCount(0);

  // Autorisé : le proxy laisse passer ; le domaine n'existe pas, d'où le 502.
  await ecrire(page, "reseau:exemple.invalid:443");
  await expect(agent(page).nth(1).locator(".md")).toContainText("Réseau : HTTP/1.1 502", { timeout: 15_000 });

  // Le journal d'audit, filtré sur le réseau.
  await page.getByRole("button", { name: "Journal d'audit" }).click();
  const journal = page.getByRole("dialog", { name: "Journal d'audit" });
  await journal.getByLabel("Sorte").selectOption("network");
  const lignes = journal.locator("tbody tr[data-kind='network']");
  await expect(lignes).toHaveCount(2);
  await expect(lignes.nth(0)).toContainText("autorisé par l'humain");
  await expect(lignes.nth(1)).toContainText("refusé");
  await expect(lignes.nth(1)).toContainText("exemple.invalid:443");
  await journal.getByLabel("Sorte").selectOption("approval");
  await expect(journal.locator("tbody tr[data-kind='approval']")).toHaveCount(2);
  await journal.getByLabel("Rechercher").fill("rien-de-tel");
  await journal.getByLabel("Rechercher").press("Enter");
  await expect(journal.locator("tbody")).toContainText("Rien ne correspond à ces filtres.");
});

test("un secret de la rubrique Secrets arrive à l'agent, masqué dans le fil", async ({ page }) => {
  await projet(page, "Secrets");
  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  const reglages = page.getByRole("dialog", { name: "Réglages" });
  const secrets = reglages.locator("section.secrets");
  await secrets.getByLabel("Nom du secret").fill("JETON_E2E");
  await secrets.getByLabel("Valeur du secret").fill("abc");
  await secrets.getByRole("button", { name: "Enregistrer le secret" }).click();
  await expect(secrets.getByRole("alert")).toContainText("au moins 4 caractères");
  await secrets.getByLabel("Valeur du secret").fill("valeur-tres-secrete");
  await secrets.getByRole("button", { name: "Enregistrer le secret" }).click();
  const ligne = secrets.locator("tr[data-secret='JETON_E2E']");
  await expect(ligne).toContainText("••••••••");
  await expect(secrets.getByLabel("Valeur du secret")).toHaveValue("");
  await expect(reglages).not.toContainText("valeur-tres-secrete");
  await page.keyboard.press("Escape");

  await ecrire(page, "env:JETON_E2E");
  await expect(agent(page).locator(".md")).toHaveText("Variable : [secret JETON_E2E]", { timeout: 15_000 });
  await expect(page.locator("body")).not.toContainText("valeur-tres-secrete");

  // Les autres tests gardent un coffre vide.
  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  await secrets.getByRole("button", { name: "Supprimer le secret JETON_E2E" }).click();
  await expect(ligne).toBeVisible();
  await secrets.getByRole("button", { name: "Supprimer pour de bon" }).click();
  await expect(reglages.locator("section.secrets")).toContainText("Aucun secret.");
});

test("la rubrique Réseau change le mode et les domaines aux trois niveaux", async ({ page }) => {
  await projet(page, "Réseau réglé");
  await page.getByTitle("Réglages du projet").click();
  const dialog = page.getByRole("dialog", { name: "Réglages du projet" });
  const mode = dialog.locator("tr[data-cle='network']");
  await expect(mode.locator(".chip")).toHaveText("hérité de l'application");
  await dialog.getByLabel("Réseau : listes cochées (Projet) : GitHub").check();
  await expect(dialog.locator("tr[data-cle='networkLists'] .chip")).toHaveText("remplacé");
  const domaines = dialog.getByLabel("Réseau : domaines autorisés (Projet)");
  await domaines.fill("pas un domaine/");
  await domaines.blur();
  await expect(dialog.locator("tr[data-cle='networkAllow'] [role='alert']")).toContainText("n'est pas un nom de domaine");
  await domaines.fill("*.Exemple.FR.");
  await domaines.blur();
  await expect(dialog.locator("tr[data-cle='networkAllow'] .chip")).toHaveText("remplacé");
  // L'agent hérite du projet.
  await dialog.getByLabel("Niveau des réglages").selectOption({ label: "l'agent Assistant" });
  await expect(dialog.locator("tr[data-cle='networkAllow'] .chip")).toHaveText("hérité du projet");
  await dialog.getByLabel("Réseau des conteneurs (Assistant)").selectOption("unlimited");
  await expect(mode.locator(".chip")).toHaveText("remplacé");
  const p = (await (await page.request.get("/api/projects", { headers: entetes })).json()).find(
    (x: { name: string }) => x.name === "Réseau réglé",
  );
  expect(p.networkLists).toEqual(["fournisseur", "github"]);
  expect(p.networkAllow).toEqual(["exemple.fr"]);
  expect(p.agents[0].network).toBe("unlimited");
});
