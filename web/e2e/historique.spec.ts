import { type Page, expect, test } from "@playwright/test";

// L'onglet « ChatGPT et Claude » de la carte Connaissances (docs/historique.md)
// sur le vrai moteur : importer, chercher, relire, ouvrir aux agents, effacer.

test.use({ viewport: { width: 1440, height: 900 } });

const entetes = { "x-binome-token": "e2e" };
const carte = (page: Page) => page.locator(".carte-corps.connaissances");
const onglet = (page: Page, nom: string) => carte(page).getByRole("tab", { name: nom });
const lignes = (page: Page) => carte(page).getByRole("list", { name: "Conversations importées" }).locator(".conn-ouvrir");
const messages = (page: Page) => carte(page).locator(".histo-messages > li");

const json = (nom: string, contenu: unknown) => ({ name: nom, mimeType: "application/json", buffer: Buffer.from(JSON.stringify(contenu)) });

/** Une conversation de Claude : une question, une réponse, à la suite. */
const deClaude = (id: string, titre: string, textes: string[]) => ({
  uuid: id,
  name: titre,
  created_at: "2025-03-01T10:00:00Z",
  updated_at: "2025-03-02T10:00:00Z",
  chat_messages: textes.map((text, i) => ({
    uuid: `${id}-${i}`,
    sender: i % 2 ? "assistant" : "human",
    text,
    created_at: "2025-03-01T10:00:00Z",
    attachments: i === 0 ? [{ file_name: "mesures.csv", extracted_content: "tension;3,3" }] : [],
  })),
});

const deChatGpt = {
  conversation_id: "g1",
  title: "Choisir un régulateur",
  create_time: 1700000000,
  update_time: 1700000100,
  current_node: "b",
  mapping: {
    a: { id: "a", parent: null, children: ["b"], message: { id: "a", author: { role: "user" }, create_time: 1700000000, content: { content_type: "text", parts: ["Quel régulateur prendre ?"] } } },
    b: { id: "b", parent: "a", children: [], message: { id: "b", author: { role: "assistant" }, create_time: 1700000050, content: { content_type: "text", parts: ["Un **AMS1117** convient. <b>Brut</b>"] } } },
  },
};

async function ouvrir(page: Page, nom: string) {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeAttached();
  await page.getByRole("toolbar", { name: "Ajouter au canevas" }).getByRole("button", { name: "Chercher" }).click();
  await onglet(page, "ChatGPT et Claude").click();
}

const deposer = (page: Page, ...fichiers: ReturnType<typeof json>[]) => carte(page).locator('input[type="file"]').setInputFiles(fichiers);

test("importer les deux services, chercher un mot, relire au bon message, revenir", async ({ page }) => {
  await ouvrir(page, "Importer l'historique");
  await expect(carte(page).getByText("Retrouve tes anciennes conversations")).toBeVisible();
  await expect(carte(page).getByRole("link", { name: "Aide de Claude" })).toHaveAttribute("rel", /noopener/);

  const longue = deClaude("c1", "Longue étude", Array.from({ length: 230 }, (_, i) => (i === 150 ? "Le mot rare : zirconium." : `Message ${i + 1}`)));
  await deposer(page, json("conversations.json", [deChatGpt]), json("casse.json", { rien: 1 }), json("conversations-2.json", [longue]));
  await expect(lignes(page)).toHaveText([/Longue étude.*Claude.*230 messages/, /Choisir un régulateur.*ChatGPT.*2 messages/]);
  await expect(carte(page).getByText("2 conversations en plus.")).toBeVisible();

  // Lire du début : le texte des autres reste du texte.
  await lignes(page).last().click();
  await expect(messages(page)).toHaveCount(2);
  await expect(messages(page).last().locator("strong", { hasText: "AMS1117" })).toBeVisible();
  await expect(messages(page).last().locator("b")).toHaveCount(0);
  await carte(page).getByRole("button", { name: "Retour à la liste" }).click();

  // Chercher mène au message, et le retour ramène à la recherche.
  await onglet(page, "Chercher").click();
  const champ = carte(page).getByRole("searchbox", { name: "Chercher dans le projet" });
  await champ.fill("zirconium");
  await carte(page).locator(".conn-ouvrir").first().click({ timeout: 20_000 });
  const vise = messages(page).filter({ hasText: "zirconium" });
  await expect(vise).toBeInViewport();
  await expect(vise).toBeFocused();

  // Les messages d'avant et d'après se chargent sans perdre l'ordre.
  await carte(page).getByRole("button", { name: "100 messages d'avant" }).click();
  await expect(vise).toBeInViewport();
  await carte(page).getByRole("button", { name: "45 messages d'avant" }).click();
  await expect(messages(page).first()).toContainText("Message 1");
  await expect(messages(page).first().locator("details")).toContainText("tension;3,3");
  await expect(messages(page)).toHaveCount(230);
  await expect(messages(page).last()).toContainText("Message 230");
  await carte(page).getByRole("button", { name: "Retour à la liste" }).click();
  await expect(champ).toHaveValue("zirconium");

  // La palette y mène aussi.
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: "Chercher ou agir" }).fill("zirconium");
  await page.getByRole("option", { name: /Longue étude/ }).click();
  await expect(vise).toBeFocused();
});

