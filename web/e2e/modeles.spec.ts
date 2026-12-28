import { type FrameLocator, type Page, expect, test } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Les modèles de cartes (docs/modeles.md) : la bibliothèque, un kanban dont
// une colonne réveille l'agent, un tableau branché à un fichier CSV et au bus,
// les réglages d'une carte et la garder comme modèle.

// Une grande carte tient en entier dans la fenêtre : le test ne fait pas défiler le canevas.
test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;

async function nouveauProjet(page: Page, nom: string): Promise<string> {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  return projets.find((x: { name: string }) => x.name === nom).id;
}

async function poser(page: Page, nom: string) {
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: `Poser ${nom}`, exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
}

/** Entre dans le sous-canevas de ce nom (son nom est dans un champ). */
async function entrer(page: Page, nom: string) {
  const portails = page.locator(".element.portal");
  await expect(portails).toHaveCount(3);
  const noms = await portails.locator("input").evaluateAll((l) => l.map((i) => (i as HTMLInputElement).value));
  await portails.nth(noms.indexOf(nom)).getByRole("button", { name: "Entrer" }).click();
}

const carte = (page: Page, titre: string) =>
  page.locator(".element.carte").filter({ has: page.locator(`iframe[title="${titre}"]`) });
const cadre = (page: Page, titre: string) => page.frameLocator(`.element.carte iframe[title="${titre}"]`);

/** Ajoute la première ligne d'un tableau qui vient d'apparaître. Dans les
 * 100 ms qui suivent l'affichage d'une carte, Chromium donne encore le clic à
 * la page qui la porte : on recommence tant que la carte ne l'a pas reçu. */
async function premiereLigne(t: FrameLocator, colonne: string) {
  await expect(async () => {
    await t.getByRole("button", { name: "Ajouter une ligne" }).click();
    await expect(t.getByLabel(`${colonne}, ligne 1`)).toBeVisible({ timeout: 500 });
  }).toPass();
}

test("un kanban : ajouter, glisser, déplacer au clavier, réveiller l'agent", async ({ page }) => {
  await nouveauProjet(page, "Kanban");
  await poser(page, "Kanban");
  const k = cadre(page, "Kanban");
  const colonne = (nom: string) => k.getByRole("region", { name: nom, exact: true });
  await expect(k.locator(".colonne")).toHaveCount(4);

  const champ = k.getByLabel("Ajouter une tâche dans « À faire »");
  await champ.fill("Premier essai");
  await champ.press("Enter");
  await expect(champ).toBeFocused();
  await champ.fill("Second essai");
  await champ.press("Enter");
  await expect(colonne("À faire").locator(".tache")).toHaveText(["Premier essai", "Second essai"]);

  // Au clavier : vers le bas, puis à droite deux fois (la colonne de l'agent
  // au passage le réveille).
  const premier = k.locator(".tache", { hasText: "Premier essai" });
  await premier.focus();
  await page.keyboard.press("ArrowDown");
  await expect(colonne("À faire").locator(".tache")).toHaveText(["Second essai", "Premier essai"]);
  await page.keyboard.press("ArrowRight");
  await expect(colonne("À faire par l'agent").locator(".tache")).toHaveText(["Premier essai"]);
  await expect(page.locator(".chat-panel")).toContainText("a mis la tâche « Premier essai »");
  await page.keyboard.press("ArrowRight");
  await expect(colonne("En cours").locator(".tache")).toHaveText(["Premier essai"]);

  // À la souris, vers « Fait ».
  const second = await k.locator(".tache", { hasText: "Second essai" }).boundingBox();
  const fait = await colonne("Fait").locator(".taches").boundingBox();
  // Tant que l'affichage n'a pas suivi, Chromium donne la souris à la page qui
  // porte la carte : on ne presse qu'une fois la tâche survolée pour de bon.
  await expect(async () => {
    await page.mouse.move(second!.x + 12, second!.y + 10);
    await page.mouse.move(second!.x + 10, second!.y + 10);
    expect(await k.locator(".tache", { hasText: "Second essai" }).evaluate((e) => e.matches(":hover"))).toBe(true);
  }).toPass();
  await page.mouse.down();
  // Un changement venu d'ailleurs, juste après l'appui : la tâche reste tenue.
  await k.locator("body").evaluate(() => {
    const { etat } = (window as unknown as { binome: { etat: { ecrire(cle: string, v: unknown): Promise<void> } } }).binome;
    return etat.ecrire("tache:venue", { titre: "Venue d'ailleurs", colonne: "en-cours", ordre: 9 });
  });
  await page.mouse.move(second!.x + 60, second!.y + 20, { steps: 3 });
  await page.mouse.move(fait!.x + 20, fait!.y + 20, { steps: 5 });
  await page.mouse.up();
  await expect(colonne("Fait").locator(".tache")).toHaveText(["Second essai"]);
  await expect(colonne("En cours").locator(".tache")).toHaveText(["Premier essai", "Venue d'ailleurs"]);

  // Un clic l'ouvre ; elle se modifie et se supprime.
  await k.locator(".tache", { hasText: "Second essai" }).click();
  await k.getByLabel("Détail").fill("Avec un détail");
  await k.getByRole("button", { name: "Enregistrer" }).click();
  await expect(colonne("Fait").locator(".detail")).toHaveText("Avec un détail");
  await k.locator(".tache", { hasText: "Second essai" }).press("Enter");
  await k.getByRole("button", { name: "Supprimer" }).click();
  await expect(colonne("Fait").locator(".tache")).toHaveCount(0);

  // Tout est dans le document : un rechargement le retrouve.
  await page.reload();
  await expect(colonne("En cours").locator(".tache")).toHaveText(["Premier essai", "Venue d'ailleurs"]);
});

