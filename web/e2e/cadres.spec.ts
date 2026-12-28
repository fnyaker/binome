import { expect, test } from "@playwright/test";

import { carte, la, ligne, note, outil, projet, tirer } from "./reperes";

// Les cadres du canevas (docs/reperes.md § 3) : grouper, entrer, sortir, plier,
// déplacer, annuler ; à deux, et au téléphone.

test("grouper, déplacer, plier, annuler, au clavier et à la souris", async ({ page }) => {
  const agent = await projet(page, "Cadres");
  const [a, b] = [await note(page, agent, "Une", 0, 120), await note(page, agent, "Deux", 0, 300)];
  const c = await note(page, agent, "Dehors", 380, 120);
  await expect(page.locator(".element")).toHaveCount(3);
  await la(page, a).locator(".handle").click({ position: { x: 150, y: 10 } });
  await la(page, b).locator(".handle").click({ position: { x: 150, y: 10 }, modifiers: ["Shift"] });
  // Le titre a la main dans l'instant : sans quoi les premières lettres se perdent.
  const tenu = await page.evaluate(() => {
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "g", ctrlKey: true, bubbles: true, cancelable: true }));
    return document.activeElement!.getAttribute("aria-label");
  });
  expect(tenu).toBe("Titre du cadre");
  const cadre = page.locator(".cadre");
  await page.keyboard.type("Idées");
  await expect(cadre).toHaveAccessibleName("Cadre : Idées, 2 éléments");
  await page.keyboard.press("Enter");
  const f = (await cadre.getAttribute("data-id"))!;
  expect(await ligne(page, agent, a)).toContain(`dans le cadre ${f}`);

  // Le cadre emporte son contenu ; Ctrl+Z les ramène ensemble.
  await tirer(page, f, 40, 60);
  await expect.poll(() => ligne(page, agent, a)).toContain("en (40, 180)");
  await page.keyboard.press("Control+z");
  await expect.poll(() => ligne(page, agent, a)).toContain("en (0, 120)");
  expect(await ligne(page, agent, f)).toContain("en (-24, 52)");

  // Une note tirée dedans y entre : on voit où elle va tomber.
  await tirer(page, c, -340, 90, () => expect(cadre).toHaveClass(/cible/));
  await expect(cadre).not.toHaveClass(/cible/);
  await expect(cadre).toHaveAccessibleName("Cadre : Idées, 3 éléments");
  await tirer(page, c, 400, 0);
  await expect(cadre).toHaveAccessibleName("Cadre : Idées, 2 éléments");

  // Plié : son titre et combien il contient ; Tab saute ce qu'il cache.
  await cadre.getByRole("button", { name: "Plier le cadre" }).click();
  await expect(la(page, a)).toBeHidden();
  await expect(cadre).toContainText("2 éléments");
  await cadre.getByRole("button", { name: "Déplier le cadre" }).click();
  await expect(la(page, a)).toBeVisible();

  // Supprimer rend les notes au canevas ; avec son contenu, tout part.
  await cadre.getByRole("button", { name: "Actions du cadre" }).click();
  await page.getByRole("button", { name: "Supprimer le cadre" }).click();
  await expect(cadre).toHaveCount(0);
  await expect(page.locator(".element")).toHaveCount(3);
  await expect(page.getByText("Cadre supprimé, son contenu reste (2 éléments).")).toBeVisible();
  await page.keyboard.press("Control+z");
  await expect(cadre).toHaveAccessibleName("Cadre : Idées, 2 éléments");
  await cadre.locator(".handle").click({ button: "right", position: { x: 120, y: 5 } });
  await page.getByRole("menuitem", { name: "Supprimer avec son contenu" }).click();
  await expect(page.locator(".element")).toHaveCount(1);
  await page.getByRole("button", { name: "Annuler", exact: true }).first().click();
  await expect(page.locator(".element")).toHaveCount(3);
});