test("un fichier refusé se nomme ; réimporter ne double rien ; ouvrir aux agents ; effacer", async ({ page }) => {
  await ouvrir(page, "Garder l'historique");
  await deposer(page, json("casse.json", { rien: 1 }));
  await expect(carte(page).getByRole("alert")).toContainText("casse.json : ");
  await deposer(page, json("a.json", [deClaude("c1", "Une étude", ["Bonjour", "Oui"])]));
  await expect(lignes(page)).toHaveCount(1);

  await carte(page).getByRole("button", { name: "Importer une archive" }).click();
  await deposer(page, json("a.json", [deClaude("c1", "Une étude", ["Bonjour", "Oui"])]));
  await expect(carte(page).getByText("1 déjà là.")).toBeVisible();
  await expect(lignes(page)).toHaveCount(1);

  const agents = carte(page).getByRole("checkbox", { name: "Lisibles par les agents" });
  await expect(agents).not.toBeChecked();
  await agents.check();
  await expect(carte(page).getByText("Les agents de ce projet peuvent les lire.")).toBeVisible();
  await page.reload();
  await onglet(page, "ChatGPT et Claude").click();
  await expect(agents).toBeChecked();

  await carte(page).getByRole("button", { name: "Effacer les conversations de Claude" }).click();
  await carte(page).getByRole("button", { name: "Effacer pour de bon" }).click();
  await expect(carte(page).getByText("Retrouve tes anciennes conversations")).toBeVisible();
});

test("les flèches passent d'un onglet à l'autre, et font le tour", async ({ page }) => {
  await ouvrir(page, "Onglets de Connaissances");
  await onglet(page, "ChatGPT et Claude").press("ArrowRight");
  await expect(onglet(page, "Chercher")).toHaveAttribute("aria-selected", "true");
  await onglet(page, "Chercher").press("ArrowLeft");
  await expect(onglet(page, "ChatGPT et Claude")).toHaveAttribute("aria-selected", "true");
});

test("plus de cinquante conversations : la suite se demande", async ({ page }) => {
  await ouvrir(page, "Beaucoup d'historique");
  await deposer(page, json("a.json", Array.from({ length: 60 }, (_, i) => deClaude(`c${i}`, `Étude ${i}`, ["Bonjour"]))));
  await expect(lignes(page)).toHaveCount(50);
  await carte(page).getByRole("button", { name: "Afficher plus" }).click();
  await expect(lignes(page)).toHaveCount(60);
  await expect(carte(page).getByRole("button", { name: "Afficher plus" })).toHaveCount(0);
  const { id } = (await (await page.request.get("/api/projects", { headers: entetes })).json()).find((x: { name: string }) => x.name === "Beaucoup d'historique");
  expect((await (await page.request.get(`/api/projects/${id}/historique`, { headers: entetes })).json())[0].conversations).toBe(60);
});

test.describe("sur un téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("importer et relire tiennent dans l'écran", async ({ page }) => {
    await page.goto("/#token=e2e");
    await page.locator(".new-project input").fill("Historique au doigt");
    await page.locator(".new-project button").click();
    const vues = page.locator(".barre-vues");
    await vues.getByRole("tab", { name: "Canevas" }).tap();
    await page.getByRole("toolbar", { name: "Ajouter au canevas" }).getByRole("button", { name: "Chercher" }).tap();
    await vues.getByRole("tab", { name: "Cartes" }).tap();
    await page.locator(".liste-cartes").getByText("Connaissances").first().tap();
    await onglet(page, "ChatGPT et Claude").tap();
    await deposer(page, json("a.json", [deClaude("c1", "Une étude au titre assez long pour passer à la ligne", ["Bonjour", "x".repeat(300)])]));
    await expect(carte(page).getByRole("checkbox", { name: "Lisibles par les agents" })).toBeInViewport();
    await expect(carte(page).getByRole("button", { name: "Effacer les conversations de Claude" })).toBeInViewport();
    await lignes(page).first().tap();
    await expect(messages(page)).toHaveCount(2);
    expect(await carte(page).locator(".histo-messages").evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  });
});
