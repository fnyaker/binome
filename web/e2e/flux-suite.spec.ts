import { type Locator, type Page, devices, expect, test } from "@playwright/test";

// Autour d'un flux (docs/flux.md § 2, 4, 6 et 7) : l'avancer pas à pas, le
// rejouer sans rien refaire, revenir à une version d'avant, lui donner une
// adresse, le garder comme modèle, lancer les recettes du projet.

const entetes = { "x-binome-token": "e2e" };

const COMPTER = {
  nom: "Compter",
  description: "Compte les pages et le note.",
  noeuds: [
    { nom: "Départ", sorte: "depart", params: { declencheurs: [{ genre: "apres_commit" }, { genre: "appel_exterieur" }] } },
    { nom: "Pages", sorte: "script", params: { langage: "python", code: "print('{\"pages\": 12}')" } },
    { nom: "Note", sorte: "afficher", params: { titre: "Compte", texte: "{{ pages.sortie.pages }} pages" } },
    { nom: "Résultat", sorte: "resultat", params: { valeur: "{{ pages.sortie.pages }} pages" } },
  ],
  liens: [
    { de: "Départ", vers: "Pages" },
    { de: "Pages", vers: "Note" },
    { de: "Note", vers: "Résultat" },
  ],
};

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}
/** Le flux « Compter », écrit par l'agent puis validé, ouvert dans sa carte. */
async function compter(page: Page, carte: Locator) {
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json creer_flux ${JSON.stringify({ flux: COMPTER })}`);
  await page.locator('button[aria-label="Envoyer"]').click();
  await page.getByRole("group", { name: "Flux à relire" }).getByRole("button", { name: "Relire" }).click();
  await carte.getByRole("button", { name: "Valider" }).click();
  await expect(carte.getByRole("button", { name: "Lancer", exact: true })).toBeEnabled();
  await expect(carte.getByText("Prêt", { exact: true })).toBeVisible();
}
const etape = (carte: Locator, nom: string) => carte.locator(".flux-etape").filter({ has: carte.page().locator("strong", { hasText: nom }) });
async function menu(carte: Locator, nom: string) {
  await carte.getByRole("button", { name: "Actions du flux" }).click();
  await carte.locator(".menu-ligne", { hasText: nom }).click();
}
const deborde = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth > innerWidth);

/** Pas à pas, puis rejoué : les mêmes gestes à la souris et au pouce. */
async function pasPuisRejeu(page: Page, carte: Locator) {
  await menu(carte, "Lancer pas à pas");
  const prete = (nom: string) => carte.getByRole("group", { name: `Étape prête : ${nom}` });
  await expect(carte.locator(".flux-etat")).toContainText("T'attend");
  await prete("Pages").getByRole("button", { name: "Avancer" }).click();
  // Ce qu'elle va écrire se lit avant qu'elle l'écrive.
  await expect(prete("Note")).toContainText("12 pages");
  await expect(prete("Note")).toContainText("« Pages » a donné");
  await expect(page.locator(".element.note")).toHaveCount(0);
  await expect(etape(carte, "Note")).toContainText("Prête");
  // photo: pas-a-pas
  await prete("Note").getByRole("button", { name: "Dérouler le reste" }).click();
  await expect(carte.locator(".flux-etat")).toContainText("Réussi");
  await expect(page.locator(".element.note")).toHaveCount(1);

  await etape(carte, "Note").locator("button").first().click();
  await carte.getByRole("button", { name: "Repartir d'ici" }).click();
  const panneau = carte.getByRole("complementary", { name: "Rejouer" });
  await expect(panneau.getByLabel("À partir de")).toHaveValue(/.+/);
  await expect(panneau.getByLabel(/^Refaire aussi/)).toHaveCount(0);
  await panneau.getByLabel("À partir de").selectOption({ label: "Du début" });
  await expect(panneau.getByLabel(/^Refaire aussi : Pages, Note/)).not.toBeChecked();
  // photo: rejouer
  await panneau.getByRole("button", { name: "Rejouer", exact: true }).click();
  await expect(carte.getByRole("complementary", { name: "Détail" })).toContainText("Rejoue une exécution d'avant");
  await expect(carte.locator(".flux-etat")).toContainText("Réussi");
  await etape(carte, "Pages").locator("button").first().click();
  await expect(carte.getByText("Repris tel quel", { exact: false })).toBeVisible();
  // photo: repris
}

/** Une version d'avant revient, et le flux devient un modèle. */
async function versionsEtModele(carte: Locator) {
  await menu(carte, "Versions");
  const versions = carte.getByRole("complementary", { name: "Versions du flux" });
  await expect(versions.locator(".flux-version")).toHaveCount(2);
  await versions.locator(".flux-ligne-ouvrir").last().click();
  await expect(versions).toContainText("Changé depuis");
  await expect(versions.getByLabel("Maintenant").first()).toContainText("Compter mieux");
  // photo: versions
  await versions.getByRole("button", { name: "Revenir à cette version" }).click();
  await expect(carte.getByLabel("Nom du flux")).toHaveValue("Compter");

  await menu(carte, "Garder comme modèle du projet");
  await expect(carte.getByText("Gardé : « Nouveau flux » le propose dans ce projet.")).toBeVisible();
  await carte.getByRole("button", { name: "Tous les flux" }).click();
  await carte.getByRole("button", { name: "Nouveau flux", exact: true }).first().click();
  await expect(carte.getByText("De ce projet")).toBeVisible();
  await expect(carte.getByRole("button", { name: /^Juges avant de finir/ })).toBeVisible();
  // photo: modeles
  await carte.locator(".flux-neufs .flux-modele", { hasText: "Compter" }).click();
  await expect(carte.getByLabel("Nom du flux")).toHaveValue("Compter 2");
}

async function renommer(carte: Locator, nom: string) {
  await carte.getByLabel("Nom du flux").fill(nom);
  await carte.getByLabel("Nom du flux").press("Enter");
}

test.describe("à l'ordinateur", () => {
  test.use({ viewport: { width: 1440, height: 900 } });

  test("un flux avance pas à pas, puis se rejoue sans rien refaire", async ({ page }) => {
    await nouveauProjet(page, "Rejouer");
    const carte = page.locator(".element.carte").first();
    await compter(page, carte);
    await pasPuisRejeu(page, carte);
  });

  test("un agent parti laisse ses étapes, confiées à un autre d'un clic", async ({ page }) => {
    await nouveauProjet(page, "Relève");
    const projets: { id: string; name: string }[] = await (await page.request.get("/api/projects", { headers: entetes })).json();
    const { id } = projets.find((p) => p.name === "Relève")!;
    await page.getByRole("button", { name: "+ Flux", exact: true }).click();
    const carte = page.locator(".element.carte").first();
    await carte.locator(".flux-modele", { hasText: "Juges avant de finir" }).click();
    await expect(carte.getByText("Prêt", { exact: true })).toBeVisible();
    await expect(carte.getByRole("group", { name: "Étapes sans agent" })).toHaveCount(0);

    const agents = [{ id: "zoe", name: "Zoé", harness: "opencode" }];
    expect((await page.request.put(`/api/projects/${id}/settings`, { headers: entetes, data: { agents } })).status()).toBe(200);
    await expect(page.locator('[data-author-kind="system"]').last()).toContainText("« Juges avant de finir » (Demande tenue");
    // Le réglage est venu d'ailleurs : la page lit ses agents en s'ouvrant.
    await page.reload();
    await expect(page.locator(".agent-pill")).toContainText("Zoé");
    await carte.getByRole("button", { name: "Étapes sans agent" }).click();
    const sans = carte.getByRole("group", { name: "Étapes sans agent" });
    await expect(sans).toContainText("3 étapes n'ont pas d'agent");
    await sans.getByRole("button", { name: "Zoé" }).click();
    await expect(sans).toHaveCount(0);
    await expect(carte.getByText("Prêt", { exact: true })).toBeVisible();
  });

  test("ses versions, son modèle et son adresse", async ({ page }) => {
    await nouveauProjet(page, "Garder");
    const carte = page.locator(".element.carte").first();
    await compter(page, carte);
    await renommer(carte, "Compter mieux");
    await versionsEtModele(carte);

    // Une adresse secrète, montrée une fois, le lance de l'extérieur.
    await carte.getByRole("button", { name: "Tous les flux" }).click();
    await carte.getByRole("button", { name: /^Compter(?! 2)/ }).first().click();
    await menu(carte, "Ce qui le lance");
    await expect(carte.getByText("Un commit vient d'être fait")).toBeVisible();
    await carte.getByRole("button", { name: "Créer l'adresse" }).click();
    const adresse = await carte.locator(".flux-adresse").first().textContent();
    // photo: adresse
    const r = await page.request.post(adresse!, { data: {} });
    expect(r.status()).toBe(202);
    await expect(page.locator(".element.note textarea")).toHaveValue("Compte\n\n12 pages");
    await carte.getByRole("button", { name: "Retirer l'adresse" }).click();
    await carte.getByRole("button", { name: "Retirer quand même" }).click();
    await expect(carte.getByRole("button", { name: "Créer l'adresse" })).toBeVisible();
    expect((await page.request.post(adresse!, { data: {} })).status()).toBe(404);
  });

  test("une adresse créée avant la fin de la lecture reste à l'écran", async ({ page }) => {
    await nouveauProjet(page, "Vite");
    const carte = page.locator(".element.carte").first();
    await compter(page, carte);
    // La lecture d'ouverture a vu « aucune adresse », et répond après la création.
    let laisser = () => {};
    const creee = new Promise<void>((ok) => (laisser = ok));
    let relue = false;
    await page.route(/\/flux\/[^/]+\/adresse$/, async (route) => {
      if (route.request().method() !== "GET") return route.fallback();
      const r = await route.fetch();
      await creee;
      await route.fulfill({ response: r });
      relue = true;
    });
    await menu(carte, "Ce qui le lance");
    const creation = page.waitForResponse((r) => /\/adresse$/.test(r.url()) && r.request().method() !== "GET");
    await carte.getByRole("button", { name: "Créer l'adresse" }).click();
    await creation;
    await expect(carte.locator(".flux-adresse").first()).toBeVisible();
    laisser();
    await expect.poll(() => relue).toBe(true);
    await page.waitForTimeout(300);
    await expect(carte.locator(".flux-adresse").first()).toBeVisible();
  });

  test("ouvertes juste après un changement, les versions rattrapent la dernière", async ({ page }) => {
    await nouveauProjet(page, "Rattraper");
    const carte = page.locator(".element.carte").first();
    await compter(page, carte);
    await renommer(carte, "Compter mieux");
    // Le moteur n'a pas encore rangé le nouveau nom quand la liste se lit.
    let lectures = 0;
    await page.route(/\/flux\/[^/]+\/versions$/, async (route) => {
      const r = await route.fetch();
      await route.fulfill({ response: r, json: lectures++ ? await r.json() : [] });
    });
    await menu(carte, "Versions");
    await expect(carte.getByRole("complementary", { name: "Versions du flux" }).locator(".flux-version")).toHaveCount(2);
    expect(lectures).toBeGreaterThan(1);
  });

  test("une étape lance des recettes du projet", async ({ page }) => {
    await nouveauProjet(page, "Recettes");
    await page.getByRole("button", { name: "+ Flux", exact: true }).click();
    const carte = page.locator(".element.carte").first();
    await carte.getByRole("button", { name: /^Compiler puis montrer/ }).click();
    await etape(carte, "Compiler et montrer").locator("button").first().click();
    await expect(carte.getByLabel("Langage")).toHaveValue("recette");
    await expect(carte.getByLabel("Recettes, une par ligne")).toHaveValue("construire?\nmontrer?");
    // photo: recettes
    await carte.getByLabel("Recettes, une par ligne").fill("deployer");
    await expect(carte.getByText(/« deployer » publie le projet/)).toBeVisible();
    await carte.getByLabel("Recettes, une par ligne").fill("absente");
    await expect(carte.getByText("Prêt", { exact: true })).toBeVisible();
    await carte.getByRole("button", { name: "Fermer le panneau" }).click();
    await carte.getByRole("button", { name: "Lancer", exact: true }).click();
    await expect(carte.getByRole("complementary", { name: "Détail" })).toContainText("Le projet n'a pas de recettes", { timeout: 15_000 });
  });
});

test.describe("sur téléphone", () => {
  const { defaultBrowserType: _, ...telephone } = devices["iPhone 13"];
  test.use(telephone);

  test("pas à pas, rejeu, versions et modèles au pouce", async ({ page }) => {
    await nouveauProjet(page, "Pouce");
    const carte = page.locator(".carte-ouverte");
    await compter(page, carte);
    await renommer(carte, "Compter mieux");
    await versionsEtModele(carte);
    expect(await deborde(page)).toBe(false);
    await menu(carte, "Lancer pas à pas");
    await expect(carte.getByRole("group", { name: "Étape prête : Pages" })).toBeVisible();
    // photo: pas-a-pas
    await carte.getByRole("button", { name: "Dérouler le reste" }).tap();
    await expect(carte.locator(".flux-etat")).toContainText("Réussi");
    await carte.getByRole("button", { name: "Rejouer", exact: true }).tap();
    const panneau = carte.getByRole("complementary", { name: "Rejouer" });
    await expect(panneau.getByLabel(/^Refaire aussi/)).toBeVisible();
    // photo: rejouer
    expect(await deborde(page)).toBe(false);
    await panneau.getByRole("button", { name: "Rejouer", exact: true }).tap();
    await expect(carte.locator(".flux-etat")).toContainText("Réussi");
  });
});
