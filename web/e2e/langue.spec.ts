import { expect, test } from "@playwright/test";

const ENTETES = { "x-binome-token": "e2e" };

// Le même moteur sert toute la suite : il finit en français, quoi qu'il arrive.
test.afterEach(async ({ request }) => {
  const reglages = await (await request.get("/api/settings", { headers: ENTETES })).json();
  const r = await request.put("/api/settings", { headers: ENTETES, data: { ...reglages, language: "fr" } });
  expect(r.ok()).toBe(true);
});

test("la langue se change dans les réglages, pour la page et pour le moteur", async ({ page }) => {
  await page.goto("/#token=e2e");
  await expect(page.locator("html")).toHaveAttribute("lang", "fr");
  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  const choix = page.getByLabel("Langue de Binome (language)");
  await expect(choix).toHaveValue("fr");
  await expect(page.getByText("La page se recharge.")).toBeVisible();

  await choix.selectOption("en");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  const refus = await page.request.put("/api/settings", {
    headers: ENTETES,
    data: { ...(await (await page.request.get("/api/settings", { headers: ENTETES })).json()), language: "tlh" },
  });
  expect(refus.status()).toBe(400);
  expect(await refus.text()).toContain("Binome doesn’t speak the language “tlh”.");
});

test.use({ viewport: { width: 1600, height: 1000 } });

test("les cartes livrées et leurs bibliothèques suivent la langue", async ({ page }) => {
  const outil = async (projet: { id: string; agents: { id: string }[] }, name: string, args: object) => {
    const r = await page.request.post(`/api/projects/${projet.id}/mcp?agent=${projet.agents[0].id}`, {
      headers: ENTETES,
      data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } },
    });
    const { result } = await r.json();
    expect(result.isError, result.content[0].text).toBeFalsy();
    return result.content[0].text as string;
  };
  const reglages = await (await page.request.get("/api/settings", { headers: ENTETES })).json();
  await page.request.put("/api/settings", { headers: ENTETES, data: { ...reglages, defaultHarness: "opencode", language: "fr" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Langues");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toHaveCount(1);
  const projet = (await (await page.request.get("/api/projects", { headers: ENTETES })).json()).find((p: { name: string }) => p.name === "Langues");

  // Posée en français, une carte change de langue avec Binome ; ses colonnes, écrites à la création, restent.
  await outil(projet, "creer_carte", { modele: "kanban", titre: "Tableau de bord", x: 0, y: 0 });
  const bord = page.frameLocator('iframe[title="Tableau de bord"]');
  await expect(bord.getByPlaceholder("Ajouter une tâche").first()).toBeVisible();
  await page.request.put("/api/settings", { headers: ENTETES, data: { ...reglages, defaultHarness: "opencode", language: "en" } });
  await page.reload();
  await expect(bord.locator("html")).toHaveAttribute("lang", "en");
  await expect(bord.getByPlaceholder("Add a task").first()).toBeVisible();
  await expect(bord.getByRole("heading", { name: /^À faire \d/ })).toBeVisible();

  // Posé en anglais : tout l'est. Les nombres et les erreurs viennent de la bibliothèque « donnees ».
  expect(await outil(projet, "creer_carte", { modele: "kanban", titre: "Board", x: 0, y: 420 })).toContain("Each task is a state key");
  await expect(page.frameLocator('iframe[title="Board"]').getByRole("heading", { name: /^To do \d/ })).toBeVisible();
  await outil(projet, "creer_carte", { modele: "graphique", titre: "Chart", x: 760, y: 0 });
  const graphique = page.frameLocator('iframe[title="Chart"]');
  await graphique.getByLabel("Paste data, with the column names on the first line.").fill("Month;Sales\nJanuary;1234.5\nFebruary;2000");
  await graphique.getByRole("button", { name: "Draw" }).click();
  await graphique.getByRole("button", { name: "Values" }).click();
  await expect(graphique.locator("tbody")).toContainText("1,234.5");
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/langue-${test.info().project.name}.png` });
});
