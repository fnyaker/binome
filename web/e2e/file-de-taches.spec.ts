import { type Page, expect, test } from "@playwright/test";

// La file de tâches (docs/file-de-taches.md) : l'humain remplit la colonne, un
// agent prend une tâche, la rend, et la carte le montre.

test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

test("une tâche va à l'agent libre, qui la rend et prend la suivante", async ({ page }, info) => {
  await nouveauProjet(page, "File");
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: "Poser File de tâches", exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const k = page.frameLocator('.element.carte iframe[title="File de tâches"]');
  const colonne = (nom: string) => k.getByRole("region", { name: nom, exact: true });
  await expect(colonne("À faire")).toContainText("Donne aux agents libres");
  await expect(colonne("À faire")).toContainText("chaque agent libre en prend une");

  const champ = k.getByLabel("Ajouter une tâche dans « À faire »");
  await champ.fill("Premier essai");
  await champ.press("Enter");
  // Le faux harness répond sans rendre la tâche : l'agent la garde.
  const premier = colonne("En cours").locator(".tache", { hasText: "Premier essai" });
  await expect(premier).toContainText("s'est arrêté sans la rendre");
  await champ.fill("Second essai");
  await champ.press("Enter");
  await expect(colonne("À faire").locator(".tache")).toHaveText(["Second essai"]);

  // Le fil dit la tâche ; ce que la carte explique à l'agent se déplie.
  const consigne = page.locator(".system-text details").first();
  await expect(consigne.getByText(/appelle finir_tache/)).toBeHidden();
  await consigne.locator("summary").click();
  await expect(consigne.getByText(/appelle finir_tache/)).toBeVisible();

  // L'humain lui répond, et il la rend.
  const saisie = page.locator(".chat-panel textarea").first();
  await saisie.fill('outil:json finir_tache {"resultat":"Tout marche."}');
  await saisie.press("Enter");
  await expect(colonne("Fait").locator(".tache")).toContainText("Tout marche.");
  await expect(colonne("En cours").locator(".tache")).toContainText("Second essai");
  await info.attach("file", { body: await page.screenshot(), contentType: "image/png" });
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/file-${info.project.name}.png` });

  // Les réglages ne montrent que ce qui sert à chaque colonne.
  await page.locator(".element.carte").getByRole("button", { name: "Réglages" }).click();
  const d = page.getByRole("dialog");
  await expect(d.getByLabel("Rôle, ligne 1")).toHaveCount(0);
  await d.getByLabel("Rôle, ligne 2").selectOption("Testeur");
  await expect(d.getByLabel("Agent, ligne 2")).toHaveCount(0);
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/file-reglages-${info.project.name}.png` });
  await d.getByRole("button", { name: "Appliquer" }).click();
  await expect(d.getByRole("status")).toHaveText("Appliqué.");
  await page.keyboard.press("Escape");
  await expect(colonne("À faire")).toContainText("Donne aux agents libres : Testeur");
});
