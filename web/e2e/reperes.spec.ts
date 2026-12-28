import { expect, test } from "@playwright/test";

import { carte, la, ligne, note, outil, projet, tirer } from "./reperes";

// Se repérer (docs/reperes.md § 2, 4 et 7) : minicarte, signets, rangement,
// liens, agents au travail, et le canevas au clavier.

const options = (page: import("@playwright/test").Page) => page.getByRole("button", { name: "Options du canevas" }).click();

test("la minicarte montre la vue, la déplace, et se retient", async ({ page }) => {
  const agent = await projet(page, "Minicarte");
  await note(page, agent, "Ici", 0, 0);
  const bouton = page.getByRole("button", { name: "Minicarte" });
  const mini = page.getByRole("application", { name: /^Minicarte/ });
  await expect(page.locator(".element")).toHaveCount(1);
  await expect(bouton).toBeDisabled();
  const loin = await note(page, agent, "Loin", 3000, 1500);
  await bouton.click();
  await expect(mini).toBeVisible();
  await expect(la(page, loin)).not.toBeInViewport();
  const b = (await mini.boundingBox())!;
  await page.mouse.click(b.x + b.width * 0.9, b.y + b.height * 0.85);
  await expect(la(page, loin)).toBeInViewport();
  // Au clavier : les flèches, puis Début.
  await mini.focus();
  for (let i = 0; i < 6; i++) await page.keyboard.press("ArrowLeft");
  await expect(la(page, loin)).not.toBeInViewport();
  await page.keyboard.press("Home");
  await expect(la(page, loin)).toBeInViewport();
  // Tout tient : elle s'efface, puis revient, même après un rechargement.
  await expect(mini).toHaveCount(0);
  await page.getByRole("button", { name: "Revenir à 100 %" }).click();
  await expect(mini).toBeVisible();
  await page.reload();
  await expect(mini).toBeVisible();
});

test("un signet retrouve sa vue depuis un autre canevas, se renomme et s'efface", async ({ page }) => {
  const agent = await projet(page, "Signets");
  await note(page, agent, "Ici", 0, 0);
  await outil(page, agent, "creer_sous_canevas", { nom: "Ailleurs", x: 300, y: 0 });
  await page.getByRole("button", { name: "Agrandir la vue" }).click();
  const monde = page.locator(".world");
  const vue = await monde.getAttribute("style");
  await options(page);
  await page.getByRole("button", { name: "Garder cette vue…" }).click();
  await page.getByLabel("Nom", { exact: true }).fill("Le coin");
  await page.keyboard.press("Enter");
  const signets = page.getByRole("list", { name: "Signets" });
  await expect(signets.getByRole("button", { name: "Le coin", exact: true })).toBeVisible();
  await page.locator(".tree button", { hasText: "Ailleurs" }).click();
  await expect(page.locator(".element")).toHaveCount(0);
  await signets.getByRole("button", { name: "Le coin", exact: true }).click();
  await expect(page.locator(".element")).toHaveCount(2);
  const nombres = (s: string | null) => (s!.match(/transform:[^;]+/)![0].match(/-?\d+(\.\d+)?/g) ?? []).map(Number);
  const [avant, apres] = [nombres(vue), nombres(await monde.getAttribute("style"))];
  avant.forEach((v, i) => expect(Math.abs(v - apres[i])).toBeLessThan(2));

  await signets.getByRole("button", { name: "Renommer Le coin" }).click();
  await page.getByLabel("Nom du signet").fill("Bureau");
  await page.keyboard.press("Enter");
  await signets.getByRole("button", { name: "Supprimer Bureau" }).click();
  await expect(signets).toHaveCount(0);
  await page.keyboard.press("Control+z");
  await expect(signets.getByRole("button", { name: "Bureau", exact: true })).toBeVisible();
});

test("ranger met en rangées, et s'annule d'un geste", async ({ page }) => {
  const agent = await projet(page, "Ranger");
  const l = [await note(page, agent, "A", 0, 0), await note(page, agent, "B", 300, 37), await note(page, agent, "C", 120, 420)];
  await expect(page.locator(".element")).toHaveCount(3);
  await options(page);
  await page.getByRole("button", { name: "Tout ranger" }).click();
  await expect(page.getByText("Rangé.", { exact: true })).toBeVisible();
  const places = async () => Promise.all(l.map(async (id) => (await ligne(page, agent, id)).match(/en \([^)]*\)/)![0]));
  expect(await places()).toEqual(["en (0, 0)", "en (244, 0)", "en (488, 0)"]);
  await options(page);
  await page.getByRole("button", { name: "Tout ranger" }).click();
  await expect(page.getByText("Tout est déjà rangé.")).toBeVisible();
  await page.keyboard.press("Control+z");
  await expect.poll(places).toEqual(["en (0, 0)", "en (300, 37)", "en (120, 420)"]);
});

test("ranger amène la vue sur ce qui vient de l'être", async ({ page }) => {
  const agent = await projet(page, "Ranger loin");
  const l = [await note(page, agent, "A", 0, 0), await note(page, agent, "B", 0, 300), await note(page, agent, "Cible", 0, 1500), await note(page, agent, "D", 1500, 1500)];
  await expect(page.locator(".element")).toHaveCount(4);
  // La vue est ailleurs, tout près de Cible.
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox").fill("Cible");
  await page.getByRole("option", { name: /^Cible/ }).click();
  await expect(la(page, l[2])).toBeInViewport({ ratio: 1 });
  await expect(la(page, l[0])).not.toBeInViewport();
  await options(page);
  await page.getByRole("button", { name: "Tout ranger" }).click();
  await expect(page.getByText("Rangé.", { exact: true })).toBeVisible();
  for (const id of l) await expect(la(page, id)).toBeInViewport({ ratio: 1 });
});

