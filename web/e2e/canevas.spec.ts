import { type Browser, type Locator, type Page, expect, test } from "@playwright/test";

// Le canevas (docs/canevas-et-sous-agents.md) : ce qu'on pose trouve une place
// libre et se voit, tout s'annule, on choisit et range plusieurs éléments, les
// écritures d'un agent se voient et s'annulent, et l'éditeur d'une carte ne
// perd pas de code.

test.use({ viewport: { width: 1500, height: 950 } });

const entetes = { "x-binome-token": "e2e" };

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

/** L'agent (faux harness) appelle un outil MCP, et sa réponse arrive au fil. */
async function outil(page: Page, nom: string, args: unknown, reponse: string | RegExp) {
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json ${nom} ${JSON.stringify(args)}`);
  await page.locator('button[aria-label="Envoyer"]').click();
  await expect(page.getByRole("log").getByText(reponse).last()).toBeVisible();
}

async function poserModele(page: Page, nom: string) {
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: `Poser ${nom}`, exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
}

const elements = (page: Page) => page.locator(".element");
const choisis = (page: Page) => page.locator(".element.selected");
const boites = (l: Locator) =>
  l.evaluateAll((els) => els.map((e) => e.getBoundingClientRect()).map((r) => ({ x: r.x, y: r.y, w: r.width, h: r.height })));

/** Aucun élément n'en recouvre un autre. */
async function rienNeSeRecouvre(page: Page) {
  const l = await boites(elements(page));
  for (const [i, a] of l.entries())
    for (const b of l.slice(i + 1))
      expect(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y, JSON.stringify([a, b])).toBe(true);
}
const avis = (page: Page, texte: string | RegExp) => page.locator(".avis").filter({ hasText: texte });

/** Une note tapée, puis la main rendue au canevas. */
async function note(page: Page, texte: string) {
  await page.getByRole("button", { name: "+ Note" }).click();
  await expect(page.locator(".element.selected textarea")).toBeFocused();
  await page.keyboard.type(texte);
  await page.keyboard.press("Escape");
}

async function glisser(page: Page, de: { x: number; y: number }, vers: { x: number; y: number }, maj = false) {
  if (maj) await page.keyboard.down("Shift");
  await page.mouse.move(de.x, de.y);
  await page.mouse.down();
  await page.mouse.move(vers.x, vers.y, { steps: 6 });
  await page.mouse.up();
  if (maj) await page.keyboard.up("Shift");
}
const poignee = async (l: Locator) => {
  const b = (await l.locator(".handle").boundingBox())!;
  return { x: b.x + 60, y: b.y + 14 };
};

/** Un second onglet : un autre humain sur le même projet. */
async function second(browser: Browser, page: Page) {
  const ctx = await browser.newContext({ viewport: { width: 1500, height: 950 }, colorScheme: test.info().project.use.colorScheme });
  const b = await ctx.newPage();
  await b.goto("/#token=e2e");
  await b.goto(`/${new URL(page.url()).search}`);
  await expect(b.locator(".status.online")).toBeVisible();
  return b;
}

test("ce qu'on pose ne recouvre rien, se voit, et s'annule d'un Ctrl+Z", async ({ page }) => {
  await nouveauProjet(page, "Places");
  await expect(page.locator(".empty-hint")).toBeVisible();
  await poserModele(page, "Kanban");
  await poserModele(page, "Tableau");
  for (const texte of ["Une", "Deux", "Trois"]) await note(page, texte);
  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  // Son nom se tape tout de suite, à la place du nom provisoire.
  await page.keyboard.type("Détails");
  await expect(page.getByLabel("Nom du sous-canevas")).toHaveValue("Détails");
  await expect(page.locator(".tree button", { hasText: "Détails" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(elements(page)).toHaveCount(6);
  await rienNeSeRecouvre(page);
  // Le dernier posé est entièrement dans la vue.
  const vue = (await page.locator(".viewport").boundingBox())!;
  const [b] = await boites(choisis(page));
  expect(b.x).toBeGreaterThanOrEqual(vue.x);
  expect(b.y).toBeGreaterThanOrEqual(vue.y);
  expect(b.x + b.w).toBeLessThanOrEqual(vue.x + vue.width);
  expect(b.y + b.h).toBeLessThanOrEqual(vue.y + vue.height);

  // Un modèle est posé par le moteur : il s'annule comme le reste, et revient.
  await poserModele(page, "Idées");
  await expect(elements(page)).toHaveCount(7);
  await page.keyboard.press("Control+z");
  await expect(elements(page)).toHaveCount(6);
  await page.keyboard.press("Control+Shift+z");
  await expect(elements(page)).toHaveCount(7);

  // La vue se retrouve au rechargement ; perdue loin de tout, un avis y ramène.
  await page.getByRole("button", { name: "Tout voir" }).click();
  const zoom = await page.getByRole("button", { name: "Revenir à 100 %" }).textContent();
  await page.reload();
  await expect(page.getByRole("button", { name: "Revenir à 100 %" })).toHaveText(zoom!);
  await page.getByRole("button", { name: "Revenir à 100 %" }).click();
  await expect(page.getByRole("button", { name: "Revenir à 100 %" })).toHaveText("100 %");
  for (let i = 0; i < 4; i++) {
    const f = { x: vue.x + 3, y: vue.y + vue.height - 5 };
    await page.mouse.move(f.x, f.y);
    await page.mouse.down({ button: "middle" });
    await page.mouse.move(f.x + 850, f.y - 700, { steps: 3 });
    await page.mouse.up({ button: "middle" });
  }
  await avis(page, "hors de la vue").getByRole("button", { name: "Tout voir" }).click();
  await expect(avis(page, "hors de la vue")).toHaveCount(0);
});

test("plusieurs éléments se choisissent, bougent, se copient et se suppriment ensemble", async ({ page }) => {
  await nouveauProjet(page, "Groupe");
  for (const texte of ["Une", "Deux", "Trois"]) await note(page, texte);
  const textes = () => page.locator(".element textarea").evaluateAll((l) => l.map((t) => (t as HTMLTextAreaElement).value));
  const l = elements(page);

  // Maj+clic ajoute ; un groupe bouge d'un bloc, et revient d'un seul Ctrl+Z.
  await l.nth(0).locator(".handle").click();
  await l.nth(1).locator(".handle").click({ modifiers: ["Shift"] });
  await expect(choisis(page)).toHaveCount(2);
  const avant = await boites(l);
  const p = await poignee(l.nth(0));
  await glisser(page, p, { x: p.x + 120, y: p.y + 250 });
  const attendu = avant.map((b, i) => (i < 2 ? { ...b, x: b.x + 120, y: b.y + 250 } : b));
  await expect.poll(() => boites(l)).toEqual(attendu);
  await page.keyboard.press("Control+z");
  await expect.poll(() => boites(l)).toEqual(avant);
  // Les flèches poussent d'un pas.
  await page.keyboard.press("ArrowDown");
  await expect.poll(async () => (await boites(l))[0].y).toBe(avant[0].y + 20);
  await page.keyboard.press("Control+z");

  // Le cadre tiré avec Maj choisit ce qu'il touche.
  await page.keyboard.press("Escape");
  await expect(choisis(page)).toHaveCount(0);
  const tout = avant.reduce((a, b) => ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: 0, h: 0 }));
  await glisser(
    page,
    { x: tout.x - 12, y: tout.y - 12 },
    { x: Math.max(...avant.map((b) => b.x)) + 10, y: Math.max(...avant.map((b) => b.y)) + 10 },
    true,
  );
  await expect(choisis(page)).toHaveCount(3);

  // Dupliquer, copier et coller : des copies neuves, à une place libre.
  await page.keyboard.press("Control+d");
  await expect(l).toHaveCount(6);
  await rienNeSeRecouvre(page);
  await expect(choisis(page)).toHaveCount(3);
  await page.keyboard.press("Control+x");
  await expect(l).toHaveCount(3);
  await page.keyboard.press("Control+v");
  await expect(l).toHaveCount(6);
  expect((await textes()).sort()).toEqual(["Deux", "Deux", "Trois", "Trois", "Une", "Une"]);

  // Supprimer le dit, et se rattrape sur place.
  await page.keyboard.press("Delete");
  await expect(l).toHaveCount(3);
  await avis(page, "3 éléments supprimés").getByRole("button", { name: "Annuler" }).click();
  await expect(l).toHaveCount(6);

  // Dans un champ, Suppr et Ctrl+A restent au texte.
  await l.nth(0).locator("textarea").click();
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Delete");
  await expect(l).toHaveCount(6);
  await expect(l.nth(0).locator("textarea")).toHaveValue("");
});

test("l'ordre des éléments, et une carte redimensionnée par-dessus son propre cadre", async ({ page }) => {
  await nouveauProjet(page, "Ordre");
  await note(page, "Dessous");
  await note(page, "Dessus");
  const l = elements(page);
  const [a, b] = await boites(l);
  // La première note glissée sur la seconde reste derrière elle.
  const p = await poignee(l.nth(0));
  await glisser(page, p, { x: p.x + b.x - a.x, y: p.y + b.y - a.y + 40 });
  const devant = () => page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.closest(".element")?.querySelector("textarea")?.value, [b.x + 100, b.y + 100]);
  await expect.poll(devant).toBe("Dessus");
  await l.nth(0).locator(".handle").click({ button: "right", position: { x: 40, y: 20 }, force: true });
  // Le clic droit tombe sur la note de devant : on la met derrière.
  await page.getByRole("menuitem", { name: "Mettre derrière" }).click();
  await expect.poll(devant).toBe("Dessous");
  await page.keyboard.press("Control+z");
  await expect.poll(devant).toBe("Dessus");

  // Le coin d'une carte suit la souris jusque sur son contenu.
  await poserModele(page, "Tableau");
  const carte = page.locator(".element.carte");
  await expect(carte.locator("iframe")).toBeVisible();
  const c = (await boites(carte))[0];
  await page.mouse.move(c.x + c.w - 6, c.y + c.h - 6);
  await page.mouse.down();
  await page.waitForTimeout(100);
  await page.mouse.move(c.x + c.w - 166, c.y + c.h - 106, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => (await boites(carte))[0]).toEqual({ ...c, w: c.w - 160, h: c.h - 100 });
});

test("ce qu'un agent pose se voit, dit sa place, et s'annule", async ({ page }) => {
  await nouveauProjet(page, "Agent");
  await note(page, "À moi");
  await outil(page, "ajouter_note", { texte: "De l'agent" }, /ajoutée sur « Canevas principal » en \(\d+, \d+\)\.$/);
  await expect(elements(page)).toHaveCount(2);
  await rienNeSeRecouvre(page);
  await outil(page, "ajouter_note", { texte: "Par-dessus", x: 0, y: 0 }, /ajoutée/);
  await outil(page, "ajouter_note", { texte: "Encore", x: 20, y: 20 }, /Attention : il recouvre/);
  const a = avis(page, "Assistant : 3 modifications");
  await a.getByRole("button", { name: "Voir" }).click();
  await expect(choisis(page)).toHaveCount(3);
  await a.getByRole("button", { name: "Annuler" }).click();
  await expect(elements(page)).toHaveCount(1);
  await expect(page.locator(".element textarea")).toHaveValue("À moi");
  await expect(a).toHaveCount(0);
});

test("une carte vide dit quoi faire, et l'éditeur ne perd pas de code", async ({ browser, page }) => {
  await nouveauProjet(page, "Code");
  await page.getByRole("button", { name: "+ Carte" }).click();
  const editeur = page.getByRole("dialog");
  const zone = (langue: string) => editeur.locator(`.zone-code[data-langue='${langue}'] .cm-content`);
  await expect(zone("html")).toBeVisible();
  await editeur.getByRole("button", { name: "Fermer" }).last().click();
  await page.getByRole("button", { name: "Écrire le code" }).click();
  await zone("html").click();
  await page.keyboard.insertText("<p>Bonjour</p>");
  await expect(editeur.getByRole("tab", { name: "HTML •" })).toBeVisible();
  // Échap une fois prévient ; le code est toujours là.
  await page.keyboard.press("Escape");
  await expect(editeur.getByRole("alert")).toHaveText("Du code n'est pas appliqué : fermer maintenant le perd.");
  await editeur.getByRole("tab", { name: "JS" }).click();
  await zone("js").click();
  await page.keyboard.insertText("throw new Error('capteur absent')");
  await editeur.getByRole("button", { name: "Appliquer" }).click();
  await expect(editeur.getByRole("status")).toHaveText("Appliqué.");
  await expect(editeur.getByRole("button", { name: "Appliquer" })).toBeDisabled();

  await page.keyboard.press("Escape");
  await expect(editeur).toHaveCount(0);
  await expect(page.locator(".element.carte iframe").contentFrame().getByText("Bonjour")).toBeVisible();
  // Une seule erreur, une seule fois, lisible sans quitter le canevas.
  await page.getByRole("button", { name: "1 erreur" }).click();
  await expect(page.locator(".carte-erreurs li")).toContainText("capteur absent");

  // Le code change ailleurs pendant que l'éditeur est ouvert : il le dit.
  await page.getByRole("button", { name: "Code", exact: true }).click();
  const b = await second(browser, page);
  await b.getByRole("button", { name: "Code", exact: true }).click();
  const autre = b.getByRole("dialog");
  await autre.getByRole("tab", { name: "CSS" }).click();
  await autre.locator(".zone-code[data-langue='css'] .cm-content").click();
  await b.keyboard.insertText("p { margin: 0 }");
  await autre.getByRole("button", { name: "Appliquer" }).click();
  await expect(editeur.getByRole("status")).toContainText("Le code de la carte a changé");
  await editeur.getByRole("button", { name: "Reprendre le nouveau code" }).click();
  await editeur.getByRole("tab", { name: "CSS" }).click();
  await expect(zone("css")).toHaveText("p { margin: 0 }");
  await expect(editeur.getByRole("status")).toHaveCount(0);
  await b.context().close();
});

test("à deux : une cellule en cours de saisie n'est pas effacée, et chacun n'annule que ses gestes", async ({ browser, page }) => {
  await nouveauProjet(page, "À deux");
  await poserModele(page, "Tableau");
  const table = (p: Page) => p.frameLocator('iframe[title="Tableau"]');
  // Vide, la table dit quoi faire ; Entrée descend, puis ajoute une ligne.
  await expect(table(page).locator("#vide")).toContainText("Aucune ligne.");
  await expect(async () => {
    await table(page).getByRole("button", { name: "Ajouter une ligne" }).click();
    await expect(table(page).getByLabel("Nom, ligne 1")).toBeVisible({ timeout: 500 });
  }).toPass();
  await expect(table(page).locator("#vide")).toBeHidden();
  await table(page).getByLabel("Nom, ligne 1").fill("Zinc");
  await table(page).getByLabel("Nom, ligne 1").press("Enter");
  await expect(table(page).getByLabel("Nom, ligne 2")).toBeFocused();

  const b = await second(browser, page);
  await expect(table(b).getByLabel("Nom, ligne 1")).toHaveValue("Zinc");
  await table(page).getByLabel("Nom, ligne 2").pressSequentially("Arg");
  await table(b).getByLabel("Valeur, ligne 1").fill("9");
  await table(b).getByLabel("Valeur, ligne 1").press("Tab");
  await table(page).getByLabel("Nom, ligne 2").pressSequentially("ent");
  await expect(table(page).getByLabel("Nom, ligne 2")).toHaveValue("Argent");
  await table(page).getByLabel("Nom, ligne 2").press("Tab");
  await table(page).getByRole("button", { name: "Ajouter une ligne" }).focus();
  // Le changement de l'autre paraît en quittant les cellules.
  await expect(table(page).getByLabel("Valeur, ligne 1")).toHaveValue("9");
  await expect(table(b).getByLabel("Nom, ligne 2")).toHaveValue("Argent");

  // B pose une note ; A annule son dernier geste, pas celui de B.
  await note(b, "De B");
  await expect(elements(page)).toHaveCount(2);
  await page.locator(".element.carte .etiquette").click();
  await page.keyboard.press("Control+z");
  await expect(table(b).getByLabel("Nom, ligne 2")).toHaveValue("");
  await expect(elements(page)).toHaveCount(2);
  await b.context().close();
});

test("les modèles livrés disent quoi faire quand ils sont vides", async ({ page }) => {
  await nouveauProjet(page, "Vides");
  await poserModele(page, "Idées");
  await poserModele(page, "Kanban");
  const idees = page.frameLocator('iframe[title="Idées"]');
  await expect(idees.locator("#vide")).toContainText("Écris une idée ci-dessus");
  await idees.locator("#saisie").fill("Un capteur de plus");
  await idees.locator("#saisie").press("Enter");
  await expect(idees.locator("#vide")).toBeHidden();
  await expect(idees.locator("#idees li")).toHaveCount(1);
  const kanban = page.frameLocator('iframe[title="Kanban"]');
  await expect(kanban.getByText("Écris une première tâche ci-dessous")).toBeVisible();
  await kanban.getByLabel("Ajouter une tâche dans « À faire »").fill("Souder");
  await kanban.getByLabel("Ajouter une tâche dans « À faire »").press("Enter");
  await expect(kanban.getByText("Écris une première tâche ci-dessous")).toBeHidden();
});
