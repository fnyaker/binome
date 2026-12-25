import { type Page, expect, test } from "@playwright/test";

// Le canevas et ses commandes : une barre d'une ligne à toute largeur, un
// nouvel élément posé à côté des autres, la suppression d'un document confirmée.

async function nouveauProjet(page: Page, nom: string) {
  const headers = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers })).json();
  await page.request.put("/api/settings", { headers, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}
const boites = (page: Page) =>
  page
    .locator(".element")
    .evaluateAll((l) => l.map((e) => e.getBoundingClientRect()).map((r) => [r.left, r.top, r.right, r.bottom]));

test("la barre tient sur une ligne et les commandes dans la vue, à toute largeur", async ({ page }) => {
  await nouveauProjet(page, "Largeurs");
  // Un second agent : le choix de l'agent prend de la place aussi.
  await page.getByTitle("Réglages du projet").click();
  await page.getByLabel("Harness de l'agent").selectOption("opencode");
  await page.getByRole("dialog").getByRole("button", { name: "Ajouter un agent" }).click();
  await expect(page.getByLabel("Nom de l'agent Assistant 2")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByLabel("Agent à notifier")).toBeVisible();
  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  await page
    .locator(".element.portal")
    .getByLabel("Nom du sous-canevas")
    .fill("Un nom de sous-canevas vraiment très long");
  await page.locator(".element.portal").getByRole("button", { name: "Entrer" }).click();
  for (const largeur of [360, 500, 700, 800, 900, 1024, 1100, 1280, 1440, 1600]) {
    await page.setViewportSize({ width: largeur, height: 800 });
    if (largeur <= 760) await page.getByRole("tab", { name: "Canevas" }).click();
    await expect(page.locator(".canevas-barre")).toBeVisible();
    const soucis = await page.evaluate(() => {
      const zone = document.querySelector(".canvas-area")!.getBoundingClientRect();
      const barre = document.querySelector(".canevas-barre")!.getBoundingClientRect();
      const visibles = [...document.querySelectorAll(".canevas-barre > *, .dock button, .canevas-bas .commandes")]
        .map((e) => ({ nom: e.getAttribute("aria-label") ?? e.className, r: e.getBoundingClientRect() }))
        .filter(({ r }) => r.width > 0);
      return [
        ...(barre.height > 53 ? ["la barre a plus d'une ligne"] : []),
        ...visibles
          .filter(({ r }) => r.left < zone.left - 1 || r.right > zone.right + 1)
          .map(({ nom }) => `déborde : ${nom}`),
        ...visibles.flatMap((a, i) =>
          visibles
            .slice(0, i)
            .filter(
              (b) =>
                a.r.left < b.r.right - 1 &&
                b.r.left < a.r.right - 1 &&
                a.r.top < b.r.bottom - 1 &&
                b.r.top < a.r.bottom - 1,
            )
            .map((b) => `${a.nom} couvre ${b.nom}`),
        ),
      ];
    });
    expect(soucis, `à ${largeur} px`).toEqual([]);
  }
});

test("de nouveaux éléments se posent côte à côte, et une suppression s'annule", async ({ page }) => {
  await nouveauProjet(page, "Côte à côte");
  await page.getByRole("button", { name: "Écrire une note" }).click();
  await expect(page.locator(".element.note textarea")).toBeFocused();
  await page.getByRole("button", { name: "+ Note" }).click();
  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  await expect(page.locator(".element")).toHaveCount(3);
  await expect(page.locator(".element.portal")).toContainText("0 élément");
  const l = await boites(page);
  for (const [i, a] of l.entries())
    for (const b of l.slice(0, i)) expect(a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]).toBe(false);

  // Des gestes rapprochés ne font qu'une étape d'annulation (sync.ts).
  await page.waitForTimeout(900);
  await page.locator(".element.note").first().hover();
  await page.locator(".element.note").first().getByRole("button", { name: "Supprimer" }).click();
  await expect(page.locator(".element")).toHaveCount(2);
  await page.getByRole("button", { name: "Annuler", exact: true }).click();
  await expect(page.locator(".element")).toHaveCount(3);
});

test("supprimer un document demande confirmation dans l'application", async ({ page }) => {
  await nouveauProjet(page, "Document");
  page.on("dialog", () => expect("une fenêtre du navigateur").toBe("absente"));
  await page.getByTitle("Nouvelle section").click();
  await page.getByTitle("Nouveau document").click();
  await page.locator(".doc-title").fill("Hypothèses");
  await page.locator(".doc-body").fill("deux mots");
  await page.getByRole("button", { name: "Supprimer le document" }).click();
  const fenetre = page.getByRole("dialog", { name: "Supprimer le document ?" });
  await expect(fenetre).toContainText("« Hypothèses » · 2 mots");
  await expect(fenetre.getByRole("button", { name: "Annuler" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.locator(".doc-body")).toHaveValue("deux mots");
  await page.getByRole("button", { name: "Supprimer le document" }).click();
  await fenetre.getByRole("button", { name: "Supprimer" }).click();
  await expect(page.locator(".doc-panel")).toHaveCount(0);
});

test("une carte étroite range ses actions dans un menu, et une page simple a une marge", async ({ page }) => {
  await nouveauProjet(page, "Étroite");
  await page.getByRole("button", { name: "+ Carte" }).click();
  const editeur = page.getByRole("dialog");
  await editeur.locator(".zone-code[data-langue='html'][data-pret] .cm-content").click();
  await page.keyboard.type("<p id='p'>bonjour</p>");
  await editeur.getByRole("button", { name: "Appliquer" }).click();
  await expect(editeur.getByRole("status")).toHaveText("Appliqué.");
  await editeur.getByRole("button", { name: "Fermer" }).first().click();
  const carte = page.locator(".element.carte");
  expect(
    await page
      .frameLocator(".element.carte iframe")
      .locator("body")
      .evaluate((b) => getComputedStyle(b).marginLeft),
  ).toBe("16px");
  await expect(carte.locator(".carte-marques")).toHaveCount(0);

  await expect(carte.getByRole("button", { name: "Code" })).toBeVisible();
  const coin = (await carte.locator(".resize").boundingBox())!;
  await page.mouse.move(coin.x + 10, coin.y + 10);
  await page.mouse.down();
  await page.mouse.move(coin.x - 150, coin.y + 10, { steps: 40 });
  await page.mouse.up();
  await expect(carte.getByRole("button", { name: "Code" })).toHaveCount(0);
  await carte.getByRole("button", { name: "Actions" }).click();
  await page.keyboard.press("Escape");
  await expect(carte.getByRole("button", { name: "Code" })).toHaveCount(0);
  await carte.getByRole("button", { name: "Actions" }).click();
  await carte.getByRole("button", { name: "Code" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
});