test("une carte Code qui finit de se poser ne ferme pas la bibliothèque ouverte entre-temps", async ({ page }) => {
  await nouveauProjet(page, "Bibliothèque ouverte");
  // La carte arrive par la synchronisation avant la réponse du moteur.
  let repondre = () => {};
  const retenue = new Promise<void>((r) => (repondre = r));
  await page.route("**/modeles/**/poser", async (route) => {
    const reponse = await route.fetch();
    await retenue;
    await route.fulfill({ response: reponse });
  });
  await page.getByRole("button", { name: "+ Code" }).click();
  await expect(page.locator(".code")).toBeVisible();
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  const arrivee = page.waitForResponse("**/modeles/**/poser");
  repondre();
  await (await arrivee).finished();
  // La carte posée est alors choisie : la page a traité la réponse.
  await expect(page.locator(".element.carte.selected")).toHaveCount(1);
  await expect(page.getByRole("dialog")).toBeVisible();
});

test("les réglages d'une carte changent ses colonnes, et on la garde comme modèle", async ({ page }) => {
  await nouveauProjet(page, "Cartes réglées");
  await poser(page, "Kanban");
  const c = carte(page, "Kanban");
  await c.getByRole("button", { name: "Réglages" }).click();
  const d = page.getByRole("dialog");
  await d.getByLabel("Nom, ligne 1", { exact: true }).fill("Idées");
  await d.getByLabel("Nom, ligne 1", { exact: true }).blur();
  await d.getByRole("button", { name: "Retirer la ligne 4" }).click();
  await d.getByRole("button", { name: "Monter la ligne 3" }).click();
  await d.getByRole("button", { name: "Ajouter une ligne" }).click();
  await d.getByLabel("À l'arrivée d'une tâche, ligne 4").selectOption("agent");
  await d.getByRole("button", { name: "Appliquer" }).click();
  await expect(d.getByRole("status")).toHaveText("Appliqué.");
  await d.getByLabel("Nom du modèle").fill("Mon suivi");
  await d.getByRole("button", { name: "Enregistrer le modèle" }).click();
  await expect(d.getByRole("status")).toHaveText("Modèle enregistré, version 1.");
  await d.getByTitle("Fermer").click();
  await expect(cadre(page, "Kanban").locator(".colonne h2")).toHaveText(["Idées0", "En cours0", "À faire par l'agent0", "Colonne0"]);

  // Le modèle du projet : ses colonnes sont le nouveau défaut.
  await poser(page, "Mon suivi");
  await expect(cadre(page, "Mon suivi").locator(".colonne h2").first()).toHaveText("Idées0");
  // Il s'efface en deux clics ; sa carte reste.
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: /^Effacer (?!pour de bon)/ }).click();
  await page.getByRole("button", { name: /^Effacer pour de bon/ }).click();
  await expect(page.getByText("De ce projet")).toHaveCount(0);
  await page.getByTitle("Fermer").click();
  await expect(carte(page, "Mon suivi")).toHaveCount(1);
});

