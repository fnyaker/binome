import { type Browser, type Locator, type Page, expect, test } from "@playwright/test";

// Le canevas (docs/canevas.md) : ce qu'on pose trouve une place
// libre et se voit, tout s'annule, on choisit et range plusieurs éléments, les
// écritures d'un agent se voient et s'annulent, et l'éditeur d'une carte ne
// perd pas de code. Et ses commandes : une barre d'une ligne à toute largeur,
// la suppression d'un document confirmée.

test.use({ viewport: { width: 1600, height: 950 } });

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
  // Une réponse d'avant peut dire la même chose : c'est la nouvelle qui compte.
  const reponses = page.getByRole("log").locator('article[data-author-kind="agent"]');
  const avant = await reponses.count();
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json ${nom} ${JSON.stringify(args)}`);
  await page.locator('button[aria-label="Envoyer"]').click();
  await expect(reponses.nth(avant).getByText(reponse)).toBeVisible();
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
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 950 }, colorScheme: test.info().project.use.colorScheme });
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
  await expect(page.locator(".element.selected").getByLabel("Nom du sous-canevas")).toBeFocused();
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
  await page.mouse.move(c.x + c.w - 9, c.y + c.h - 9);
  await page.mouse.down();
  await page.waitForTimeout(100);
  await page.mouse.move(c.x + c.w - 169, c.y + c.h - 109, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => (await boites(carte))[0]).toEqual({ ...c, w: c.w - 160, h: c.h - 100 });
});

test("chaque geste s'annule seul, hors d'un champ, et les boutons disent s'il reste de quoi", async ({ page }) => {
  await nouveauProjet(page, "Étapes");
  const bouton = (name: string) => page.getByRole("button", { name, exact: true });
  await expect(bouton("Annuler")).toBeDisabled();
  await expect(bouton("Rétablir")).toBeDisabled();
  // Deux gestes coup sur coup restent deux étapes.
  await bouton("+ Sous-canevas").click();
  await bouton("+ Sous-canevas").click();
  await expect(elements(page)).toHaveCount(2);
  await bouton("Annuler").click();
  await expect(elements(page)).toHaveCount(1);
  await expect(bouton("Rétablir")).toBeEnabled();

  // Dans le champ de message ou devant une fenêtre, Ctrl+Z ne touche pas au canevas.
  const message = page.locator('textarea[aria-label="Message"]');
  await message.pressSequentially("bonjour");
  await page.keyboard.press("Control+z");
  await expect(message).not.toHaveValue("bonjour");
  await expect(elements(page)).toHaveCount(1);
  await message.fill("");
  await page.getByTitle("Réglages du projet").click();
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(elements(page)).toHaveCount(1);
  // Dans une note, il défait la frappe, pas la note.
  await note(page, "");
  await page.locator(".element textarea").click();
  await page.keyboard.type("abc");
  await page.keyboard.press("Control+z");
  await expect(page.locator(".element textarea")).toHaveValue("");
  await expect(elements(page)).toHaveCount(2);
  await page.keyboard.press("Escape");

  while (await bouton("Annuler").isEnabled()) await bouton("Annuler").click();
  await expect(elements(page)).toHaveCount(0);
});

test("« Demander à l'agent » joint toute la sélection", async ({ page }) => {
  await nouveauProjet(page, "Demander");
  for (const texte of ["Une", "Deux", "Trois"]) await note(page, texte);
  await page.keyboard.press("Escape");
  await elements(page).nth(0).locator(".handle").click();
  await elements(page).nth(2).locator(".handle").click({ modifiers: ["Shift"] });
  await page.getByRole("button", { name: "Demander à l'agent" }).click();
  await expect(page.locator(".context-chips.pending .context-chip")).toContainText(["Une", "Trois"]);
});

test("dans la barre latérale, l'ordre ne bouge pas et supprimer prévient", async ({ page }) => {
  await nouveauProjet(page, "Arbre");
  for (const nom of ["Étape 10", "Zinc", "Étape 2"]) {
    await page.getByRole("button", { name: "+ Sous-canevas" }).click();
    await expect(page.locator(".element.selected").getByLabel("Nom du sous-canevas")).toBeFocused();
    await page.keyboard.type(nom);
    await page.keyboard.press("Escape");
  }
  const noms = page.locator(".tree li button.link");
  const ordre = ["Canevas principal", "Étape 2", "Étape 10", "Zinc"];
  await expect(noms).toHaveText(ordre);
  // Une seconde page le lit du moteur : recharger avant qu'il ait tout reçu
  // perdrait les dernières lettres, sur une machine lente.
  const autre = await page.context().newPage();
  await autre.goto(`${page.url().split("#")[0]}#token=e2e`);
  await expect(autre.locator(".tree li button.link")).toHaveText(ordre);
  await autre.close();
  await page.reload();
  await expect(noms).toHaveText(ordre);

  // Vide, il part tout de suite ; plein, l'humain confirme.
  await page.getByTitle("Supprimer Étape 10").click();
  await expect(noms).toHaveText(["Canevas principal", "Étape 2", "Zinc"]);
  await noms.filter({ hasText: "Zinc" }).click();
  await note(page, "Point de fusion");
  await page.getByTitle("Supprimer Zinc").click();
  const fenetre = page.getByRole("dialog", { name: "Supprimer le sous-canevas ?" });
  await expect(fenetre).toContainText("« Zinc » · 1 élément");
  await fenetre.getByRole("button", { name: "Annuler" }).click();
  await expect(noms).toHaveCount(3);
  await page.getByTitle("Supprimer Zinc").click();
  await fenetre.getByRole("button", { name: "Supprimer" }).click();
  await expect(noms).toHaveText(["Canevas principal", "Étape 2"]);
  // On n'est plus sur un canevas disparu ; et tout revient.
  await expect(noms.first()).toHaveClass(/active/);
  await page.getByRole("button", { name: "Annuler", exact: true }).click();
  await expect(noms).toHaveCount(3);
  await noms.filter({ hasText: "Zinc" }).click();
  await expect(page.locator(".element textarea")).toHaveValue("Point de fusion");
});

