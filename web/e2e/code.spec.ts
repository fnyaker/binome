import { type Page, expect, test } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// La carte Code (docs/code.md) sur le vrai moteur : suivre l'agent, revoir et
// annuler ses changements, modifier, proposer, citer, commiter. L'agent est le
// faux harness : `code:<étapes>` change des fichiers, `outil:json` appelle un outil.

test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;

async function envoyer(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
}

/** Crée le projet et sa carte Code ; rend son dossier de travail. */
async function projetAvecCode(page: Page, nom: string, fichiers: Record<string, string> = {}): Promise<string> {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const travail = join(DATA, projets.find((x: { name: string }) => x.name === nom).id, "espace-agents");
  for (const [chemin, texte] of Object.entries(fichiers)) {
    mkdirSync(join(travail, chemin, ".."), { recursive: true });
    writeFileSync(join(travail, chemin), texte);
  }
  await page.getByRole("button", { name: "+ Code" }).click();
  await expect(page.locator(".code")).toBeVisible();
  return travail;
}

const carte = (page: Page) => page.locator(".element.carte");
const ouvert = (page: Page) => carte(page).locator(".code-titre strong");
const texte = (page: Page) => carte(page).locator(".cm-content");

test("la carte suit l'agent, montre sa version, et l'annule d'un clic", async ({ page }) => {
  const travail = await projetAvecCode(page, "Code suivi", { "src/a.rs": "fn a() {}\n" });
  // Un seul clic sur « Code » la pose ; le suivant y retourne.
  await page.getByRole("button", { name: "+ Code" }).click();
  await expect(carte(page)).toHaveCount(1);

  await envoyer(page, "code:ecrit src/a.rs fn a() { 1 }\\n\necrit src/b.rs fn b() {}\\n");
  await expect(ouvert(page)).toHaveText("b.rs");
  await expect(texte(page)).toContainText("fn b() {}");

  await carte(page).getByRole("tab", { name: "Changements" }).click();
  const version = carte(page).locator(".code-version", { hasText: "2 fichiers" });
  await version.getByRole("button").first().click();
  await version.locator(".code-ligne.sous", { hasText: "a.rs" }).click();
  await expect(carte(page).locator(".diff-ligne.plus")).toContainText("fn a() { 1 }");
  await version.getByRole("button", { name: "Annuler cette version" }).click();
  await expect.poll(() => readFileSync(join(travail, "src/a.rs"), "utf8")).toBe("fn a() {}\n");
  await expect.poll(() => existsSync(join(travail, "src/b.rs"))).toBe(false);
});

test("un bloc rejeté revient à son avant, les autres restent", async ({ page }) => {
  const lignes = Array.from({ length: 30 }, (_, i) => `ligne ${i + 1}`);
  const travail = await projetAvecCode(page, "Code revu", { "a.txt": `${lignes.join("\n")}\n` });
  const lire = () => readFileSync(join(travail, "a.txt"), "utf8");
  const change = lignes.map((l, i) => (i === 2 || i === 25 ? `${l} bis` : l)).join("\\n");
  await envoyer(page, `code:ecrit a.txt ${change}\\n`);
  await carte(page).getByRole("tab", { name: "Changements" }).click();
  await carte(page).locator(".code-version", { hasText: "Assistant" }).getByRole("button").first().click();
  await expect(carte(page).getByRole("button", { name: "Rejeter" })).toHaveCount(2);
  await carte(page).getByRole("button", { name: "Rejeter" }).first().click();
  await expect.poll(lire).not.toContain("ligne 3 bis");
  expect(lire()).toContain("ligne 26 bis");
  await carte(page).getByRole("button", { name: "Remettre le bloc 1" }).click();
  await expect.poll(lire).toContain("ligne 3 bis");
});

