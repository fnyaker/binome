import { type Page, expect, test } from "@playwright/test";

// La ligne du temps (docs/reperes.md § 5) sur le vrai moteur : revoir un
// canevas moment par moment, le reprendre, l'annuler.

test.use({ viewport: { width: 1440, height: 900 } });

const entetes = { "x-binome-token": "e2e" };

async function projet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeAttached();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  return projets.find((x: { name: string }) => x.name === nom).id as string;
}

/** L'agent (faux harness) appelle un outil, et finit. */
async function outil(page: Page, nom: string, args: unknown) {
  const finis = page.locator("article.chat-message[data-author-kind='agent'][data-status='done']");
  const avant = await finis.count();
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json ${nom} ${JSON.stringify(args)}`);
  await page.locator('button[aria-label="Envoyer"]').click();
  await expect(finis).toHaveCount(avant + 1, { timeout: 15_000 });
}

/** Une note, une carte à code, puis la note s'en va. */
async function histoire(page: Page) {
  await outil(page, "ajouter_note", { texte: "Première idée", x: 0, y: 0 });
  await outil(page, "creer_carte", { titre: "Compteur", html: "<p>SECRET-DU-CODE</p>", x: 300, y: 0 });
  await page.locator(".element.note .handle").click({ position: { x: 60, y: 8 } });
  await page.keyboard.press("Delete");
  await expect(page.locator(".element.note")).toHaveCount(0);
}

const barre = (page: Page) => page.getByRole("region", { name: "Revoir ce canevas" });
const curseur = (page: Page) => barre(page).getByRole("slider", { name: "Moment" });
const passes = (page: Page) => page.locator(".temps-element");

async function revoir(page: Page) {
  await page.getByRole("button", { name: "Options du canevas" }).click();
  await page.getByRole("button", { name: "Revoir", exact: true }).click();
  await expect(curseur(page)).toBeFocused();
  // Les touches ne servent qu'une fois l'historique lu.
  await expect(barre(page)).toHaveAttribute("aria-busy", "false");
}

test("revoir au clavier : ce qui apparaît et part se voit, rien ne se change, et reprendre s'annule", async ({ page }) => {
  await projet(page, "Revoir");
  await histoire(page);
  await revoir(page);
  // Le dernier moment : la note vient de partir.
  await expect(passes(page).filter({ hasText: "Première idée" })).toHaveAttribute("data-marque", "parti");
  await expect(curseur(page)).toHaveAttribute("aria-valuetext", /suppression/);
  const reprendre = barre(page).getByRole("button", { name: "Reprendre ce moment" });
  await expect(reprendre).toBeDisabled();
  // Le présent est caché ; son code n'est pas dans le passé.
  await expect(page.locator(".element.carte")).toBeHidden();
  await expect(page.locator(".temps-monde")).not.toContainText("SECRET-DU-CODE");
  await expect(page.locator(".temps-monde iframe")).toHaveCount(0);

  await page.keyboard.press("ArrowLeft");
  await expect(passes(page).filter({ hasText: "Compteur" })).toHaveAttribute("data-marque", "neuf");
  await expect(passes(page).filter({ hasText: "Première idée" })).not.toHaveAttribute("data-marque");
  await expect(barre(page)).toContainText("1 ajouté");

  // Ni double-clic, ni menu, ni raccourci : rien ne s'y change.
  await page.locator(".viewport").dblclick({ position: { x: 600, y: 500 } });
  await page.keyboard.press("Control+z");
  await page.locator(".viewport").click({ button: "right", position: { x: 600, y: 500 } });
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(page.locator(".element")).toHaveCount(1);

  await reprendre.click();
  await expect(barre(page)).toHaveCount(0);
  await expect(page.locator(".element.note textarea")).toHaveValue("Première idée");
  await expect(page.locator(".element.carte")).toBeVisible();
  const avis = page.locator(".avis", { hasText: "Canevas remis au" });
  await avis.getByRole("button", { name: "Annuler", exact: true }).click();
  await expect(page.locator(".element.note")).toHaveCount(0);
  await expect(page.locator(".element.carte")).toBeVisible();
});

test("la lecture avance jusqu'au bout, les changements des autres se comptent, Échap revient au présent", async ({ page }) => {
  await projet(page, "Lecture");
  await histoire(page);
  await revoir(page);
  const max = await curseur(page).getAttribute("max");
  await curseur(page).focus();
  await page.keyboard.press("Home");
  await expect(curseur(page)).toHaveValue("0");
  await page.keyboard.press(" ");
  await expect(barre(page).getByRole("button", { name: "Mettre en pause" })).toBeVisible();
  // Plus vite, une fois vu qu'elle tourne : elle finirait avant qu'on regarde.
  await barre(page).getByRole("radio", { name: "×4" }).check();
  await expect(curseur(page)).toHaveValue(max!, { timeout: 10_000 });
  await expect(barre(page).getByRole("button", { name: "Lire" })).toBeVisible();

  // L'agent continue pendant ce temps.
  await outil(page, "ajouter_note", { texte: "Arrivée depuis", x: 0, y: 400 });
  await expect(barre(page)).toContainText("1 changement depuis", { timeout: 10_000 });
  await expect(passes(page).filter({ hasText: "Arrivée depuis" })).toHaveCount(0);
  await barre(page).getByRole("button", { name: "Montrer" }).click();
  await expect(passes(page).filter({ hasText: "Arrivée depuis" })).toHaveAttribute("data-marque", "neuf");

  await page.keyboard.press("Escape");
  await expect(barre(page)).toHaveCount(0);
  await expect(page.locator(".element.note textarea")).toHaveValue("Arrivée depuis");
  await expect(page.getByRole("button", { name: "Options du canevas" })).toBeFocused();
});

test("un geste encore en route compte déjà, et un moment qui continue se relit", async ({ page, context }) => {
  // Le moteur reçoit tout avec du retard, dans l'ordre.
  let retard = 0;
  await page.routeWebSocket(/\/ws/, (ws) => {
    const moteur = ws.connectToServer();
    ws.onMessage((m) => void (retard ? setTimeout(() => moteur.send(m), retard) : moteur.send(m)));
  });
  await projet(page, "Retard");
  await outil(page, "ajouter_note", { texte: "Partie", x: 0, y: 0 });
  await outil(page, "ajouter_note", { texte: "Restée", x: 0, y: 300 });
  retard = 900;
  await page.locator(".element.note .handle").first().click({ position: { x: 60, y: 8 } });
  await page.keyboard.press("Delete");
  await revoir(page);
  await expect(curseur(page)).toHaveAttribute("aria-valuetext", /suppression/);
  await expect(passes(page).filter({ hasText: "Partie" })).toHaveAttribute("data-marque", "parti");
  await page.keyboard.press("Escape");

  // Un autre onglet, la même personne : la note bouge, encore et encore.
  retard = 0;
  const autre = await context.newPage();
  await autre.goto("/#token=e2e");
  await autre.goto(page.url());
  await autre.locator(".element.note .handle").click({ position: { x: 60, y: 8 } });
  await autre.keyboard.press("ArrowRight");
  const la = async (p: Page, s: string) => p.locator(s).evaluate((e) => parseFloat((e as HTMLElement).style.left) || new DOMMatrix(getComputedStyle(e).transform).e);
  await expect.poll(() => la(page, ".element.note")).toBeGreaterThan(0);
  await revoir(page);
  const avant = await la(page, ".temps-element");
  await autre.keyboard.press("ArrowRight");
  await autre.keyboard.press("ArrowRight");
  await expect.poll(() => la(page, ".temps-element"), { timeout: 10_000 }).toBeGreaterThan(avant);
  await autre.close();
});

test("projet archivé : revoir oui, reprendre non ; un canevas neuf n'a rien à revoir", async ({ page }) => {
  const id = await projet(page, "Archivé");
  await page.keyboard.press("Control+k");
  await page.keyboard.type("revoir ce canevas");
  await page.keyboard.press("Enter");
  await expect(barre(page)).toContainText("Rien ne s'est encore passé sur ce canevas.");
  await page.keyboard.press("Escape");
  await histoire(page);
  const infos = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const p = infos.find((x: { id: string }) => x.id === id);
  await page.request.put(`/api/projects/${id}/settings`, { headers: entetes, data: { ...p, archived: true } });
  await page.reload();
  await expect(page.locator(".element.carte")).toBeVisible();
  await revoir(page);
  await page.keyboard.press("ArrowLeft");
  await expect(passes(page).filter({ hasText: "Première idée" })).toBeVisible();
  await expect(barre(page)).toContainText("Projet archivé : le passé se regarde, sans y revenir.");
  await expect(barre(page).getByRole("button", { name: "Reprendre ce moment" })).toBeDisabled();
  const refus = await page.request.post(`/api/projects/${id}/moments/1/reprendre`, { headers: entetes, data: { canevas: "root", nom: "x" } });
  expect(refus.status()).toBe(403);
});

test.describe("sur un téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la barre tient dans l'écran, le bouton retour la ferme", async ({ page }) => {
    await projet(page, "Temps au pouce");
    await outil(page, "ajouter_note", { texte: "Première idée", x: 0, y: 0 });
    await outil(page, "ajouter_note", { texte: "Seconde idée", x: 0, y: 200 });
    await page.locator(".barre-vues").getByRole("tab", { name: "Canevas" }).tap();
    await page.getByRole("button", { name: "Options du canevas" }).tap();
    await page.getByRole("button", { name: "Revoir", exact: true }).tap();
    await barre(page).getByRole("button", { name: "Moment précédent" }).tap();
    await expect(passes(page)).toHaveCount(1);
    const boite = (await barre(page).boundingBox())!;
    expect(boite.x).toBeGreaterThanOrEqual(0);
    expect(boite.x + boite.width).toBeLessThanOrEqual(390);
    for (const b of await barre(page).getByRole("button").all()) expect((await b.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await page.goBack();
    await expect(barre(page)).toHaveCount(0);
    await expect(page.locator(".barre-vues")).toBeVisible();
  });
});

test("un cadre plié se revoit plié ; un signet ramène au présent", async ({ page }) => {
  await projet(page, "Revoir un cadre");
  await outil(page, "ajouter_note", { texte: "Dedans", x: 0, y: 0 });
  await page.locator(".element.note .handle").click({ position: { x: 60, y: 8 } });
  await page.keyboard.press("Control+g");
  await page.keyboard.type("Boîte");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Options du canevas" }).click();
  await page.getByRole("button", { name: "Garder cette vue…" }).click();
  await page.getByRole("dialog", { name: "Garder cette vue" }).getByLabel("Nom").fill("Ici");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Plier le cadre" }).click();
  await expect(page.locator(".element.note")).toBeHidden();
  await revoir(page);
  await expect(passes(page)).toHaveCount(1);
  await expect(passes(page)).toContainText("Boîte");
  await expect(page.locator(".cadre")).toBeHidden();
  await page.keyboard.press("ArrowLeft");
  await expect(passes(page).filter({ hasText: "Dedans" })).toBeVisible();
  await page.getByRole("list", { name: "Signets" }).getByRole("button", { name: "Ici", exact: true }).click();
  await expect(barre(page)).toHaveCount(0);
  await expect(page.locator(".cadre")).toBeVisible();
});
