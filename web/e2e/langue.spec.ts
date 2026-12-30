import { type Page, expect, test } from "@playwright/test";

const ENTETES = { "x-binome-token": "e2e" };

// Le même moteur sert toute la suite : il finit en français, quoi qu'il arrive.
test.afterEach(async ({ request }) => {
  const reglages = await (await request.get("/api/settings", { headers: ENTETES })).json();
  const r = await request.put("/api/settings", { headers: ENTETES, data: { ...reglages, language: "fr" } });
  expect(r.ok()).toBe(true);
});

test("la langue se change dans les réglages, pour la page et pour le moteur", async ({ page }) => {
  await page.goto("/#token=e2e");
  await expect(page.locator("html")).toHaveAttribute("lang", "fr");
  await page.getByRole("button", { name: "Réglages", exact: true }).click();
  const choix = page.getByLabel("Langue de Binome (language)");
  await expect(choix).toHaveValue("fr");
  await expect(page.getByText("La page se recharge.")).toBeVisible();

  await choix.selectOption("en");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  const refus = await page.request.put("/api/settings", {
    headers: ENTETES,
    data: { ...(await (await page.request.get("/api/settings", { headers: ENTETES })).json()), language: "tlh" },
  });
  expect(refus.status()).toBe(400);
  expect(await refus.text()).toContain("Binome doesn’t speak the language “tlh”.");
});

test.use({ viewport: { width: 1600, height: 1000 } });