test("dans un cadre plié, une carte reste vivante ; copié, il garde son contenu", async ({ page }) => {
  const agent = await projet(page, "Vivante");
  const html = "<p id='n'>0</p>";
  const js = "let n = 0; binome.ecouter('tic', () => { document.getElementById('n').textContent = ++n; });";
  const k = await carte(page, agent, "Compteur", 0, 120, { ecoute: ["tic"] }, { html, js });
  const n = page.frameLocator(".element.carte iframe").first().locator("#n");
  await expect(n).toHaveText("0");
  const f = (await outil(page, agent, "creer_cadre", { titre: "Suivi", elements: [k] })).split(" ")[1];
  await outil(page, agent, "publier_evenement", { sujet: "tic", donnees: 1 });
  await expect(n).toHaveText("1");
  await la(page, f).getByRole("button", { name: "Plier le cadre" }).click();
  await expect(la(page, k)).toBeHidden();
  await outil(page, agent, "publier_evenement", { sujet: "tic", donnees: 2 });
  await la(page, f).getByRole("button", { name: "Déplier le cadre" }).click();
  // Ni rechargée, ni sourde.
  await expect(n).toHaveText("2");

  await la(page, f).locator(".handle").click({ position: { x: 200, y: 8 } });
  await page.keyboard.press("Control+d");
  await expect(page.locator(".cadre")).toHaveCount(2);
  await expect(page.locator(".element.carte")).toHaveCount(2);
  for (const c of await page.locator(".cadre").all()) await expect(c).toHaveAccessibleName("Cadre : Suivi, 1 élément");
});

test("à deux : l'un efface le cadre pendant que l'autre y dépose, rien ne se perd", async ({ page, context }) => {
  const agent = await projet(page, "À deux");
  const [a, b] = [await note(page, agent, "Une", 0, 120), await note(page, agent, "Autre", 420, 120)];
  const f = (await outil(page, agent, "creer_cadre", { titre: "Commun", elements: [a] })).split(" ")[1];
  const deux = await context.newPage();
  await deux.goto("/#token=e2e");
  await deux.goto(page.url());
  await expect(la(deux, f)).toBeVisible();
  await tirer(deux, b, -400, 40, async () => {
    await outil(page, agent, "modifier_cadre", { id: f, titre: "Renommé" });
    await la(page, f).locator(".handle").click({ position: { x: 150, y: 8 } });
    await page.keyboard.press("Delete");
    await expect(la(deux, f)).toHaveCount(0);
  });
  for (const p of [page, deux]) {
    await expect(p.locator(".element")).toHaveCount(2);
    await expect(la(p, b)).toBeVisible();
  }
  expect(await ligne(page, agent, b)).not.toContain("dans le cadre");
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la liste va cadre par cadre ; l'appuyer le plie", async ({ page }) => {
    const agent = await projet(page, "Poche");
    const [a, b] = [await note(page, agent, "Une", 0, 0), await note(page, agent, "Seule", 600, 0)];
    await outil(page, agent, "creer_cadre", { titre: "Idées", elements: [a] });
    await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
    const lignes = page.locator(".liste-cartes .liste-titre");
    await expect(lignes).toHaveText(["Idées", "Une", "Seule"]);
    const titre = page.getByRole("button", { name: /Idées/ });
    await titre.tap();
    await expect(lignes).toHaveText(["Idées", "Seule"]);
    await expect(titre).toHaveAttribute("aria-expanded", "false");
    await titre.tap();
    await page.getByRole("button", { name: /^Une/ }).tap();
    await expect(page.locator(".carte-rang")).toHaveText("1 / 2");
    // Sur le canevas, un appui choisit le cadre par son en-tête.
    await page.getByRole("button", { name: "Retour à la liste" }).tap();
    await page.locator(".barre-vues").getByRole("tab", { name: "Canevas" }).tap();
    await page.locator(".cadre .handle").tap({ position: { x: 100, y: 10 } });
    await expect(page.locator(".cadre")).toHaveClass(/selected/);
    await expect(la(page, b)).not.toHaveClass(/selected/);
  });
});
