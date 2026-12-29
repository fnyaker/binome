import { type Page, expect, test } from "@playwright/test";

import { reglages, reglagesProjet } from "./rubriques";

// Thème Encre / Papier : variables calculées par le navigateur, polices
// embarquées, feuille des cartes, accent propre au projet (docs/theme.md).

// Couleur de fond calculée de la page : la variable --ground résolue par le navigateur.
const fond = (page: Page) => page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor);
const variable = (page: Page, nom: string) =>
  page.evaluate((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(), nom);

test.beforeEach(async ({ page }) => {
  await page.goto("/#token=e2e");
});

test("basculer entre Encre et Papier change les couleurs calculées, et le choix est gardé", async ({ page }) => {
  const dialog = await reglages(page, "Général");
  const theme = dialog.getByLabel("Thème");
  await expect(theme.locator("option")).toHaveText(["Système", "Encre (sombre)", "Papier (clair)"]);

  await theme.selectOption("papier");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "papier");
  await expect.poll(() => fond(page)).toBe("rgb(243, 240, 232)");
  expect(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toBe("light");

  await theme.selectOption("encre");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "encre");
  await expect.poll(() => fond(page)).toBe("rgb(12, 12, 11)");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();

  // Rechargé : le thème est posé avant même la réponse du moteur.
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "encre");
  expect(await fond(page)).toBe("rgb(12, 12, 11)");

  // Les autres tests suivent le système (projets « encre » et « papier ») : on y revient.
  await reglages(page, "Général");
  await theme.selectOption("system");
  await expect(dialog.getByText("Enregistré automatiquement.")).toBeVisible();
  await expect(page.locator("html")).not.toHaveAttribute("data-theme", /./);
});

test("le thème Système suit le navigateur", async ({ page }, info) => {
  const sombre = info.project.use.colorScheme === "dark";
  await expect.poll(() => fond(page)).toBe(sombre ? "rgb(12, 12, 11)" : "rgb(243, 240, 232)");
});

test("les polices sont embarquées et la feuille des cartes est servie", async ({ page }) => {
  const externes: string[] = [];
  page.on("request", (r) => {
    if (!r.url().startsWith("http://127.0.0.1")) externes.push(r.url());
  });
  await page.reload();
  // La langue se charge avant l'interface : les polices ne sont demandées qu'une fois celle-ci là.
  await expect(page.locator(".new-project")).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  const chargees = await page.evaluate(() =>
    ["Instrument Sans", "Bricolage Grotesque", "JetBrains Mono"].map((f) =>
      [...document.fonts].some((x) => x.family.replace(/"/g, "") === f && x.status === "loaded"),
    ),
  );
  // Le mono n'est chargé que s'il sert sur la page d'accueil : on exige les deux autres.
  expect(chargees.slice(0, 2)).toEqual([true, true]);
  expect(externes).toEqual([]);
  expect(await page.evaluate(() => getComputedStyle(document.body).fontFamily)).toContain("Instrument Sans");

  const feuille = await page.request.get("/binome.css");
  expect(feuille.ok()).toBe(true);
  expect(feuille.headers()["content-type"]).toContain("text/css");
  const css = await feuille.text();
  for (const jeton of ["--accent-surface", "--glass-1", "--radius-card", "@font-face", ".puce", ".erreur"])
    expect(css).toContain(jeton);
});

test("un accent propre au projet remplace le citron vert, puis s'en va", async ({ page }) => {
  await page.locator(".new-project input").fill("Accent");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  expect(await variable(page, "--accent-surface")).toMatch(/light-dark/);

  const projet = await reglagesProjet(page, "Apparence et archivage");
  await projet.getByLabel("Accent du projet", { exact: true }).selectOption("propre");
  await projet.getByLabel(/Couleur de l'accent/).fill("#1b2a6b");
  await expect.poll(() => variable(page, "--accent-surface")).toBe("#1b2a6b");
  // Trop sombre pour Encre : l'encre est corrigée, et l'humain le voit.
  await expect(projet.locator(".accent-note")).toContainText("Encre corrigée à 4,5:1");
  await page.keyboard.press("Escape");

  // Rechargé, l'accent du projet revient ; hors du projet, il disparaît.
  await page.reload();
  await expect.poll(() => variable(page, "--accent-surface")).toBe("#1b2a6b");
  await page.getByRole("button", { name: "← Projets" }).click();
  await expect.poll(() => variable(page, "--accent-surface")).toMatch(/light-dark/);
});