test("les liens d'une carte, vers son canevas et vers un autre, vivent à chaque échange", async ({ page }) => {
  const agent = await projet(page, "Liens");
  await outil(page, agent, "creer_sous_canevas", { nom: "Électronique", x: 0, y: 420 });
  const html = "<button onclick=\"binome.emettre('mesures', 1)\">Émettre</button>";
  const source = await carte(page, agent, "Source", 0, 0, { publie: ["mesures", "projet/etat"] }, { html });
  const courbe = await carte(page, agent, "Courbe", 420, 0, { ecoute: ["mesures"] });
  await carte(page, agent, "Alim", 0, 0, { ecoute: ["projet/etat"] }, { canevas: "Électronique" });
  const traits = page.locator(".liens line");
  await expect(page.locator(".element.carte")).toHaveCount(2);
  await expect(traits).toHaveCount(0);
  await la(page, source).locator(".handle").click({ position: { x: 180, y: 10 } });
  await expect(traits).toHaveCount(1);
  await expect(page.locator(".lien-nom")).toHaveText("mesures");
  // Un cadre plié prend la place de la carte.
  const f = (await outil(page, agent, "creer_cadre", { titre: "Vues", elements: [courbe] })).split(" ")[1];
  const x2 = await traits.getAttribute("y2");
  await la(page, f).getByRole("button", { name: "Plier le cadre" }).click();
  await la(page, source).locator(".handle").click({ position: { x: 180, y: 10 } });
  await expect(traits).toHaveCount(1);
  expect(await traits.getAttribute("y2")).not.toBe(x2);
  // Vers un autre canevas : une pastille, qui y mène.
  await page.getByRole("button", { name: /Électronique projet\/etat/ }).click();
  await expect(page.locator(".element.carte.selected").getByLabel("Titre de la carte")).toHaveValue("Alim");

  await page.locator(".tree button", { hasText: "Canevas principal" }).click();
  await expect(traits).toHaveCount(0);
  await options(page);
  await page.getByLabel("Montrer tous les liens").check();
  await page.keyboard.press("Escape");
  await expect(traits).toHaveCount(1);
  await page.frameLocator(".element.carte iframe").first().getByRole("button").click();
  await expect(traits).toHaveClass(/vivant/);
  await expect(traits).not.toHaveClass(/vivant/);
});

test("un agent au travail se voit sur la carte qu'il écrit, ou sur le portail qui y mène", async ({ page }) => {
  const agent = await projet(page, "Au travail");
  const n = await note(page, agent, "Plan", 0, 0);
  await outil(page, agent, "creer_sous_canevas", { nom: "Dessous", x: 300, y: 0 });
  const jeter = await note(page, agent, "À jeter", 600, 0);
  await expect(page.locator(".element")).toHaveCount(3);
  // Il attend un accord : son tour dure.
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json supprimer_element {"id":"${jeter}"}`);
  await page.locator('button[aria-label="Envoyer"]').click();
  await expect(page.locator(".agent-pill.actif")).toBeVisible();
  const marque = page.locator(".au-travail");
  await expect(marque).toHaveCount(0);
  await outil(page, agent, "modifier_element", { id: n, texte: "Plan revu" });
  await expect(la(page, n).locator(".au-travail")).toHaveText("Assistant");
  await outil(page, agent, "ajouter_note", { texte: "En bas", canevas: "Dessous" });
  await expect(page.locator(".element.portal .au-travail")).toHaveText("Assistant");
  await expect(marque).toHaveCount(1);
  await page.locator(".emergency-stop").click();
  await expect(marque).toHaveCount(0);
});

test("Tab va d'un élément à l'autre, cadre par cadre ; Entrée y entre, Échap en ressort", async ({ page }) => {
  const agent = await projet(page, "Clavier");
  const a = await note(page, agent, "Une", 0, 120);
  const b = await note(page, agent, "Deux", 0, 300);
  const c = await note(page, agent, "Trois", 340, 120);
  const f = (await outil(page, agent, "creer_cadre", { titre: "Idées", elements: [b, a] })).split(" ")[1];
  await expect(page.locator(".cadre")).toHaveCount(1);
  await page.getByRole("button", { name: "Options du canevas" }).focus();
  for (const id of [f, a, b, c]) {
    await page.keyboard.press("Tab");
    await expect(la(page, id)).toBeFocused();
    await expect(la(page, id)).toHaveClass(/selected/);
  }
  // Au bout, le focus quitte le canevas, et y revient.
  await page.keyboard.press("Tab");
  await expect(page.locator(".avis-canevas button").first()).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(la(page, c)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(la(page, c).locator("textarea")).toBeFocused();
  await page.keyboard.press("End");
  await page.keyboard.type(" !");
  await page.keyboard.press("Escape");
  await expect(la(page, c)).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect.poll(() => ligne(page, agent, c)).toContain("en (360, 120)");
  expect(await ligne(page, agent, c)).toContain("Trois !");
  await page.keyboard.press("Escape");
  await expect(page.locator(".selected")).toHaveCount(0);
  // Un cadre plié se parcourt comme un seul élément.
  await outil(page, agent, "modifier_cadre", { id: f, plie: true });
  await expect(la(page, a)).toBeHidden();
  await la(page, f).locator(".handle").click({ position: { x: 150, y: 8 } });
  await page.keyboard.press("Tab");
  await expect(la(page, c)).toBeFocused();
  await tirer(page, c, 0, 100);
});
