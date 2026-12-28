import { type Page, expect, test } from "@playwright/test";

import { reglagesProjet } from "./rubriques";

// Les modèles de projet (docs/modeles-de-projet.md) contre le vrai moteur :
// ce que projets-modeles.spec.ts simule, posé, annulé et gardé pour de bon.

const entetes = { "x-binome-token": "e2e" };

async function nouveau(page: Page, nom: string) {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.getByRole("button", { name: "Partir d'un modèle…" }).click();
  return page.getByRole("dialog", { name: "Nouveau projet" });
}
const lire = async (page: Page, route: string) => (await page.request.get(route, { headers: entetes })).json();
const ouvert = async (page: Page) => {
  await expect(page.locator(".status.online")).toBeVisible();
  return new URL(page.url()).searchParams.get("projet")!;
};


test("chaque modèle livré se montre, se crée avec toutes ses cases, et ses cartes marchent", async ({ page }) => {
  for (const modele of ["Conception logicielle", "Conception hardware", "Jeu vidéo", "Apprentissage"]) {
    const f = await nouveau(page, `Tout ${modele}`);
    await f.getByRole("radio", { name: modele }).check();
    for (const c of await f.getByRole("checkbox").all()) await c.check();
    const plans = f.locator(".plan");
    await expect(f.getByRole("region", { name: "Aperçu du canevas" })).toHaveAttribute("aria-busy", "false");
    const boites = await plans.first().locator(".plan-boite").count();
    expect(boites).toBeGreaterThan(2);
    await f.getByRole("button", { name: "Créer le projet" }).click();
    const id = await ouvert(page);
    await expect(page.locator(".element")).toHaveCount(boites);
    // Il s'ouvre en entier sous les yeux.
    const cadre = (await page.locator(".viewport").boundingBox())!;
    for (const e of await page.locator(".element").all()) {
      const b = (await e.boundingBox())!;
      expect(b.x >= cadre.x && b.x + b.width <= cadre.x + cadre.width + 1 && b.y + b.height <= cadre.y + cadre.height + 1, modele).toBe(true);
    }
    await page.getByRole("button", { name: "Tout voir" }).click();
    // Rien ne se recouvre.
    const r = await page.locator(".element").evaluateAll((l) => l.map((e) => e.getBoundingClientRect().toJSON()));
    for (const [i, a] of r.entries())
      for (const b of r.slice(i + 1))
        expect(a.right <= b.left + 1 || b.right <= a.left + 1 || a.bottom <= b.top + 1 || b.bottom <= a.top + 1, modele).toBe(true);
    await expect(page.locator(".carte-erreur, .carte-refus")).toHaveCount(0);
    expect((await lire(page, `/api/projects/${id}/modele-de-projet`)).nom).toBe(modele);
    if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/projet-${modele}-${test.info().project.name}.png` });
  }
});

test("une option s'ajoute à un vrai projet, s'annule et se rétablit avec son agent et son flux", async ({ page }) => {
  const reglages = await lire(page, "/api/settings");
  const harness = (defaultHarness: string | null) => page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness } });
  await harness(null);
  const f = await nouveau(page, "Ajout vrai");
  await f.getByRole("radio", { name: "Conception logicielle" }).check();
  await f.getByRole("checkbox", { name: "Agent relecteur" }).check();
  await expect(f.getByRole("note")).toContainText("Choisis d'abord un harness par défaut");
  for (const c of await f.getByRole("checkbox").all()) await c.uncheck();
  await f.getByRole("button", { name: "Créer le projet" }).click();
  const id = await ouvert(page);
  const base = await page.locator(".element").count();
  const etat = async () => {
    const p = (await lire(page, "/api/projects")).find((x: { id: string }) => x.id === id);
    const m = await lire(page, `/api/projects/${id}/modele-de-projet`);
    return { agents: p.agents.length, options: m.options.length };
  };
  const avant = await etat();
  expect(avant).toEqual({ agents: 0, options: 0 });
  await harness("opencode");
  await page.getByRole("button", { name: "Options du canevas" }).click();
  await page.getByRole("button", { name: "Ajouter au projet…" }).click();
  const a = page.getByRole("dialog", { name: "Ajouter au projet" });
  await expect(a.getByRole("radio", { name: "Conception logicielle" })).toBeChecked();
  const n = await a.getByRole("checkbox").count();
  for (const c of await a.getByRole("checkbox").all()) await c.check();
  await a.getByRole("button", { name: "Ajouter" }).click();
  await expect(a).toBeHidden();
  await expect.poll(async () => (await etat()).options).toBe(n);
  const apres = await etat();
  expect(apres.agents).toBeGreaterThan(avant.agents);
  await expect.poll(() => page.locator(".element").count()).toBeGreaterThan(base);
  const plein = await page.locator(".element").count();

  await page.locator(".avis-canevas").getByRole("button", { name: "Annuler" }).click();
  await expect(page.locator(".element")).toHaveCount(base);
  await expect.poll(etat).toEqual(avant);
  await page.keyboard.press("Control+Shift+z");
  await expect(page.locator(".element")).toHaveCount(plein);
  await expect.poll(etat).toEqual(apres);
});

test("un projet gardé se reprend, puis s'efface", async ({ page }) => {
  const f = await nouveau(page, "Atelier");
  await f.getByRole("radio", { name: "Jeu vidéo" }).check();
  await f.getByRole("button", { name: "Créer le projet" }).click();
  await ouvert(page);
  const cartes = await page.locator(".element").count();
  const nom = `Atelier ${test.info().project.name} ${Date.now()}`;
  const r = await reglagesProjet(page, "Export et modèle");
  await r.getByLabel("Nom du modèle").fill(nom);
  await r.getByRole("button", { name: "Garder ce projet" }).click();
  await expect(r.getByText(`« ${nom} » est gardé.`)).toBeVisible();

  await nouveau(page, "Repris");
  await f.getByRole("radio", { name: nom }).check();
  await f.getByRole("button", { name: "Créer le projet" }).click();
  await ouvert(page);
  await expect(page.locator(".element")).toHaveCount(cartes);
  await expect(page.getByLabel("Nom du projet")).toHaveValue("Repris");

  await nouveau(page, "");
  await f.getByRole("radio", { name: nom }).check();
  await f.getByRole("button", { name: "Effacer ce modèle" }).click();
  await f.getByRole("button", { name: "Effacer pour de bon" }).click();
  await expect(f.getByRole("radio", { name: nom })).toHaveCount(0);
});