test("un texte pas enregistré survit au rechargement, et se réunit avec le disque", async ({ page }) => {
  const travail = await projetAvecCode(page, "Code modifié", { "a.txt": "un\ndeux\ntrois\nquatre\ncinq\n" });
  const disque = () => readFileSync(join(travail, "a.txt"), "utf8");
  await carte(page).getByRole("treeitem", { name: "a.txt" }).click();
  await carte(page).locator(".cm-line").first().click();
  await page.keyboard.press("End");
  await page.keyboard.type(" de moi");
  await expect(carte(page).locator(".code-etat")).toHaveText("Pas enregistré");
  await page.reload();
  await expect(texte(page)).toContainText("un de moi");

  // Une autre ligne change sur le disque : la fusion va de soi.
  writeFileSync(join(travail, "a.txt"), "un\ndeux\ntrois\nquatre\ncinq du disque\n");
  await expect(carte(page).getByText("Le fichier a changé sur le disque")).toBeVisible();
  await carte(page).locator(".cm-line").first().click();
  await page.keyboard.press("Control+s");
  await expect.poll(disque).toBe("un de moi\ndeux\ntrois\nquatre\ncinq du disque\n");
  await expect(carte(page).locator(".code-etat")).toHaveCount(0);

  // La même ligne : l'humain choisit.
  await page.keyboard.press("End");
  await page.keyboard.type(" encore");
  writeFileSync(join(travail, "a.txt"), disque().replace("un de moi", "un du disque"));
  await expect(carte(page).getByText("Le fichier a changé sur le disque")).toBeVisible();
  await page.keyboard.press("Control+s");
  await carte(page).getByRole("button", { name: "Les deux" }).click();
  await carte(page).getByRole("button", { name: "Enregistrer" }).click();
  await expect.poll(disque).toContain("un du disque\nun de moi encore\ndeux\n");
});

test("une proposition part, l'agent la refuse, le texte se reprend", async ({ page }) => {
  const travail = await projetAvecCode(page, "Code proposé", { "a.txt": "un\n" });
  await carte(page).getByRole("treeitem", { name: "a.txt" }).click();
  await carte(page).locator(".cm-line").first().click();
  await page.keyboard.press("End");
  await page.keyboard.type(" idée");
  await carte(page).getByRole("button", { name: "Proposer" }).click();
  await carte(page).getByLabel("Ton mot").fill("Qu'en dis-tu ?");
  await carte(page).locator(".code-proposer").getByRole("button", { name: "Proposer" }).click();
  await expect(carte(page).locator(".code-etat")).toHaveCount(0);
  expect(readFileSync(join(travail, "a.txt"), "utf8")).toBe("un\n");

  await carte(page).getByRole("tab", { name: "Changements" }).click();
  const proposition = carte(page).locator(".code-proposition");
  await expect(proposition).toContainText("En attente");
  const id = (await page.request.get("/api/projects", { headers: entetes }).then((r) => r.json())).find(
    (p: { name: string }) => p.name === "Code proposé",
  ).id;
  const [p] = await (await page.request.get(`/api/projects/${id}/code/propositions`, { headers: entetes })).json();
  await envoyer(page, `outil:json repondre_proposition ${JSON.stringify({ id: p.id, decision: "refuser", message: "Pas maintenant." })}`);
  await expect(proposition).toContainText("Refusée");
  await expect(proposition).toContainText("Pas maintenant.");
  await proposition.getByRole("button", { name: "Reprendre mon texte" }).click();
  await expect(texte(page)).toContainText("un idée");
});

test("des lignes choisies se citent dans le fil, et la pastille y ramène", async ({ page }) => {
  await projetAvecCode(page, "Code cité", { "src/a.rs": "un\ndeux\ntrois\nquatre\n", "b.md": "# B\n" });
  await carte(page).getByRole("treeitem", { name: "src" }).click();
  await carte(page).getByRole("treeitem", { name: "a.rs" }).click();
  await carte(page).locator(".cm-line").nth(1).click();
  await carte(page).locator(".cm-line").nth(2).click({ modifiers: ["Shift"] });
  await carte(page).getByRole("button", { name: "Citer dans le fil" }).click();
  await expect(page.locator(".context-chips.pending")).toContainText("src/a.rs:L2-3");
  await envoyer(page, "Regarde");
  // Le faux harness compte les éléments joints.
  await expect(page.getByText("Contexte : 1 élément(s)")).toBeVisible();
  await carte(page).getByRole("treeitem", { name: "b.md" }).click();
  await expect(ouvert(page)).toHaveText("b.md");
  await page.getByRole("button", { name: "src/a.rs:L2-3" }).click();
  await expect(ouvert(page)).toHaveText("a.rs");
  await expect(carte(page).locator(".code-pied")).toContainText("Lignes 2 à 3");
});

