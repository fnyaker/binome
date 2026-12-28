// La carte Terminal (docs/terminal.md) : dans le (faux) conteneur du projet,
// sur le PC après un accord, sa reprise, ses couleurs, copier et coller, et au
// téléphone.

import { type Page, expect, test } from "@playwright/test";
import { join } from "node:path";

import { entetes } from "./carte-code";
import { reglagesProjet } from "./rubriques";

const carte = (page: Page) => page.locator(".element.carte");
const lignes = (page: Page) => page.locator(".xterm-rows");

async function regler(page: Page, change: Record<string, unknown>) {
  const lus = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...lus, ...change } });
}

/** Un projet et sa carte Terminal, posée depuis la palette. */
async function projetAvecTerminal(page: Page, nom: string) {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await page.keyboard.press("Control+K");
  await page.keyboard.type("Ouvrir un terminal");
  await expect(page.getByRole("option", { name: "Ouvrir un terminal" })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(carte(page).locator(".terminal-choix")).toBeVisible();
}

async function taper(page: Page, texte: string) {
  await page.keyboard.type(texte);
  await page.keyboard.press("Enter");
}

test.beforeEach(({ page }) => regler(page, { containers: "auto", terminalPc: false }));
// Au réglage de départ : les autres tests passent par le conteneur.
test.afterEach(({ page }) => regler(page, { containers: "auto", terminalPc: false }));

test("un terminal dans le conteneur du projet, qui survit au rechargement", async ({ page, context }, info) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.setViewportSize({ width: 1440, height: 900 });
  await projetAvecTerminal(page, `Terminal ${info.project.name}`);
  const c = carte(page);
  await expect(c.getByRole("button", { name: "Sur ce PC…" })).toHaveCount(0);
  await page.screenshot({ path: join(info.outputDir, "terminal-vide.png") });
  await c.getByRole("button", { name: "Conteneur du projet" }).click();
  await expect(c.locator(".terminal-ou")).toHaveText("Conteneur du projet");
  await taper(page, "PS1='$ '; clear");
  await taper(page, "for i in 1 2 3 4 5 6; do printf \"\\033[3${i}mcouleur $i \\033[1mvive\\033[0m \"; done; echo; echo ici-$((40+2))");
  await expect(lignes(page)).toContainText("ici-42");
  await expect(lignes(page)).toContainText("couleur 6 vive");

  // Un double clic choisit le mot, même sur un canevas réduit ; Ctrl+C le copie.
  const mot = c.locator(".xterm-rows > div").filter({ hasText: /^ici-42/ });
  const b = (await mot.boundingBox())!;
  await page.mouse.dblclick(b.x + 20, b.y + b.height / 2);
  await page.keyboard.press("Control+C");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("ici-42");
  await page.keyboard.type("echo colle-");
  await page.keyboard.press("Control+V");
  await page.keyboard.press("Enter");
  await expect(lignes(page)).toContainText("colle-ici-42");
  await page.screenshot({ path: join(info.outputDir, "terminal-ouvert.png") });

  // Agrandie, il a plus de colonnes.
  const colonnes = async () => {
    await taper(page, "clear; echo larg-$(tput cols)-fin");
    await expect(lignes(page)).toContainText(/larg-\d+-fin/);
    return Number((await lignes(page).textContent())!.match(/larg-(\d+)-fin/)![1]);
  };
  await c.locator(".xterm").click();
  const avant = await colonnes();
  await c.getByRole("button", { name: "Agrandir" }).click();
  await page.locator(".xterm").click();
  await expect.poll(colonnes).toBeGreaterThan(avant);
  await page.screenshot({ path: join(info.outputDir, "terminal-agrandi.png") });
  await page.getByRole("button", { name: "Réduire" }).click();

  // Rechargée, la page retrouve le terminal et ce qui s'y est dit.
  await page.locator(".xterm").click();
  await taper(page, "echo avant-$((1+1))");
  await expect(lignes(page)).toContainText("avant-2");
  await page.reload();
  await expect(lignes(page)).toContainText("avant-2");
  await page.locator(".xterm").click();
  await taper(page, "echo apres-$((1+2))");
  await expect(lignes(page)).toContainText("apres-3");

  // Maj+Échap rend le clavier ; fermer demande deux fois.
  await page.keyboard.press("Shift+Escape");
  await expect(page.locator(".terminal-carte")).toBeFocused();
  await c.getByRole("button", { name: "Fermer ce terminal" }).click();
  await c.getByRole("button", { name: "Fermer et tout arrêter" }).click();
  await expect(c.getByText("Où ouvrir un terminal ?")).toBeVisible();

  // L'arrêt d'urgence l'arrête aussi, et la carte en propose un autre.
  await c.getByRole("button", { name: "Conteneur du projet" }).click();
  await expect(c.locator(".terminal-ou")).toHaveText("Conteneur du projet");
  await page.getByRole("button", { name: "Arrêt d'urgence" }).click();
  await expect(c.locator(".terminal-ou")).toHaveText(/^Terminé/);
  await expect(c.getByRole("button", { name: "Conteneur du projet" })).toBeVisible();
  await page.screenshot({ path: join(info.outputDir, "terminal-fini.png") });
});

