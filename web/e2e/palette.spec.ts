import { type Page, expect, test } from "@playwright/test";

// La palette (docs/reperes.md § 1) sur le vrai moteur : trouver et faire
// n'importe quoi au clavier, aller à une carte d'un autre canevas, retrouver
// un contenu, et tout cela sur un téléphone.

test.use({ viewport: { width: 1440, height: 900 } });

const entetes = { "x-binome-token": "e2e" };

async function projet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode", theme: "system" } });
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

const palette = (page: Page) => page.getByRole("dialog", { name: "Chercher et agir" });
const champ = (page: Page) => page.getByRole("combobox", { name: "Chercher ou agir" });
const choisie = (page: Page) => palette(page).getByRole("option", { selected: true });
const groupe = (page: Page, nom: string) => palette(page).getByRole("group", { name: nom });

async function ouvrir(page: Page, saisie = "") {
  await page.keyboard.press("Control+k");
  await expect(champ(page)).toBeFocused();
  if (saisie) await page.keyboard.type(saisie);
}

async function note(page: Page, texte: string) {
  await page.getByRole("button", { name: "+ Note" }).click();
  await expect(page.locator(".element.note.selected textarea")).toBeFocused();
  await page.keyboard.type(texte);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
}

test("Ctrl+K mène à une carte d'un autre canevas, puis en ramène", async ({ page }) => {
  await projet(page, "Aller loin");
  await page.getByRole("button", { name: "+ Sous-canevas" }).click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("Électronique");
  await page.keyboard.press("Escape");
  await page.locator(".sidebar").getByRole("button", { name: "Électronique", exact: true }).click();
  await note(page, "Choisir le régulateur\nlinéaire ou à découpage");
  await page.locator(".sidebar").getByRole("button", { name: "Canevas principal" }).click();
  await expect(page.locator(".element.note")).toHaveCount(0);

  // Sans accent ni majuscule ; le champ garde le focus, la ligne choisie se dit.
  await ouvrir(page, "REGUL");
  await expect(choisie(page)).toContainText("Choisir le régulateur");
  await expect(choisie(page)).toContainText("Électronique");
  await expect(champ(page)).toHaveAttribute("aria-activedescendant", (await choisie(page).getAttribute("id"))!);
  await page.keyboard.press("Enter");
  await expect(palette(page)).toHaveCount(0);
  await expect(page.locator(".element.note.selected")).toBeVisible();
  await expect(page.locator(".crumbs [aria-current]")).toHaveText("Électronique");

  // Vide, elle propose d'abord d'où l'on vient.
  await ouvrir(page);
  await expect(groupe(page, "Ouverts récemment").getByRole("option").nth(1)).toContainText("Canevas principal");
  await expect(groupe(page, "Ouverts récemment")).not.toContainText("Canevas dans Canevas principal");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(page.locator(".crumbs [aria-current]")).toHaveText("Canevas principal");
});

test("une action se fait, celle qui n'a pas de sens ici ne se montre pas, le focus revient", async ({ page }) => {
  await projet(page, "Agir");
  const message = page.locator('textarea[aria-label="Message"]');
  await message.focus();
  await ouvrir(page, "supprimer");
  await expect(palette(page).getByRole("option", { name: /Supprimer le choix/ })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(palette(page)).toHaveCount(0);
  await expect(message).toBeFocused();
  // Ctrl+K la referme aussi.
  await ouvrir(page);
  await page.keyboard.press("Control+k");
  await expect(palette(page)).toHaveCount(0);

  await ouvrir(page, "nouvelle note");
  await expect(choisie(page)).toContainText("Double-clic");
  await page.keyboard.press("Enter");
  await expect(page.locator(".element.note textarea")).toBeFocused();
  await page.keyboard.type("Posée au clavier");
  await page.keyboard.press("Escape");
  await expect(page.locator(".element.note.selected")).toBeVisible();
  await ouvrir(page, "suppr");
  await expect(choisie(page)).toContainText("Supprimer le choix");
  await page.keyboard.press("Enter");
  await expect(page.locator(".element.note")).toHaveCount(0);

  // `>` : les actions seules ; les flèches tournent en boucle.
  await ouvrir(page, "> theme");
  await expect(palette(page).getByRole("group")).toHaveCount(1);
  await expect(palette(page).getByRole("option", { name: /Thème du système/ })).toHaveCount(0);
  const premiere = await choisie(page).textContent();
  await page.keyboard.press("ArrowUp");
  await expect(choisie(page)).not.toHaveText(premiere!);
  await page.keyboard.press("ArrowDown");
  await expect(choisie(page)).toHaveText(premiere!);
  await champ(page).fill("> theme papier");
  await page.keyboard.press("Enter");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "papier");
  await expect.poll(async () => (await (await page.request.get("/api/settings", { headers: entetes })).json()).theme).toBe("papier");
  await ouvrir(page, "theme du systeme");
  await page.keyboard.press("Enter");
  await expect(page.locator("html")).not.toHaveAttribute("data-theme");

  await ouvrir(page, "zzzz");
  await expect(palette(page)).toContainText("Rien trouvé pour « zzzz ».");
});