test("un fichier touché par un outil s'ouvre depuis le fil", async ({ page }) => {
  await projetAvecCode(page, "Code du fil", { "src/a.rs": "un\n", "b.md": "# B\n" });
  await carte(page).getByRole("button", { name: "Suivre" }).click();
  await carte(page).getByRole("treeitem", { name: "b.md" }).click();
  await envoyer(page, "code:ecrit src/a.rs deux\\n");
  await page.locator(".lien-fichier", { hasText: "a.rs" }).first().click();
  await expect(ouvert(page)).toHaveText("a.rs");
  await expect(texte(page)).toContainText("deux");
});

test("créer le dépôt, commiter ce qu'on a choisi", async ({ page }) => {
  await projetAvecCode(page, "Code et Git", { "a.txt": "un\n", "b.txt": "deux\n" });
  await carte(page).getByRole("tab", { name: "Git" }).click();
  await carte(page).getByRole("button", { name: "Créer le dépôt" }).click();
  await carte(page).getByLabel("Prendre b.txt dans le commit").uncheck();
  await carte(page).getByLabel("Message du commit").fill("Premier commit");
  const commiter = carte(page).getByRole("button", { name: "Commiter 1 fichier" });
  const { gitIdentity } = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await commiter.click();
  // L'identité se demande une fois, puis le moteur la garde : les deux thèmes
  // partagent le même moteur, seul le premier la voit demandée.
  if (!gitIdentity) {
    await expect(carte(page).getByRole("alert")).toContainText("Donne ton nom");
    await carte(page).getByLabel("Ton nom").fill("Camille");
    await carte(page).getByLabel("Ton adresse").fill("camille@exemple.fr");
    await commiter.click();
  }
  await expect(carte(page).locator(".code-version")).toContainText("Premier commit");
  await expect(carte(page).locator(".git-fichier")).toHaveCount(1);
  await expect(carte(page).locator(".git-fichier")).toContainText("b.txt");
});

test("une image du projet s'affiche, un binaire se dit", async ({ page }) => {
  const travail = await projetAvecCode(page, "Code et image", { "a.txt": "un\n" });
  const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
  writeFileSync(join(travail, "point.png"), Buffer.from(png, "base64"));
  writeFileSync(join(travail, "z.bin"), Buffer.from([0, 1, 2, 255]));
  await carte(page).getByRole("treeitem", { name: "point.png" }).click();
  const image = carte(page).getByRole("img", { name: "point.png" });
  await expect.poll(() => image.evaluate((i) => (i as HTMLImageElement).naturalWidth)).toBe(1);
  await carte(page).getByRole("treeitem", { name: "z.bin" }).click();
  await expect(carte(page)).toContainText("Ce fichier n'est pas du texte.");
});

test("sur téléphone : la liste, puis le fichier, puis retour", async ({ browser }) => {
  const contexte = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await contexte.newPage();
  await projetAvecCode(page, "Code au doigt", { "a.txt": "un\n" });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole("tab", { name: "Cartes" }).click();
  await page.locator(".liste-cartes button").first().click();
  await page.getByRole("treeitem", { name: "a.txt" }).click();
  await expect(page.locator(".code .cm-content")).toContainText("un");
  await expect(page.getByRole("tree")).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.getByRole("button", { name: "Fermer le fichier" }).click();
  await expect(page.getByRole("tree")).toBeVisible();
  await contexte.close();
});

test("un agent montre un passage, et apprend ce que l'humain ouvre", async ({ page }) => {
  await projetAvecCode(page, "Code partagé", { "src/a.txt": "un\ndeux\ntrois\n", "b.txt": "b\n" });
  const donnees = JSON.stringify({ sujet: "projet/fichier", donnees: { chemin: "src/a.txt", ligne: 2 } });
  await envoyer(page, `outil:json publier_evenement ${donnees}`);
  await expect(texte(page)).toContainText("deux");
  await carte(page).getByRole("treeitem", { name: "b.txt" }).click();
  await envoyer(page, 'outil:json lire_evenements {"sujet":"projet/fichier"}');
  await expect(page.getByText('de carte « Code » : {"chemin":"b.txt"}').first()).toBeVisible();
});
