import { type Page, expect, test } from "@playwright/test";

// Un projet se rouvre là où on l'a laissé, se lit et se commence sans détour.

async function projet(page: Page, nom: string, harness: string | null = "opencode") {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: harness } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

test("recharger rouvre le même canevas et le même document, l'onglet porte le nom du projet", async ({ page }) => {
  await projet(page, "Robot");
  await expect(page).toHaveTitle("Robot · Binome");
  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  await page.getByRole("textbox", { name: "Nom du sous-canevas" }).fill("Moteurs");
  await page.getByRole("button", { name: "Entrer" }).click();
  await page.getByTitle("Nouvelle section").click();
  await page.getByTitle("Nouveau document").click();
  await page.locator(".doc-title").fill("Plan");
  await page.locator(".doc-body").fill("# But\n\n- [x] un");
  await expect(page.locator(".tree .active")).toHaveText("Moteurs");
  await page.reload();
  await expect(page.locator(".tree .active")).toHaveText("Moteurs");
  await expect(page.locator(".doc-title")).toHaveValue("Plan");

  // Le document se lit mis en forme, et s'en souvient.
  await page.getByRole("button", { name: "Lire le document mis en forme" }).click();
  await expect(page.locator(".doc-lecture .titre-1")).toHaveText("But");
  await page.reload();
  await expect(page.locator(".doc-lecture .titre-1")).toHaveText("But");
  await page.getByRole("button", { name: "Modifier le document" }).click();
  await expect(page.locator(".doc-body")).toHaveValue("# But\n\n- [x] un");

  await page.getByRole("button", { name: "← Projets" }).click();
  await expect(page).toHaveTitle("Binome");
});

test("un projet sans agent en reçoit un d'un clic, prêt à écrire", async ({ page }) => {
  await projet(page, "Sans agent", null);
  await page.locator(".sans-agent").getByRole("button", { name: "opencode" }).click();
  await expect(page.locator(".project-agents .agent-name")).toHaveText("Assistant");
  await expect(page.locator(".chat-text")).toBeFocused();
  // L'agent et l'humain ne portent pas la même couleur.
  const couleur = (s: string) => page.locator(s).first().evaluate((e) => getComputedStyle(e).backgroundColor);
  expect(await couleur(".project-agents .dot")).not.toBe(await couleur(".peers .dot"));
});

test("un document ouvert à côté ne coupe pas les commandes de la vue", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await projet(page, "Zoom");
  await page.getByTitle("Nouvelle section").click();
  await page.getByTitle("Nouveau document").click();
  const aire = (await page.locator(".canvas-area").boundingBox())!;
  for (const s of [".dock", ".canevas-bas .zoom"]) {
    const b = (await page.locator(s).boundingBox())!;
    expect(b.x, s).toBeGreaterThanOrEqual(aire.x);
    expect(b.x + b.width, s).toBeLessThanOrEqual(aire.x + aire.width);
  }
  await page.getByRole("button", { name: "Tout voir" }).click();
});

test("au téléphone, les noms des outils ne se chevauchent pas", async ({ page }) => {
  await projet(page, "Outils");
  await page.setViewportSize({ width: 360, height: 780 });
  await page.getByRole("tab", { name: "Canevas" }).click();
  const debords = await page
    .locator(".dock button")
    .evaluateAll((l) => l.filter((b) => b.scrollWidth > b.clientWidth + 1).map((b) => b.textContent));
  expect(debords).toEqual([]);
});