test("les cartes livrées et leurs bibliothèques suivent la langue", async ({ page }) => {
  const outil = async (projet: { id: string; agents: { id: string }[] }, name: string, args: object) => {
    const r = await page.request.post(`/api/projects/${projet.id}/mcp?agent=${projet.agents[0].id}`, {
      headers: ENTETES,
      data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } },
    });
    const { result } = await r.json();
    expect(result.isError, result.content[0].text).toBeFalsy();
    return result.content[0].text as string;
  };
  const reglages = await (await page.request.get("/api/settings", { headers: ENTETES })).json();
  await page.request.put("/api/settings", { headers: ENTETES, data: { ...reglages, defaultHarness: "opencode", language: "fr" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Langues");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toHaveCount(1);
  const projet = (await (await page.request.get("/api/projects", { headers: ENTETES })).json()).find((p: { name: string }) => p.name === "Langues");

  // Posée en français, une carte change de langue avec Binome ; ses colonnes, écrites à la création, restent.
  await outil(projet, "creer_carte", { modele: "kanban", titre: "Tableau de bord", x: 0, y: 0 });
  const bord = page.frameLocator('iframe[title="Tableau de bord"]');
  await expect(bord.getByPlaceholder("Ajouter une tâche").first()).toBeVisible();
  await page.request.put("/api/settings", { headers: ENTETES, data: { ...reglages, defaultHarness: "opencode", language: "en" } });
  await page.reload();
  await expect(bord.locator("html")).toHaveAttribute("lang", "en");
  await expect(bord.getByPlaceholder("Add a task").first()).toBeVisible();
  await expect(bord.getByRole("heading", { name: /^À faire \d/ })).toBeVisible();

  // Posé en anglais : tout l'est. Les nombres et les erreurs viennent de la bibliothèque « donnees ».
  expect(await outil(projet, "creer_carte", { modele: "kanban", titre: "Board", x: 0, y: 420 })).toContain("Each task is a state key");
  await expect(page.frameLocator('iframe[title="Board"]').getByRole("heading", { name: /^To do \d/ })).toBeVisible();
  await outil(projet, "creer_carte", { modele: "graphique", titre: "Chart", x: 760, y: 0 });
  const graphique = page.frameLocator('iframe[title="Chart"]');
  // Machine chargée : le formulaire se voit parfois avant que la carte ne l'écoute.
  await expect(async () => {
    await graphique.getByLabel("Paste data, with the column names on the first line.").fill("Month;Sales\nJanuary;1234.5\nFebruary;2000", { timeout: 2_000 });
    await graphique.getByRole("button", { name: "Draw" }).click({ timeout: 2_000 });
    await expect(graphique.getByRole("button", { name: "Values" })).toBeVisible({ timeout: 2_000 });
  }).toPass();
  await graphique.getByRole("button", { name: "Values" }).click();
  await expect(graphique.locator("tbody")).toContainText("1,234.5");
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/langue-${test.info().project.name}.png` });
});

/** Ce que la page montre ou dit : textes, étiquettes, bulles, champs vides. */
const lus = (page: Page) =>
  page.evaluate(() => {
    const out = new Set<string>();
    const marche = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    while (marche.nextNode()) {
      const n = marche.currentNode;
      if (n instanceof Element) for (const a of ["aria-label", "title", "placeholder", "alt"]) out.add(n.getAttribute(a) ?? "");
      else if (!["SCRIPT", "STYLE"].includes(n.parentElement!.tagName)) out.add(n.textContent!.trim());
    }
    return [...out];
  });
const FRANCAIS = /[àâçéèêëîïôûùœ«»]|(^|[^\w@/-])(le|la|les|des|une|du|au|aux|pour|avec|sans|dans|sur|est|sont|pas|ou|et|ton|tes|ce|cette|aucun|aucune|nouveau|nouvelle|projet|carte|réglages)(?![\w/-])/i;

const ACTIONS = [
  "Open project code",
  "Open a terminal",
  "Open search and memory",
  "Open playbooks",
  "Start a web search",
  "Open team",
  "Open workflows",
  "New note",
  "New card",
  "New sub-canvas",
  "Audit log",
  "Notifications",
  "Place a card template",
  "Add to project",
  "Replay this canvas over time",
];

test("en anglais, aucun écran ne garde de français", async ({ page }) => {
  test.setTimeout(120_000);
  const oublis: string[] = [];
  const reglages = await (await page.request.get("/api/settings", { headers: ENTETES })).json();
  // Les noms donnés par les autres essais (entre “ ” dans une phrase), les faux modèles et les faux plugins, le journal technique et l'aide des
  // cartes écrite dans du code.
  const projets: { name: string }[] = await (await page.request.get("/api/projects", { headers: ENTETES })).json();
  const lire = async (chemin: string) => (await page.request.get(chemin, { headers: ENTETES })).json();
  type Plugin = { nom: string; description: string; auteur: string; modeles: { nom: string; description: string }[] };
  const plugins: Plugin[] = (await lire("/api/plugins")).plugins;
  const sauves: { nom: string }[] = (await lire("/api/sauvegardes")).projets;
  const donnes = [
    ...[...projets, ...reglages.roles].map((x: { name: string }) => x.name),
    ...sauves.map((x) => x.nom),
    ...plugins.flatMap((x) => [x, ...x.modeles]).flatMap((x) => [x.description, x.nom]),
    ...plugins.map((x) => x.auteur),
  ].filter(Boolean);
  // Le plus long d'abord : « Fils » retiré de « Fils réglés » laisserait « réglés ».
  const permis = [...donnes, "Français", "Faux modèle", "Pour le test navigateur.", "Proposé, pas encore là."].sort((a, b) => b.length - a.length);
  const voir = async (ou: string) => {
    for (const t of await lus(page)) {
      const reste = permis.reduce((r, nom) => r.replaceAll(nom, ""), t).replace(/“[^”]*”/g, "");
      if (FRANCAIS.test(reste) && !/^\d{4}-\d\d-\d\dT|^\/\/ Le pont `binome`/.test(t)) oublis.push(`${ou} : ${t.slice(0, 160)}`);
    }
  };
  await page.request.put("/api/settings", { headers: ENTETES, data: { ...reglages, defaultHarness: "opencode", language: "en" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Tour");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toHaveCount(1);
  await voir("projet");
  for (const [nom, fenetre] of [["Settings", "Settings"], ["Project settings", "Project settings"]]) {
    await page.getByRole("button", { name: nom, exact: true }).first().click();
    const onglets = page.getByRole("dialog", { name: fenetre }).getByRole("tab");
    await expect(onglets.first()).toBeVisible();
    for (let i = 0; i < (await onglets.count()); i++) {
      await onglets.nth(i).click();
      await page.waitForTimeout(400);
      await voir(`${nom}, ${(await onglets.nth(i).innerText()).trim()}`);
    }
    await page.keyboard.press("Escape");
  }
  await page.keyboard.press("?");
  await expect(page.getByRole("dialog")).toBeVisible();
  await voir("raccourcis");
  await page.keyboard.press("Escape");
  // Tout ce qui s'ouvre par la palette, onglets compris.
  const faits = new Set<string>();
  for (const action of ACTIONS) {
    await page.keyboard.press("Control+k");
    const palette = page.getByRole("dialog").getByRole("combobox");
    await palette.fill(action);
    await voir("palette");
    await page.getByRole("option", { name: action }).first().click();
    await page.waitForTimeout(800);
    await voir(action);
    const onglets = page.locator('.element.carte [role="tab"]:visible, [role="dialog"] [role="tab"]:visible');
    for (let i = 0; i < (await onglets.count()); i++) {
      const onglet = (await onglets.nth(i).innerText()).trim();
      if (faits.has(onglet)) continue;
      faits.add(onglet);
      await onglets.nth(i).click();
      await page.waitForTimeout(300);
      await voir(`${action}, ${onglet}`);
    }
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
  }
  await page.mouse.click(900, 500, { button: "right" });
  await voir("menu du canevas");
  expect(oublis).toEqual([]);
});
