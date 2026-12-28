import { type Browser, type Page, expect, test } from "@playwright/test";

/** Ouvre un onglet indépendant (contexte séparé = acteur distinct). */
async function onglet(browser: Browser, nom: string, erreurs: string[], chemin = "/") {
  // Même thème du navigateur que le projet en cours (Encre ou Papier).
  const colorScheme = test.info().project.use.colorScheme;
  const ctx = await browser.newContext({ viewport: { width: 1400, height: 850 }, colorScheme });
  const page = await ctx.newPage();
  page.on("console", (m) => m.type() === "error" && erreurs.push(`${nom} : ${m.text()}`));
  page.on("pageerror", (e) => erreurs.push(`${nom} : ${e.message}`));
  await page.goto("/#token=e2e");
  await page.locator(".me input").fill(nom);
  await page.locator(".me input").press("Tab");
  if (chemin !== "/") await page.goto(chemin);
  return page;
}

const valeurs = (p: Page) =>
  p.locator(".element textarea").evaluateAll((ts) => ts.map((t) => (t as HTMLTextAreaElement).value));

test("deux humains éditent le même projet en temps réel", async ({ browser }) => {
  const erreurs: string[] = [];
  const a = await onglet(browser, "Maître", erreurs);
  await a.locator(".new-project input").fill("Calcul quantique");
  await a.locator(".new-project button").click();
  await expect(a.locator(".status.online")).toBeVisible();
  const b = await onglet(browser, "Second", erreurs, `/${new URL(a.url()).search}`);
  await expect(b.locator(".status.online")).toBeVisible();

  // A pose une note ; B la voit.
  await a.locator(".viewport").dblclick({ position: { x: 300, y: 200 } });
  // La note prend le focus à l'image suivante : on attend avant de taper.
  await expect(a.locator(".element textarea").first()).toBeFocused();
  await a.keyboard.type("Hypothèse : la décohérence limite la profondeur");
  await expect.poll(() => valeurs(b)).toContain("Hypothèse : la décohérence limite la profondeur");

  // B déplace la note ; A voit la nouvelle position.
  const poignee = b.locator(".element .handle").first();
  const box = (await poignee.boundingBox())!;
  await b.mouse.move(box.x + 30, box.y + 8);
  await b.mouse.down();
  await b.mouse.move(box.x + 230, box.y + 158, { steps: 8 });
  await b.mouse.up();
  await expect(a.locator(".element").first()).toHaveAttribute("style", /translate\((3\d\d|4\d\d)px/);

  // A crée un sous-canevas, B le renomme, A le voit dans l'arbre.
  await a.getByRole("button", { name: "+ Sous-canevas" }).click();
  await b.locator(".element.portal .portal-body input").fill("Correction d'erreurs");
  await expect(a.locator(".tree button", { hasText: "Correction" })).toBeVisible();

  // Document partagé.
  await a.locator(".sidebar h3 button[title='Nouvelle section']").click();
  await a.locator(".section-head button").first().click();
  await a.locator(".doc-title").fill("Questions ouvertes");
  await a.locator(".doc-body").fill("1. Quel taux d'erreur par porte ?");
  await b.locator(".section li button", { hasText: "Questions ouvertes" }).click();
  await expect(b.locator(".doc-body")).toHaveValue(/taux d'erreur/);

  // Curseur de B visible chez A.
  await b.mouse.move(700, 500);
  await b.mouse.move(720, 520, { steps: 3 });
  await expect(a.locator(".cursor").first()).toBeVisible();

  // Persistance : après rechargement, tout est là.
  await a.reload();
  await expect(a.locator(".status.online")).toBeVisible();
  await expect.poll(() => valeurs(a)).toContain("Hypothèse : la décohérence limite la profondeur");

  expect(erreurs).toEqual([]);
  // Laissés ouverts, ces deux onglets ralentiraient toute la suite.
  await a.context().close();
  await b.context().close();
});