test("un tableau : saisir, trier, un fichier CSV relu et enregistré", async ({ page }) => {
  const id = await nouveauProjet(page, "Tableau");
  await poser(page, "Tableau");
  const t = cadre(page, "Tableau");
  await premiereLigne(t, "Nom");
  for (const [nom, valeur] of [["Zinc", "9"], ["Argent", "10"]]) {
    if (nom !== "Zinc") await t.getByRole("button", { name: "Ajouter une ligne" }).click();
    await t.locator("tbody tr").last().getByLabel(/^Nom/).fill(nom);
    await t.locator("tbody tr").last().getByLabel(/^Valeur/).fill(valeur);
    await t.locator("tbody tr").last().getByLabel(/^Valeur/).blur();
  }
  // La carte se recharge quand ses réglages changent : lue à cet instant, elle
  // n'a pas encore de colonnes.
  const colonne = (n: number) =>
    t.locator(`tbody td:nth-child(${n}) input`).evaluateAll((l) => l.map((i) => (i as HTMLInputElement).value)).catch(() => null);
  await expect.poll(() => colonne(1)).toEqual(["Zinc", "Argent"]);
  await t.getByRole("button", { name: "Nom" }).click();
  await expect.poll(() => colonne(1)).toEqual(["Argent", "Zinc"]);
  await t.getByRole("button", { name: "Valeur" }).click();
  await expect.poll(() => colonne(2)).toEqual(["9", "10"]);
  await t.getByRole("button", { name: "Supprimer la ligne 1" }).click();
  await expect.poll(() => colonne(1)).toEqual(["Argent"]);

  // Branché à un CSV : guillemets, virgule dans une cellule, deux-points.
  mkdirSync(join(DATA, id, "espace-agents"), { recursive: true });
  const fichier = join(DATA, id, "espace-agents", "m.csv");
  writeFileSync(fichier, 'Pièce;Note\nVis;"M3; inox ""A2"""\n');
  await carte(page, "Tableau").getByRole("button", { name: "Réglages" }).click();
  await page.getByLabel("Fichier CSV").fill("m.csv");
  await page.getByRole("button", { name: "Appliquer" }).click();
  await expect(page.getByRole("dialog").getByRole("status")).toHaveText("Appliqué.");
  await page.getByTitle("Fermer").click();
  await expect.poll(() => colonne(2)).toEqual(['M3; inox "A2"']);
  // Changé sur le disque : relu.
  writeFileSync(fichier, "Pièce;Note\nVis;M4\nÉcrou;M4\n");
  await expect.poll(() => colonne(1)).toEqual(["Vis", "Écrou"]);
  // Modifié ici : enregistré après l'accord de l'humain.
  await t.getByLabel("Note, ligne 2").fill("M4; frein");
  await t.getByLabel("Note, ligne 2").blur();
  await t.getByRole("button", { name: "Enregistrer le fichier" }).click();
  await page.getByRole("button", { name: "Autoriser", exact: true }).click();
  await expect(t.locator("#message")).toHaveText("Fichier enregistré.");
  expect(readFileSync(fichier, "utf8")).toBe('Pièce;Note\nVis;M4\nÉcrou;"M4; frein"\n');
  expect(existsSync(`${fichier}.tmp`)).toBe(false);
  // Ce qu'elle vient d'écrire lui revient du disque : ce n'est pas un
  // changement, et ce qui se saisit juste après reste.
  await page.waitForTimeout(1500);
  await expect(t.locator("#message")).toHaveText("Fichier enregistré.");
  await t.getByLabel("Note, ligne 1").fill("M5");
  await t.getByLabel("Note, ligne 1").blur();
  writeFileSync(fichier, readFileSync(fichier));
  await page.waitForTimeout(1500);
  await expect(t.locator("#message")).toHaveText("Modifications non enregistrées dans le fichier.");
  await expect.poll(() => colonne(2)).toEqual(["M5", "M4; frein"]);
});

test("un modèle de canevas : le brochage saisi dans Électronique s'affiche dans Firmware", async ({ page }) => {
  // Le brochage est sur la deuxième rangée : la fenêtre va jusque-là.
  await page.setViewportSize({ width: 1600, height: 1250 });
  await nouveauProjet(page, "Appareil");
  await poser(page, "Appareil électronique");
  await expect(page.locator(".element.portal")).toHaveCount(3);
  await entrer(page, "Électronique");
  // Le canevas s'ouvre en entier, donc réduit : là, Playwright vise à côté
  // dans une carte.
  await page.getByRole("button", { name: "Revenir à 100 %" }).click();
  const b = cadre(page, "Brochage");
  await premiereLigne(b, "Broche");
  await b.getByLabel("Broche, ligne 1").fill("PA4");
  await b.getByLabel("Signal, ligne 1").fill("CS");
  await b.getByLabel("Signal, ligne 1").blur();
  await page.locator(".crumbs button").first().click();
  await entrer(page, "Firmware");
  await expect(cadre(page, "Brochage reçu").locator("tbody td").nth(0)).toHaveText("PA4");
  await expect(cadre(page, "Brochage reçu").locator("tbody td").nth(1)).toHaveText("CS");
});
