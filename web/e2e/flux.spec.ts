import { type Locator, type Page, devices, expect, test } from "@playwright/test";

// Les flux de travail (docs/flux.md) : on en dessine un à la souris, on le
// lance, on le suit, on l'arrête ; un flux d'agent se relit, ses questions se
// répondent dans la conversation ou sur le canevas ; une carte en lance un.

const entetes = { "x-binome-token": "e2e" };

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}
/** L'agent (faux harness) appelle un outil. */
async function outil(page: Page, nom: string, args: unknown) {
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json ${nom} ${JSON.stringify(args)}`);
  await page.locator('button[aria-label="Envoyer"]').click();
}
const etape = (carte: Locator, nom: string) => carte.locator(".flux-etape").filter({ has: carte.page().locator("strong", { hasText: nom }) });
const port = (carte: Locator, nom: string, sortie = "sortie") => etape(carte, nom).locator(`[data-sortie="${sortie}"]`);
const milieu = async (l: Locator) => {
  const b = (await l.boundingBox())!;
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
};
async function tirer(page: Page, de: Locator, vers: { x: number; y: number }) {
  const a = await milieu(de);
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move((a.x + vers.x) / 2, (a.y + vers.y) / 2, { steps: 4 });
  await page.mouse.move(vers.x, vers.y, { steps: 4 });
  await page.mouse.up();
}

test("« + Flux » attend la liste des modèles au lieu d'échouer, et ne pose qu'une carte", async ({ page }) => {
  let rendre = () => {};
  const retenue = new Promise<void>((r) => (rendre = r));
  await page.route("**/api/projects/*/modeles", async (route) => {
    await retenue;
    await route.continue();
  });
  await nouveauProjet(page, "Flux pressé");
  const bouton = page.getByRole("button", { name: "+ Flux", exact: true });
  await bouton.click();
  await bouton.click();
  await expect(page.getByText("modèle introuvable")).toHaveCount(0);
  rendre();
  await expect(page.locator(".element.carte").getByRole("button", { name: /^Compiler puis montrer/ })).toBeVisible();
  await expect(page.locator(".element.carte")).toHaveCount(1);
});

const PUBLIER = {
  nom: "Publier",
  description: "Compte, demande, publie.",
  noeuds: [
    { nom: "Départ", sorte: "depart", params: { declencheurs: [{ genre: "outil" }] } },
    { nom: "Compter", sorte: "script", params: { langage: "python", code: "print('{\"pages\": 12}')" } },
    {
      nom: "Garder",
      sorte: "saisie",
      params: { texte: "Il y a {{ compter.sortie.pages }} pages.", champs: [{ nom: "titre" }, { nom: "ton", type: "choix", choix: ["simple", "savant"] }], carte: true },
    },
    { nom: "Accord", sorte: "validation", params: { texte: "Publier « {{ garder.sortie.titre }} » ?" } },
    { nom: "Note", sorte: "afficher", params: { titre: "Publié", texte: "{{ garder.sortie.titre }}, {{ garder.sortie.ton }}" } },
    { nom: "Non", sorte: "resultat", params: { refus: true, valeur: "{{ accord.sortie.commentaire }}" } },
  ],
  liens: [
    { de: "Départ", vers: "Compter" },
    { de: "Compter", vers: "Garder" },
    { de: "Garder", vers: "Accord" },
    { de: "Accord", sortie: "accepte", vers: "Note" },
    { de: "Accord", sortie: "refuse", vers: "Non" },
  ],
};

test.describe("à la souris", () => {
  test.use({ viewport: { width: 1600, height: 1000 } });

  test("on dessine un flux, on le lance, on le suit et on l'arrête", async ({ page }) => {
    await nouveauProjet(page, "Dessiner");
    await page.getByRole("button", { name: "+ Flux", exact: true }).click();
    const carte = page.locator(".element.carte");
    await expect(carte).toContainText("Aucun flux pour l'instant");
    await carte.getByRole("button", { name: /Partir de zéro/ }).click();
    await carte.getByLabel("Nom du flux").fill("Saluer");
    await carte.getByLabel("Nom du flux").press("Enter");
    await expect(carte.locator(".flux-etape")).toHaveCount(2);
    // Ce qui manque se dit sur l'étape, et le bouton y mène.
    await expect(carte.getByText("Prêt", { exact: true })).toBeVisible();
    await etape(carte, "Travail").click();
    await carte.getByLabel("Consigne").fill("");
    await carte.getByRole("button", { name: "Fermer le panneau" }).click();
    await expect(etape(carte, "Travail")).toHaveClass(/grave/);
    await carte.getByRole("button", { name: "1 à corriger" }).click();
    await expect(carte.getByRole("complementary", { name: "Réglages de Travail" })).toContainText("Écris ce que l'agent doit faire.");
    await carte.getByLabel("Consigne").fill("dis:bonjour ");
    await expect(carte.getByText("Prêt", { exact: true })).toBeVisible();

    // Un champ au lancement, cité d'un clic dans la consigne.
    await etape(carte, "Départ").click();
    await carte.getByRole("button", { name: "Ajouter un champ" }).click();
    await carte.getByLabel("Nom du champ").last().fill("prenom");
    await etape(carte, "Travail").click();
    await carte.getByLabel("Consigne").press("End");
    await carte.getByRole("button", { name: "Insérer une valeur" }).click();
    await carte.getByRole("button", { name: "prenom", exact: true }).click();
    await expect(carte.getByLabel("Consigne")).toHaveValue("dis:bonjour {{ entree.prenom }}");
    await carte.getByRole("button", { name: "Fermer le panneau" }).click();

    // Une sortie tirée dans le vide : l'étape choisie s'y pose, reliée.
    const b = (await etape(carte, "Travail").boundingBox())!;
    await tirer(page, port(carte, "Travail"), { x: b.x + b.width + 70, y: b.y + 190 });
    const choix = carte.getByRole("complementary", { name: "Ajouter une étape" });
    await expect(choix).toContainText("Après « Travail »");
    await choix.getByRole("button", { name: /^Script/ }).click();
    await carte.getByLabel("Langage").selectOption("python");
    await carte.getByLabel("Code").fill("import time\ntime.sleep(60)");
    await expect(carte.locator("[data-lien]")).toHaveCount(2);
    await carte.getByRole("button", { name: "Fermer le panneau" }).click();

    // Le lien se choisit et se retire ; le port se relie à l'étape.
    const de = await etape(carte, "Travail").getAttribute("data-etape");
    const lien = carte.locator(`[data-de="${de}"]`).locator(".flux-lien-prise");
    await lien.dispatchEvent("pointerdown", { button: 0, bubbles: true });
    await page.keyboard.press("Delete");
    await expect(carte.locator("[data-lien]")).toHaveCount(1);
    // La carte, elle, est toujours là.
    await expect(etape(carte, "Script")).toBeVisible();
    await tirer(page, port(carte, "Travail"), await milieu(etape(carte, "Script")));
    await expect(carte.locator("[data-lien]")).toHaveCount(2);

    // Une étape se déplace, et le geste s'annule.
    const avant = await milieu(etape(carte, "Script"));
    await tirer(page, etape(carte, "Script").locator("strong"), { x: avant.x + 60, y: avant.y + 30 });
    await expect.poll(async () => Math.round((await milieu(etape(carte, "Script"))).x - avant.x)).toBeGreaterThan(30);
    await page.getByRole("button", { name: "Annuler", exact: true }).click();
    await expect.poll(async () => Math.round((await milieu(etape(carte, "Script"))).x - avant.x)).toBe(0);

    await carte.getByRole("button", { name: "Lancer", exact: true }).click();
    const lancer = carte.getByRole("form", { name: "Lancer Saluer" });
    await lancer.getByLabel("demande").fill("Dis bonjour");
    await lancer.getByLabel("prenom").fill("Lune");
    await lancer.getByRole("button", { name: "Lancer" }).click();
    await expect(etape(carte, "Travail")).toHaveAttribute("data-etat", "finie", { timeout: 15_000 });
    await expect(etape(carte, "Script")).toHaveAttribute("data-etat", "en-cours");
    await expect(carte.locator(".flux-etat")).toContainText("En cours");
    await etape(carte, "Travail").click();
    await expect(carte.getByRole("complementary", { name: "Détail" })).toContainText("bonjour Lune");

    // La liste le montre en cours ; il s'arrête d'un bouton.
    await carte.getByRole("button", { name: "Retour", exact: true }).click();
    await carte.getByRole("tab", { name: "En cours (1)" }).click();
    await carte.getByRole("button", { name: "Arrêter Saluer" }).click();
    await expect(carte).toContainText("Rien ne tourne.");
    await carte.getByRole("tab", { name: "Historique" }).click();
    await expect(carte.locator(".flux-execution")).toContainText("Arrêté");

    // Tout est gardé.
    await page.reload();
    await expect(carte.locator(".flux-fiche")).toContainText("Saluer");
    await expect(carte.locator(".flux-fiche")).toContainText("Arrêté");
  });

  test("lancé juste après une retouche, un flux part tel qu'on le voit", async ({ page }) => {
    // Le moteur reçoit les gestes avec du retard, comme sur une machine chargée.
    let retard = 0;
    await page.routeWebSocket(/\/ws\/projects/, (ws) => {
      const moteur = ws.connectToServer();
      ws.onMessage((m) => void (retard ? setTimeout(() => moteur.send(m), retard) : moteur.send(m)));
    });
    await nouveauProjet(page, "Retouche");
    await page.getByRole("button", { name: "+ Flux", exact: true }).click();
    const carte = page.locator(".element.carte");
    await carte.getByRole("button", { name: /Partir de zéro/ }).click();
    await etape(carte, "Travail").click();
    retard = 1500;
    await carte.getByLabel("Consigne").fill("dis:tout juste écrit");
    await carte.getByRole("button", { name: "Lancer", exact: true }).click();
    const lancer = carte.getByRole("form", { name: /^Lancer/ });
    await lancer.getByLabel("demande").fill("Va");
    await lancer.getByRole("button", { name: "Lancer" }).click();
    await expect(etape(carte, "Travail")).toHaveAttribute("data-etat", "finie", { timeout: 15_000 });
    await etape(carte, "Travail").click();
    await expect(carte.getByRole("complementary", { name: "Détail" })).toContainText("tout juste écrit");
  });

  test("sans la souris : relier, essayer une étape, garder et copier", async ({ page }) => {
    await nouveauProjet(page, "Clavier");
    await page.getByRole("button", { name: "+ Flux", exact: true }).click();
    const carte = page.locator(".element.carte");
    await carte.getByRole("button", { name: /Partir de zéro/ }).click();
    await etape(carte, "Travail").getByRole("button").first().focus();
    await page.keyboard.press("Enter");
    await carte.getByLabel("Consigne").fill("dis:vu {{ entree.quoi }}");
    // Un avis, pas une faute : le départ ne demande pas encore « quoi ».
    await expect(carte.getByRole("button", { name: "1 avis" })).toBeVisible();
    await carte.getByText("Essayer cette étape").click();
    await carte.getByLabel("Au lancement : quoi").fill("de loin");
    await carte.getByRole("button", { name: "Essayer", exact: true }).click();
    await expect(carte.locator(".flux-essai")).toContainText("vu de loin", { timeout: 15_000 });

    await carte.getByLabel("Relier « Ensuite »").selectOption({ label: "Condition" });
    await expect(carte.getByRole("complementary", { name: "Réglages de Condition" })).toBeVisible();
    await carte.getByLabel("Valeur attendue").fill("vu");
    await carte.getByLabel("Relier « Oui »").selectOption({ label: "Résultat" });
    await expect(carte.locator("[data-lien]")).toHaveCount(3);
    await carte.getByRole("button", { name: "Retirer cette étape" }).click();
    await expect(carte.locator("[data-lien]")).toHaveCount(2);

    const menu = async (nom: string) => {
      await carte.getByRole("button", { name: "Actions du flux" }).click();
      await carte.locator(".menu-ligne", { hasText: nom }).click();
    };
    await menu("Garder comme modèle pour tous");
    await expect(carte.getByText(/^Gardé/)).toBeVisible();
    await menu("Dupliquer");
    await expect(carte.getByLabel("Nom du flux")).toHaveValue("Nouveau flux 2");
    await menu("Supprimer");
    await expect(carte.locator(".flux-fiche")).toHaveCount(1);
    await carte.getByRole("button", { name: "Nouveau flux", exact: true }).first().click();
    await carte.getByRole("button", { name: "Ne plus garder Nouveau flux" }).click();
    await expect(carte.getByRole("button", { name: "Ne plus garder Nouveau flux" })).toHaveCount(0);
  });

  test("deux doigts déplacent le dessin, pincer le zoome, et le canevas reste en place", async ({ page }) => {
    await nouveauProjet(page, "Doigts");
    await page.getByRole("button", { name: "+ Flux", exact: true }).click();
    const carte = page.locator(".element.carte");
    await carte.getByRole("button", { name: /Partir de zéro/ }).click();
    const e = etape(carte, "Travail");
    await expect(e).toBeVisible();
    // La carte d'abord choisie finit de se mettre en vue.
    await page.waitForTimeout(500);
    const [avant, ou, large] = [await milieu(e), (await carte.boundingBox())!, (await e.boundingBox())!.width];
    await page.mouse.move(avant.x, avant.y + 120);
    await page.waitForTimeout(350);
    await page.mouse.wheel(-13, 21);
    await expect.poll(async () => { const m = await milieu(e); return [Math.round(m.x - avant.x), Math.round(m.y - avant.y)]; }).toEqual([13, -21]);
    await page.keyboard.down("Control");
    await page.mouse.wheel(0, -20);
    await page.keyboard.up("Control");
    await expect.poll(async () => (await e.boundingBox())!.width / large).toBeCloseTo(Math.exp(0.2), 1);
    expect(await carte.boundingBox()).toEqual(ou);
  });

  test("un agent testeur, livré, travaille dans sa copie", async ({ page }) => {
    await nouveauProjet(page, "Regard");
    await page.getByRole("button", { name: "+ Flux", exact: true }).click();
    const carte = page.locator(".element.carte");
    await carte.getByRole("button", { name: /Un autre regard/ }).click();
    await expect(etape(carte, "Testeur")).toContainText("Agent jetable, comme Assistant, dans sa copie");
    await etape(carte, "Testeur").getByRole("button").first().click();
    const copie = carte.getByLabel("Dans sa propre copie des fichiers");
    await expect(copie).toBeChecked();
    if (process.env.IMAGES) await page.screenshot({ path: `${process.env.IMAGES}/testeur-${test.info().project.name}.png` });
    await copie.uncheck();
    await expect(etape(carte, "Testeur")).not.toContainText("dans sa copie");
    await copie.check();
    await expect(etape(carte, "Testeur")).toContainText("dans sa copie");
  });

  test("un flux d'agent se relit, puis pose ses questions", async ({ page }) => {
    await nouveauProjet(page, "Relire");
    await outil(page, "creer_flux", { flux: PUBLIER });
    const relire = page.getByRole("group", { name: "Flux à relire" });
    await expect(relire).toContainText("Publier", { timeout: 15_000 });
    await relire.getByRole("button", { name: "Relire" }).click();
    // Pas de carte Flux encore : elle s'est posée, ouverte sur lui.
    const carte = page.locator(".element.carte").first();
    await expect(carte.locator(".flux-etape")).toHaveCount(6);
    await expect(carte.getByRole("button", { name: "Lancer", exact: true })).toBeDisabled();
    await carte.getByRole("button", { name: "Valider" }).click();
    await expect(relire).toHaveCount(0);
    await carte.getByRole("button", { name: "Lancer", exact: true }).click();

    // La question est dans la conversation, et sur le canevas.
    const question = page.locator(".chat-input").getByRole("group", { name: "Question du flux Publier" });
    await expect(question).toContainText("Il y a 12 pages.", { timeout: 15_000 });
    await expect(page.locator(".element.carte")).toHaveCount(2);
    await question.getByRole("button", { name: "Répondre" }).click();
    await question.getByLabel("titre").fill("La lune");
    await question.getByRole("button", { name: "Envoyer" }).click();
    await expect(question.getByRole("alert")).toContainText("« ton » manque");
    await question.getByLabel("ton").selectOption("simple");
    await question.getByRole("button", { name: "Envoyer" }).click();
    await expect(question).toContainText("Publier « La lune » ?");
    await expect(page.locator(".element.carte")).toHaveCount(1);
    await question.getByRole("button", { name: "Accepter" }).click();
    await expect(page.locator(".element.note textarea")).toHaveValue("Publié\n\nLa lune, simple");
    await expect(carte.locator(".flux-etat")).toContainText("Réussi");

    // Relancé, puis refusé avec un mot.
    await carte.getByRole("button", { name: "Rejouer" }).click();
    await carte.getByRole("complementary", { name: "Rejouer" }).getByRole("button", { name: "Rejouer" }).click();
    const ici = carte.locator(".flux-question");
    await ici.getByLabel("titre").fill("Mars");
    await ici.getByLabel("ton").selectOption("savant");
    await ici.getByRole("button", { name: "Envoyer" }).click();
    await ici.getByRole("button", { name: "Refuser" }).click();
    await ici.getByRole("textbox").fill("Trop tôt");
    await ici.getByRole("button", { name: "Envoyer le refus" }).click();
    await expect(carte.locator(".flux-etat")).toContainText("Refusé");
    await expect(carte.getByRole("complementary", { name: "Détail" })).toContainText("Trop tôt");
  });

  test("une carte lance un flux et reçoit son résultat", async ({ page }) => {
    await nouveauProjet(page, "Carte et flux");
    await page.getByRole("button", { name: "+ Flux", exact: true }).click();
    const carte = page.locator(".element.carte");
    await carte.getByRole("button", { name: /Partir de zéro/ }).click();
    await carte.getByLabel("Nom du flux").fill("Écho");
    await carte.getByLabel("Nom du flux").press("Enter");
    await etape(carte, "Travail").click();
    await carte.getByLabel("Consigne").fill("dis:reçu {{ entree.demande }}");
    await outil(page, "creer_carte", {
      titre: "Bouton",
      x: 0,
      y: 1200,
      html: "<button id='b'>Envoyer le mot</button><p id='r'></p>",
      js: "document.getElementById('b').onclick = async () => { document.getElementById('r').textContent = await binome.flux.lancer('echo', { demande: 'cinq' }); };",
      manifeste: { flux: ["echo"], publie: { "projet/mot": "texte" } },
    });
    await expect(page.locator(".element.carte")).toHaveCount(2, { timeout: 15_000 });
    await page.getByRole("button", { name: "Voir", exact: true }).click();
    const cadre = page.frameLocator("iframe.carte-cadre");
    await cadre.getByRole("button", { name: "Envoyer le mot" }).click();
    await expect(cadre.locator("#r")).toHaveText("reçu cinq", { timeout: 15_000 });

    // Un flux parle aux cartes sur leurs sujets : ils se proposent.
    const flux = carte.filter({ has: page.locator(".flux-barre") });
    await page.getByRole("button", { name: "Tout voir", exact: true }).click();
    await flux.getByRole("button", { name: "Étape", exact: true }).click();
    await flux.getByRole("button", { name: /^Prévenir les cartes/ }).click();
    await expect(flux.locator('datalist option[value="projet/mot"]')).toHaveText("texte · publié par Bouton");
  });
});

test.describe("sur téléphone", () => {
  const { defaultBrowserType: _, ...telephone } = devices["iPhone 13"];
  test.use(telephone);

  test("relire un flux, le lancer, répondre au pouce", async ({ page }) => {
    await nouveauProjet(page, "Pouce");
    await outil(page, "creer_flux", { flux: PUBLIER });
    await page.getByRole("group", { name: "Flux à relire" }).getByRole("button", { name: "Relire" }).tap();
    const carte = page.locator(".carte-ouverte");
    await expect(carte.locator(".flux-etape")).toHaveCount(6);
    await carte.getByRole("button", { name: "Valider" }).tap();
    // Une étape s'ouvre d'un appui, son panneau prend l'écran.
    await etape(carte, "Compter").tap();
    await expect(carte.getByLabel("Code")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await carte.getByRole("button", { name: "Fermer le panneau" }).tap();
    await carte.getByRole("button", { name: "Lancer", exact: true }).tap();
    const question = carte.locator(".flux-question");
    await question.getByLabel("titre").fill("La lune");
    await question.getByLabel("ton").selectOption("simple");
    await question.getByRole("button", { name: "Envoyer" }).tap();
    await question.getByRole("button", { name: "Accepter" }).tap();
    await expect(carte.locator(".flux-etat")).toContainText("Réussi");
  });
});