test("sur le PC, seulement permis et confirmé", async ({ page }, info) => {
  await regler(page, { containers: "off" });
  await projetAvecTerminal(page, `Terminal PC ${info.project.name}`);
  const c = carte(page);
  await expect(c.locator(".terminal-choix")).toContainText("Aucun endroit où ouvrir un terminal.");
  await expect(c.locator(".terminal-choix")).toContainText("« Code et terminal »");
  await page.screenshot({ path: join(info.outputDir, "terminal-aucun.png") });
  const reglages = await reglagesProjet(page, "Comportement");
  await reglages.getByRole("checkbox", { name: "Terminal sur le PC, hors conteneur" }).check();
  await page.keyboard.press("Escape");
  await page.reload();
  await c.getByRole("button", { name: "Sur ce PC…" }).click();
  await expect(c.getByText("tous tes droits")).toBeVisible();
  await page.screenshot({ path: join(info.outputDir, "terminal-accord.png") });
  await c.getByRole("button", { name: "Ouvrir sur ce PC" }).click();
  await expect(c.locator(".terminal-ou.pc")).toHaveText("Sur ce PC");
  await taper(page, "PS1='$ '; clear; echo ici-$((40+2))");
  await expect(lignes(page)).toContainText("ici-42");
  await page.screenshot({ path: join(info.outputDir, "terminal-pc.png") });
  // Le réglage coupé, il se ferme.
  await regler(page, { containers: "off" });
  const r = await reglagesProjet(page, "Comportement");
  await r.getByRole("checkbox", { name: "Terminal sur le PC, hors conteneur" }).uncheck();
  await page.keyboard.press("Escape");
  await expect(c.locator(".terminal-ou")).toHaveText(/^Terminé/);
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("un terminal a les touches qui manquent au clavier", async ({ page }, info) => {
    await page.goto("/#token=e2e");
    await page.locator(".new-project input").fill(`Terminal tel ${info.project.name}`);
    await page.locator(".new-project button").click();
    await expect(page.getByRole("tab", { name: "Cartes" })).toBeVisible();
    const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
    const id = projets.find((p: { name: string }) => p.name === `Terminal tel ${info.project.name}`).id;
    const pose = await page.request.post(`/api/projects/${id}/modeles/livre/terminal/poser`, {
      headers: entetes,
      data: { canevas: "root", x: 0, y: 0 },
    });
    expect(pose.ok()).toBe(true);
    await page.getByRole("tab", { name: "Cartes" }).click();
    await page.locator(".liste-cartes li").filter({ hasText: "Terminal" }).getByRole("button").first().click();
    await page.getByRole("button", { name: "Conteneur du projet" }).tap();
    await expect(page.locator(".terminal-ou")).toHaveText("Conteneur du projet");
    await page.locator(".xterm").tap();
    await taper(page, "PS1='$ '; clear; echo ici-$((40+2))");
    await expect(lignes(page)).toContainText("ici-42");
    // Comme dans tout terminal, Ctrl+C jette ce qui est tapé et pas encore lu :
    // on attend que la commande ait commencé (« parti », sans ses guillemets).
    await taper(page, "echo par''ti; sleep 60");
    await expect(lignes(page)).toContainText(/parti(?!;)/);
    // Reçu juste avant que « sleep » parte, il se perd : on recommence, et
    // l'invite rendue dit que c'est arrêté.
    await expect(async () => {
      await page.getByRole("button", { name: "Interrompre" }).tap();
      await expect(lignes(page)).toContainText(/\^C[\s\S]*\$ /, { timeout: 1000 });
    }).toPass({ timeout: 15_000 });
    await page.getByRole("button", { name: "Haut" }).tap();
    await expect(lignes(page)).toContainText(/\^C[\s\S]*sleep 60/);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.screenshot({ path: join(info.outputDir, "terminal-telephone.png") });
  });
});