test("ce qu'un agent pose se voit, dit sa place, et s'annule", async ({ page }) => {
  await nouveauProjet(page, "Agent");
  await note(page, "À moi");
  await outil(page, "ajouter_note", { texte: "De l'agent" }, /ajoutée sur «\sCanevas principal\s» en \(\d+, \d+\)\.$/);
  await expect(elements(page)).toHaveCount(2);
  await rienNeSeRecouvre(page);
  await outil(page, "ajouter_note", { texte: "Par-dessus", x: 0, y: 0 }, /ajoutée/);
  await outil(page, "ajouter_note", { texte: "Encore", x: 20, y: 20 }, /Attention\s: il recouvre/);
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
  // Le moteur répond avant d'avoir reçu la carte : elle réessaie.
  let refus = 0;
  await page.route("**/cartes/*/adresse**", (r) =>
    refus++ === 0 ? r.fulfill({ status: 404, body: "Carte introuvable." }) : r.continue(),
  );
  await page.getByRole("button", { name: "+ Carte" }).click();
  const editeur = page.getByRole("dialog");
  const zone = (langue: string) => editeur.locator(`.zone-code[data-langue='${langue}'] .cm-content`);
  await expect(zone("html")).toBeVisible();
  await editeur.getByRole("button", { name: "Fermer" }).last().click();
  await page.getByRole("button", { name: "Écrire son code" }).click();
  await zone("html").click();
  await page.keyboard.insertText("<p>Bonjour</p>");
  await expect(editeur.getByRole("tab", { name: "HTML •" })).toBeVisible();
  // Échap (après la liste de l'éditeur, si elle est ouverte) prévient ; le code est toujours là.
  await expect(async () => {
    await page.keyboard.press("Escape");
    await expect(editeur.getByRole("alert")).toHaveText("Du code n'est pas appliqué : fermer maintenant le perd.", {
      timeout: 500,
    });
  }).toPass();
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

  const ajoutee = Date.now();
  const b = await second(browser, page);
  await expect(table(b).getByLabel("Nom, ligne 1")).toHaveValue("Zinc");
  // Moins de 0,8 s après l'ajout de la ligne, la saisie s'annulerait avec elle.
  await expect.poll(() => Date.now() - ajoutee).toBeGreaterThan(900);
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
  await page.locator(".element.carte .handle > .icone").click();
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
  for (const largeur of [360, 500, 700, 800, 900, 1024, 1060, 1100, 1240, 1280, 1440, 1600, 1702, 1736]) {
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
  await rienNeSeRecouvre(page);
  await page.locator(".element.note").first().hover();
  await page.locator(".element.note").first().getByRole("button", { name: "Supprimer" }).click();
  await expect(page.locator(".element")).toHaveCount(2);
  await page.getByRole("group", { name: "Historique" }).getByRole("button", { name: "Annuler" }).click();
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

test("déplacer la vue au bouton du milieu ne colle pas le texte sélectionné", async ({ page }) => {
  await nouveauProjet(page, "Milieu");
  // Le nom provisoire est sélectionné : sous Linux, le bouton du milieu le collerait.
  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  await expect(page.getByLabel("Nom du sous-canevas")).toBeFocused();
  await page.keyboard.press("Escape");
  const vue = (await page.locator(".viewport").boundingBox())!;
  const [avant] = await boites(elements(page));
  await page.mouse.move(vue.x + 5, vue.y + 200);
  await page.mouse.down({ button: "middle" });
  await page.mouse.move(vue.x + 65, vue.y + 240, { steps: 3 });
  await page.mouse.up({ button: "middle" });
  await expect.poll(async () => Math.round((await boites(elements(page)))[0].x - avant.x)).toBe(60);
  await page.waitForTimeout(200);
  await expect(elements(page)).toHaveCount(1);
});

test("un agent pose une note sur le canevas par l'outil ajouter_note", async ({ page }) => {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Canevas des agents");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();

  await page.locator('textarea[aria-label="Message"]').fill(
    'outil:json ajouter_note {"texte":"Posée par l\'agent"}',
  );
  await page.locator('button[aria-label="Envoyer"]').click();
  // La note arrive en direct sur le canevas.
  await expect(page.getByPlaceholder("Écris une idée, une question, une hypothèse…")).toHaveValue("Posée par l'agent");
});