test("un agent qui travaille ne remplace pas les lignes sous la souris", async ({ page, context }) => {
  await projet(page, "Lignes stables");
  await note(page, "Régler la vis mère");
  const autre = await context.newPage();
  await autre.goto("/#token=e2e");
  await autre.goto(page.url());
  await expect(autre.locator(".element.note")).toHaveCount(1);

  await ouvrir(page, "vis");
  const ligne = groupe(page, "Aller à").getByRole("option", { name: /Régler la vis mère/ });
  const posee = (await ligne.elementHandle())!;
  await outil(autre, "ajouter_note", { texte: "Ranger les vis", x: 400, y: 0 });
  await expect(groupe(page, "Aller à").getByRole("option", { name: /Ranger les vis/ })).toBeVisible();
  // La même ligne, pas une copie : un clic commencé dessus aboutit.
  expect(await posee.evaluate((e) => e.isConnected)).toBe(true);
  await posee.click();
  await expect(page.locator(".element.note.selected textarea")).toHaveValue("Régler la vis mère");
});

test("un réglage s'ouvre à sa place ; une autre fenêtre garde le clavier", async ({ page }) => {
  await projet(page, "Régler");
  await ouvrir(page, "sensibilite du micro");
  await page.keyboard.press("Enter");
  const reglages = page.getByRole("dialog", { name: "Réglages" });
  await expect(reglages.getByRole("tabpanel", { name: "Voix" })).toBeVisible();
  await page.keyboard.press("Control+k");
  await expect(palette(page)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await ouvrir(page, "réglages du projet : apparence");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog", { name: "Réglages du projet" }).getByRole("tabpanel", { name: "Apparence et archivage" })).toBeVisible();
  await page.keyboard.press("Escape");
  await ouvrir(page);
  await page.keyboard.press("Escape");
  await page.keyboard.press("?");
  await expect(page.getByRole("dialog", { name: "Raccourcis clavier" })).toContainText("Chercher et agir");
});

test("un mot du contenu se retrouve, avec son extrait ; une note de mémoire s'ouvre dans sa carte", async ({ page }) => {
  await projet(page, "Contenu");
  await note(page, "Alimentation\nLe condensateur de sortie fait dix microfarads.");
  await outil(page, "retenir", { titre: "Fournisseur", texte: "Les potentiomètres viennent de Toulouse." });
  await expect(async () => {
    await ouvrir(page, "condensateur");
    try {
      await expect(groupe(page, "Dans le contenu").getByRole("option", { name: /Alimentation/ })).toBeVisible({ timeout: 1500 });
    } catch (e) {
      await page.keyboard.press("Escape");
      throw e;
    }
  }).toPass({ timeout: 20_000 });
  await expect(palette(page).locator("mark").first()).toHaveText("condensateur");
  await champ(page).fill("potentiometres");
  const souvenir = palette(page).getByRole("option", { name: /^Fournisseur/ });
  await expect(souvenir).toBeVisible({ timeout: 10_000 });
  await souvenir.click();
  await expect(page.locator(".conn-note", { hasText: "Fournisseur" })).toBeVisible({ timeout: 10_000 });
});

test("la recherche éteinte se dit et mène à son réglage ; un autre projet s'ouvre", async ({ page }) => {
  await projet(page, "Autre projet visé");
  const id = await projet(page, "Recherche éteinte");
  const infos = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const p = infos.find((x: { id: string }) => x.id === id);
  // Éteinte pendant que la palette est ouverte : elle l'apprend.
  // Un mot qu'aucun réglage ne contient (« tension » est dans « extension »).
  await ouvrir(page, "voltage");
  const eteinte = palette(page).getByText("La recherche dans le contenu est éteinte.");
  await expect(palette(page).getByText(/^Rien trouvé/)).toBeVisible();
  await expect(eteinte).toHaveCount(0);
  await page.request.put(`/api/projects/${id}/settings`, { headers: entetes, data: { agents: p.agents, knowledge: "off" } });
  await expect(eteinte).toBeVisible();
  await palette(page).getByRole("button", { name: "Ouvrir le réglage" }).click();
  await expect(page.getByRole("dialog", { name: "Réglages du projet" }).locator('[data-reglage="Recherche dans le projet"]')).toBeVisible();
  await page.keyboard.press("Escape");

  await ouvrir(page, "autre projet vis");
  await expect(choisie(page)).toContainText("Autre projet visé");
  await page.keyboard.press("Enter");
  await expect(page.locator(".project-name")).toHaveValue("Autre projet visé");
  await ouvrir(page, "revenir");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "Binome" })).toBeVisible();
  await page.getByRole("button", { name: "Chercher et agir" }).click();
  await page.keyboard.type("nouveau projet");
  await page.keyboard.press("Enter");
  await expect(page.locator(".new-project input")).toBeFocused();
});

