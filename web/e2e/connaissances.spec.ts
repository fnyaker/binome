import { type Locator, type Page, expect, test } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// La carte Connaissances (docs/connaissances.md) sur le vrai moteur : chercher,
// ouvrir la source là où elle vit, citer, tenir la mémoire. Les notes et les
// sous-canevas sont posés par le faux harness (`outil:json`).

test.use({ viewport: { width: 1440, height: 900 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;

/** Crée le projet, avec ces fichiers dans son dossier de travail. */
async function projet(page: Page, nom: string, fichiers: Record<string, string> = {}) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeAttached();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const { id } = projets.find((x: { name: string }) => x.name === nom);
  for (const [chemin, contenu] of Object.entries(fichiers)) {
    const f = join(DATA, id, "espace-agents", chemin);
    mkdirSync(join(f, ".."), { recursive: true });
    writeFileSync(f, contenu);
  }
  return id as string;
}

const connaissances = (page: Page) => page.locator(".carte-corps.connaissances");
const champ = (page: Page) => connaissances(page).getByRole("searchbox", { name: "Chercher dans le projet" });
const resultat = (page: Page, titre: string | RegExp) => connaissances(page).locator(".conn-resultat").filter({ has: page.locator(".conn-titre", { hasText: titre }) });

/** « Chercher », dans la barre du canevas. */
async function ouvrir(page: Page) {
  await page.getByRole("toolbar", { name: "Ajouter au canevas" }).getByRole("button", { name: "Chercher" }).click();
  await expect(champ(page)).toBeFocused();
}

/** Cherche jusqu'à trouver : l'index suit le projet avec un peu de retard. */
async function chercher(page: Page, question: string, attendu: Locator) {
  await champ(page).fill(question);
  await expect(attendu).toBeVisible({ timeout: 15_000 });
}

/** Envoie un message et attend la réponse. */
async function dire(page: Page, texte: string) {
  const finis = page.locator("article.chat-message[data-author-kind='agent'][data-status='done']");
  const avant = await finis.count();
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
  await expect(finis).toHaveCount(avant + 1, { timeout: 15_000 });
}

const outil = (page: Page, nom: string, args: unknown) => dire(page, `outil:json ${nom} ${JSON.stringify(args)}`);

const ALIMENTATION = `# Alimentation\n\n${"Une ligne de contexte.\n\n".repeat(30)}## Choix\n\nLe régulateur linéaire sort 3,3 V, sans <b>bruit</b>.\n`;

test("chercher au fil de la frappe, filtrer, ouvrir au clavier le fichier à la bonne ligne", async ({ page }) => {
  await projet(page, "Chercher un fichier", { "docs/alimentation.md": ALIMENTATION, "src/regulateur.rs": "// Le régulateur, vu du code.\nfn tension() -> f32 {\n    3.3\n}\n" });
  await ouvrir(page);
  const c = connaissances(page);
  await expect(c.getByRole("button", { name: "Que dit alimentation.md ?" })).toBeVisible({ timeout: 15_000 });
  const choix = resultat(page, "Choix");
  // Sans accent ni majuscule ; les mots trouvés ressortent, le reste est du texte.
  await chercher(page, "REGULATEUR", choix);
  await expect(choix.locator("mark").first()).toHaveText("régulateur");
  await expect(choix.locator(".conn-extrait")).toContainText("<b>bruit</b>");
  await expect(c.locator(".conn-resultat")).toHaveCount(2);

  // Un seul type : il n'y a pas de message.
  await c.getByRole("button", { name: "Messages", exact: true }).click();
  await expect(c.getByText("Rien trouvé pour « REGULATEUR ».")).toBeVisible();
  await c.getByRole("button", { name: "Chercher partout" }).click();
  await expect(c.locator(".conn-resultat")).toHaveCount(2);

  // Les flèches vont aux résultats et en reviennent, Échap vide la question.
  await champ(page).press("ArrowDown");
  await expect(c.locator(".conn-ouvrir").first()).toBeFocused();
  await page.keyboard.press("End");
  await expect(c.locator(".conn-ouvrir").last()).toBeFocused();
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowUp");
  await expect(champ(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(champ(page)).toHaveValue("");

  await chercher(page, "regulateur lineaire", choix);
  await page.keyboard.press("Enter");
  const fichier = page.locator(".carte-corps.fichier");
  await expect(fichier.getByText("Le régulateur linéaire sort 3,3 V")).toBeInViewport({ timeout: 15_000 });
  // La question est toujours là.
  await expect(champ(page)).toHaveValue("regulateur lineaire");
});

test("une carte d'un sous-canevas, un document et un message s'ouvrent là où ils vivent", async ({ page }) => {
  await projet(page, "Chercher partout");
  await outil(page, "creer_sous_canevas", { nom: "Mécanique", x: 0, y: 700 });
  await page.locator(".sidebar").getByText("Mécanique").click();
  await page.getByRole("button", { name: "+ Note" }).click();
  await page.keyboard.type("Le carénage se démonte par l'arrière.");
  await page.keyboard.press("Escape");
  await page.locator(".sidebar").getByText("Canevas principal").click();
  await page.getByTitle("Nouvelle section").click();
  await page.getByTitle("Nouveau document").click();
  await page.locator(".doc-title").fill("Hypothèses");
  await page.locator(".doc-body").fill("La houle ne dépasse pas deux mètres.");
  await page.locator(".doc-panel").getByRole("button", { name: /Fermer/ }).click();
  await dire(page, "On garde le mouillage à trois ancres");
  for (let i = 0; i < 6; i++) await outil(page, "lister_canevas", {});

  await ouvrir(page);
  const c = connaissances(page);
  const message = c.locator(".conn-resultat", { hasText: "trois ancres" }).first();
  await chercher(page, "mouillage", message);
  await expect(message.locator(".conn-place")).toContainText("Fil");
  await message.locator(".conn-ouvrir").click();
  await expect(page.locator("article.chat-message.vise")).toContainText("trois ancres");
  await expect(page.locator("article.chat-message", { hasText: "On garde le mouillage à trois ancres" }).first()).toBeInViewport();

  const document = c.locator(".conn-resultat", { hasText: "houle" }).first();
  await chercher(page, "houle", document);
  await document.locator(".conn-ouvrir").click();
  await expect(page.locator(".doc-title")).toHaveValue("Hypothèses");
  await page.locator(".doc-panel").getByRole("button", { name: /Fermer/ }).click();

  const note = c.locator(".conn-resultat", { hasText: "carénage" }).first();
  await chercher(page, "carenage", note);
  await expect(note.locator(".conn-place")).toHaveText("Mécanique");
  await note.locator(".conn-ouvrir").click();
  await expect(page.locator('.viewport .element[data-id] textarea')).toBeInViewport();
  // « Chercher » ramène à la carte du projet, au lieu d'en poser une autre.
  await ouvrir(page);
  await expect(connaissances(page)).toHaveCount(1);
  await expect(champ(page)).toHaveValue("carenage");
});

test("citer un résultat le joint au message, avec sa source", async ({ page }) => {
  await projet(page, "Citer une source", { "docs/alimentation.md": ALIMENTATION });
  await ouvrir(page);
  const choix = resultat(page, "Choix");
  await chercher(page, "linéaire", choix);
  await choix.getByRole("button", { name: /^Citer dans le fil/ }).click();
  await expect(page.locator(".pending .context-chip")).toContainText("alimentation.md");
});

test("la mémoire s'écrit, se corrige, s'épingle, s'oublie et se retrouve", async ({ page }) => {
  await projet(page, "Tenir la mémoire");
  await ouvrir(page);
  const c = connaissances(page);
  await c.getByRole("tab", { name: "Mémoire" }).click();
  await expect(c.getByText("La mémoire est vide.")).toBeVisible();
  const noter = async (titre: string, texte: string) => {
    await c.getByRole("button", { name: "Nouvelle note" }).click();
    await c.getByLabel("Titre").fill(titre);
    await c.getByLabel("À retenir").fill(texte);
    await c.getByRole("button", { name: "Garder" }).click();
  };
  // Sans titre, elle le dit et ne perd rien.
  await noter("", "Tout est en 3,3 V.");
  await expect(c.getByRole("alert")).toHaveText("Donne-lui un titre.");
  await c.getByLabel("Titre").fill("Tension");
  await page.keyboard.press("Enter");
  await noter("Unités", "Les cotes sont en millimètres.");
  const notes = c.locator(".conn-note");
  await expect(notes.locator("strong")).toHaveText(["Unités", "Tension"]);

  await c.getByRole("button", { name: "Épingler Tension" }).click();
  await expect(notes.locator("strong")).toHaveText(["Tension", "Unités"]);
  await c.getByRole("button", { name: "Corriger Unités" }).click();
  await c.getByLabel("À retenir").fill("Les cotes sont en pouces.");
  await c.getByRole("button", { name: "Garder" }).click();
  await expect(notes.nth(1)).toContainText("Les cotes sont en pouces.");
  await c.getByRole("button", { name: "Annuler" }).click();
  await expect(notes.nth(1)).toContainText("Les cotes sont en millimètres.");
  await c.getByRole("button", { name: "Oublier Tension" }).click();
  await expect(notes).toHaveCount(1);
  await c.getByRole("button", { name: "Annuler" }).click();
  await expect(notes.first()).toContainText("Tout est en 3,3 V.");
  await expect(notes.first()).toContainText("épinglée");

  // Un agent la lit et y écrit ; la carte suit.
  await outil(page, "retenir", { titre: "Vis", texte: "Des M3 partout." });
  await expect(c.locator(".conn-note", { hasText: "Des M3 partout." })).toBeVisible();

  // Elle se cherche aussi, et s'ouvre dans son onglet.
  await c.getByRole("tab", { name: "Chercher" }).click();
  await chercher(page, "millimètres", resultat(page, "Unités"));
  await page.keyboard.press("Enter");
  await expect(c.getByRole("tab", { name: "Mémoire" })).toHaveAttribute("aria-selected", "true");
  await expect(c.locator(".conn-note", { hasText: "Unités" })).toBeFocused();
});

test("l'état : ce qui est écarté, refaire l'index, le modèle de sens, la recherche éteinte", async ({ page }) => {
  const id = await projet(page, "État de l'index", { "notes.md": "# Voile\n\nLa voile est bleue.\n", ".env": "MOT_DE_PASSE=voile" });
  await ouvrir(page);
  const c = connaissances(page);
  await chercher(page, "voile", resultat(page, "Voile"));
  await expect(c.locator(".conn-resultat")).toHaveCount(1);

  await c.getByRole("button", { name: /écartés?$/ }).click();
  await expect(c.getByRole("group", { name: "Ce qui n'est pas dans l'index" }).locator("li").first()).toBeVisible();

  await c.getByRole("button", { name: "Options de la recherche" }).click();
  await page.getByRole("button", { name: "Refaire l'index" }).click();
  await expect(resultat(page, "Voile")).toBeVisible({ timeout: 15_000 });
  await expect(c.locator(".code-pied")).toContainText(/\d passages? ·/, { timeout: 15_000 });

  await c.getByRole("button", { name: "Chercher aussi par le sens" }).click();
  const modele = c.locator(".modele[data-id='sens-faux']");
  await expect(modele).toContainText("Apache-2.0");
  await expect(modele.getByRole("button", { name: "Installer Faux modèle de sens" })).toBeVisible();

  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const { agents } = projets.find((p: { id: string }) => p.id === id);
  const r = await page.request.put(`/api/projects/${id}/settings`, { headers: entetes, data: { agents, knowledge: "off" } });
  expect(r.ok(), await r.text()).toBe(true);
  await expect(c.getByText("La recherche est éteinte pour ce projet.")).toBeVisible({ timeout: 15_000 });
  await c.getByRole("button", { name: "Ouvrir le réglage" }).click();
  await expect(page.getByRole("dialog", { name: "Réglages du projet" }).getByText("Recherche dans le projet")).toBeInViewport();
});

test.describe("sur un téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la carte se plie à l'écran ; ouvrir une source puis revenir garde la question", async ({ page }) => {
    await projet(page, "Chercher au doigt", { "docs/alimentation.md": ALIMENTATION });
    await page.locator(".barre-vues").getByRole("tab", { name: "Canevas" }).tap();
    const barre = page.getByRole("toolbar", { name: "Ajouter au canevas" });
    // Les libellés de la barre tiennent côte à côte, même à 360 px.
    for (const width of [360, 390]) {
      await page.setViewportSize({ width, height: 844 });
      await expect.poll(() => barre.locator("button span:visible").count()).toBeGreaterThan(6);
      const bords = await barre.locator("button span:visible").evaluateAll((s) => s.map((x) => x.getBoundingClientRect()).map((b) => [b.left, b.right]));
      for (const [i, [gauche]] of bords.entries()) expect(gauche, `libellé ${i} à ${width} px`).toBeGreaterThanOrEqual(i ? bords[i - 1][1] : 0);
    }
    await barre.getByRole("button", { name: "Chercher" }).tap();
    // Une carte choisie allume « Demander », sans pavé derrière le mot.
    const demander = barre.locator(".ask-agent");
    await expect(demander).toBeEnabled();
    await demander.hover();
    await expect(demander).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
    await page.locator(".liste-cartes").getByText("Connaissances").first().tap();
    const choix = resultat(page, "Choix");
    await chercher(page, "régulateur", choix);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await choix.locator(".conn-ouvrir").tap();
    await expect(page.locator(".carte-corps.fichier")).toBeVisible();
    await page.getByRole("button", { name: "Retour" }).first().tap();
    await page.locator(".liste-cartes").getByText("Connaissances").first().tap();
    await expect(champ(page)).toHaveValue("régulateur");
    await expect(choix).toBeVisible();
  });
});