test.describe("sur un téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("« Chercher » l'ouvre en plein écran, le bouton retour la ferme", async ({ page }) => {
    await projet(page, "Au pouce");
    await outil(page, "ajouter_note", { texte: "Acheter des vis M3", x: 0, y: 0 });
    const bouton = page.locator(".barre-haut").getByRole("button", { name: "Chercher et agir" });
    await bouton.tap();
    await expect(palette(page)).toBeVisible();
    // Une fois l'ouverture finie.
    await expect.poll(() => palette(page).boundingBox()).toEqual({ x: 0, y: 0, width: 390, height: 844 });
    await page.goBack();
    await expect(palette(page)).toHaveCount(0);
    await expect(page.locator(".barre-haut")).toBeVisible();

    await bouton.tap();
    await champ(page).fill("vis m3");
    const ligne = palette(page).getByRole("option", { name: /Acheter des vis M3/ }).first();
    expect((await ligne.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await ligne.tap();
    await expect(page.getByRole("main", { name: "Carte ouverte" }).locator("textarea")).toHaveValue("Acheter des vis M3");
    await expect(palette(page)).toHaveCount(0);
    await page.goBack();
    await expect(page.locator(".barre-vues")).toBeVisible();
  });
});

test("un cadre se groupe, un signet se garde et se retrouve, depuis la palette", async ({ page }) => {
  await projet(page, "Repères par la palette");
  await outil(page, "ajouter_note", { texte: "Une", x: 0, y: 0 });
  await outil(page, "ajouter_note", { texte: "Deux", x: 0, y: 300 });
  await expect(page.locator(".element.note")).toHaveCount(2);
  // Rien n'est choisi : rien à grouper.
  await ouvrir(page, "grouper");
  await expect(palette(page).getByRole("option", { name: /Grouper le choix/ })).toHaveCount(0);
  await champ(page).fill("tout choisir");
  await page.keyboard.press("Enter");
  await ouvrir(page, "grouper");
  await expect(choisie(page)).toContainText("Ctrl+G");
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Titre du cadre")).toBeFocused();
  await page.keyboard.type("Premières idées");
  await page.keyboard.press("Enter");

  await ouvrir(page, "garder cette vue");
  await page.keyboard.press("Enter");
  await page.getByRole("dialog", { name: "Garder cette vue" }).getByLabel("Nom").fill("Table ronde");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Agrandir la vue" }).click();
  await page.getByRole("button", { name: "Agrandir la vue" }).click();
  await expect(page.getByRole("button", { name: "Revenir à 100 %" })).not.toHaveText("100 %");
  const zoom = await page.getByRole("button", { name: "Revenir à 100 %" }).textContent();
  await ouvrir(page, "table ronde");
  await expect(choisie(page)).toContainText("Signet dans Canevas principal");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Revenir à 100 %" })).not.toHaveText(zoom!);

  // Le cadre se trouve par son nom.
  await ouvrir(page, "premieres idees");
  await expect(choisie(page)).toContainText("Cadre dans Canevas principal");
  await page.keyboard.press("Enter");
  await expect(page.locator(".cadre")).toHaveClass(/selected/);
});
