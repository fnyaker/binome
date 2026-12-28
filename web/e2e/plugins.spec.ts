import { type Page, expect, test } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { plugin } from "./plugin-faux";
import { reglages, reglagesProjet, rubrique } from "./rubriques";

// Les plugins (docs/plugins.md) : installer un paquet par l'interface,
// l'allumer dans un projet, poser sa carte, qui charge un module de
// `fichiers/`, puis l'éteindre et le retirer.

test.use({ viewport: { width: 1440, height: 900 } });

const entetes = { "x-binome-token": "e2e" };

async function projet(page: Page, nom: string): Promise<string> {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const liste = await (await page.request.get("/api/projects", { headers: entetes })).json();
  return liste.find((p: { name: string }) => p.name === nom).id;
}

test("un plugin s'installe, s'allume, montre sa carte, s'éteint et se retire", async ({ page }, info) => {
  // Le banc sert les deux thèmes l'un après l'autre : à chacun son plugin.
  const nom = `essai-${info.project.name}`;
  const titre = `Salut ${info.project.name}`;
  // Un agent dans le projet, quels que soient les essais d'avant.
  const reglagesLus = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", { headers: entetes, data: { ...reglagesLus, defaultHarness: "opencode" } });
  expect(res.ok()).toBeTruthy();
  await projet(page, `Plugins ${info.project.name}`);

  // Un fichier qui n'est pas un plugin : le refus du moteur, tel quel.
  const app = await reglages(page, "Plugins");
  const fichier = app.locator("input[type=file]").last();
  await fichier.setInputFiles({ name: "faux.zip", mimeType: "application/zip", buffer: Buffer.from("bonjour") });
  await expect(app.getByRole("alert")).toBeVisible();

  // Annuler la fiche n'installe rien.
  const paquet = { name: `${nom}.binome-plugin`, mimeType: "application/zip", buffer: plugin(nom, titre) };
  await fichier.setInputFiles(paquet);
  const fiche = page.getByRole("dialog", { name: `Installer « ${nom} » ?` });
  await expect(fiche).toContainText("Léa");
  await expect(fiche).toContainText("MIT");
  await expect(fiche).toContainText(titre);
  await page.screenshot({ path: info.outputPath("plugins-fiche.png") });
  await fiche.getByRole("button", { name: "Annuler" }).click();
  await expect(fiche).toHaveCount(0);
  const ligne = app.locator(`li[data-plugin="${nom}"]`);
  await expect(ligne).toHaveCount(0);

  await fichier.setInputFiles(paquet);
  await fiche.getByRole("button", { name: "Installer", exact: true }).click();
  await expect(fiche).toHaveCount(0);
  await expect(ligne).toContainText("Aucun projet ne s'en sert");
  await expect(ligne.getByRole("checkbox", { name: /dans tous les projets/ })).not.toBeChecked();
  await page.screenshot({ path: info.outputPath("plugins-installes.png") });
  await page.keyboard.press("Escape");
  await expect(app).toHaveCount(0);

  // Éteint, il n'apporte rien ; allumé dans le projet, sa carte se pose.
  const reglagesDuProjet = await reglagesProjet(page, "Plugins");
  const caseDuProjet = reglagesDuProjet.getByRole("checkbox", { name: `${nom} dans ce projet` });
  await expect(caseDuProjet).not.toBeChecked();
  await caseDuProjet.click();
  await expect(caseDuProjet).toBeChecked();
  await page.screenshot({ path: info.outputPath("plugins-projet.png") });
  // Ses outils vont aux agents, sauf à ceux qu'on décoche.
  await rubrique(reglagesDuProjet, "Serveurs MCP");
  const outils = reglagesDuProjet.locator(`[data-serveur="${nom}-outils"]`);
  await expect(outils).toContainText(`Plugin ${nom}`);
  await expect(outils.getByRole("button")).toHaveCount(0);
  const recoit = outils.getByRole("checkbox", { name: new RegExp(`reçoit ${nom}-outils`) });
  await expect(recoit).toBeChecked();
  await page.screenshot({ path: info.outputPath("plugins-outils.png") });
  await recoit.click();
  await expect(recoit).not.toBeChecked();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "+ Modèle" }).click();
  const modeles = page.getByRole("dialog", { name: "Modèles" });
  await expect(modeles.getByRole("heading", { name: `Plugin ${nom}` })).toBeVisible();
  await expect(modeles.getByRole("button", { name: `Effacer ${titre}` })).toHaveCount(0);
  await expect(modeles.getByRole("button", { name: `Partager ${titre}` })).toHaveCount(0);
  await modeles.getByRole("button", { name: `Poser ${titre}`, exact: true }).click();
  const texte = page.frameLocator(".element.carte iframe").locator("#t");
  await expect(texte).toHaveText(`Bonjour depuis le module de ${nom}`);

  // Éteint : la carte le dit, et se rallume d'où elle est.
  await reglagesProjet(page, "Plugins");
  await caseDuProjet.click();
  await expect(caseDuProjet).not.toBeChecked();
  await page.keyboard.press("Escape");
  const manque = page.getByRole("group", { name: "Plugin manquant" });
  await expect(manque).toContainText(nom);
  await expect(manque).toContainText("éteint dans ce projet");
  await expect(page.locator(".element.carte iframe")).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("plugins-manquant.png") });
  await manque.getByRole("button", { name: "Allumer dans ce projet" }).click();
  await expect(texte).toHaveText(`Bonjour depuis le module de ${nom}`);

  // Retiré : la carte garde sa place et mène aux plugins du projet.
  await page.goto("/#token=e2e");
  const encore = await reglages(page, "Plugins");
  await ligne.getByRole("button", { name: `Retirer ${nom} 1.2.0` }).click();
  await expect(ligne).toContainText("Ses cartes gardent leur contenu");
  await ligne.getByRole("button", { name: "Retirer pour de bon" }).click();
  await expect(ligne).toHaveCount(0);
  await encore.getByTitle("Fermer").click();
  await page.goBack();
  await manque.getByRole("button", { name: "Voir les plugins du projet" }).click();
  await expect(reglagesDuProjet.locator(`li[data-plugin="${nom}"]`)).toHaveAttribute("data-etat", "absent");
});

test("au téléphone, installer un plugin tient dans l'écran", async ({ page }, info) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/#token=e2e");
  await page.getByTitle("Réglages", { exact: true }).click();
  const app = page.getByRole("dialog", { name: "Réglages", exact: true });
  await rubrique(app, "Plugins");
  const nom = `telephone-${info.project.name}`;
  await app
    .locator("input[type=file]")
    .last()
    .setInputFiles({ name: "t.zip", mimeType: "application/zip", buffer: plugin(nom, "Salut") });
  const fiche = page.getByRole("dialog", { name: `Installer « ${nom} » ?` });
  await expect(fiche.getByRole("button", { name: "Installer", exact: true })).toBeInViewport();
  await page.waitForTimeout(400);
  await page.screenshot({ path: info.outputPath("plugins-telephone.png") });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await fiche.getByRole("button", { name: "Annuler" }).click();
});

for (const [ecran, viewport] of [
  ["grand écran", { width: 1440, height: 900 }],
  ["téléphone", { width: 390, height: 844 }],
] as const) {
  test(`« Ouvrir avec » allume le plugin et pose sa carte avec le fichier, une seule fois (${ecran})`, async ({ page }, info) => {
    const petit = viewport.width < 500;
    const nom = `ouvre${petit ? "-tel" : ""}-${info.project.name}`;
    // Installé sans projet : éteint partout.
    const examen = await page.request.post("/api/plugins/examiner", {
      headers: { ...entetes, "content-type": "application/octet-stream" },
      data: plugin(nom, `Salut ${nom}`),
    });
    expect(examen.ok(), await examen.text()).toBe(true);
    const { empreinte } = (await examen.json()).plugin;
    const pose = await page.request.post("/api/plugins/installer", { headers: entetes, data: { empreinte } });
    expect(pose.ok(), await pose.text()).toBe(true);

    await page.setViewportSize({ width: 1440, height: 900 });
    const id = await projet(page, `Ouvrir ${nom}`);
    const chemin = `notes/essai.${nom}`;
    const travail = join(process.env.BINOME_E2E_DATA!, id, "espace-agents");
    mkdirSync(join(travail, "notes"), { recursive: true });
    writeFileSync(join(travail, chemin), "Contenu du fichier");
    const carte = await page.request.post(`/api/projects/${id}/modeles/livre/fichier/poser`, {
      headers: entetes,
      data: { canevas: "root", x: 0, y: 0, titre: "Mon fichier", parametres: { chemin } },
    });
    expect(carte.ok(), await carte.text()).toBe(true);
    const fichier = page.locator(`[data-id="${(await carte.json()).elements[0]}"]`);
    const avec = page.getByRole("button", { name: `Ouvrir avec Lecteur ${nom}` });
    await expect(fichier.getByRole("button", { name: `Ouvrir avec Lecteur ${nom}` })).toBeVisible();
    if (petit) {
      await page.setViewportSize(viewport);
      await page.getByRole("tab", { name: "Cartes" }).click();
      await page.locator(".liste-cartes li").getByRole("button", { name: /Mon fichier/ }).click();
      await expect(avec).toBeInViewport();
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    }
    await page.screenshot({ path: info.outputPath("plugins-ouvrir-avec.png") });
    await avec.click();
    const lecteur = page.frameLocator('iframe[title^="essai."]');
    await expect(lecteur.locator("#chemin")).toHaveText(chemin);
    await expect(lecteur.locator("#contenu")).toHaveText("Contenu du fichier");
    await expect(page.locator('iframe[title^="essai."]')).toBeInViewport();
    await page.screenshot({ path: info.outputPath("plugins-ouvert.png") });
    if (petit) return;

    // À côté, sans recouvrir ; et la même carte la seconde fois.
    await expect(page.locator(".element.carte")).toHaveCount(2);
    const [a, b] = await page.locator(".element.carte").evaluateAll((l) => l.map((e) => e.getBoundingClientRect().toJSON()));
    expect(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top).toBe(true);
    await avec.click();
    await expect(avec).toBeEnabled();
    await expect(page.locator(".element.carte")).toHaveCount(2);
  });
}

test("un travail pas enregistré ne se perd pas sans demander", async ({ page }, info) => {
  const nom = `travail-${info.project.name}`;
  const examen = await page.request.post("/api/plugins/examiner", {
    headers: { ...entetes, "content-type": "application/octet-stream" },
    data: plugin(nom, `Salut ${nom}`),
  });
  const { empreinte } = (await examen.json()).plugin;
  const id = await projet(page, `Travail ${nom}`);
  await page.request.post("/api/plugins/installer", { headers: entetes, data: { empreinte, projet: id } });
  const allumer = async (allume: boolean) => {
    const r = await page.request.put(`/api/projects/${id}/plugins/${nom}`, { headers: entetes, data: { allume } });
    expect(r.ok(), await r.text()).toBe(true);
    await page.evaluate((e) => void window.dispatchEvent(new Event(e)), "binome:plugins");
  };
  const pose = await page.request.post(`/api/projects/${id}/modeles/plugin/${encodeURIComponent(`${nom}:lecteur`)}/poser`, {
    headers: entetes,
    data: { canevas: "root", x: 0, y: 0, titre: "Mon lecteur", parametres: { fichier: "a.txt" } },
  });
  expect(pose.ok(), await pose.text()).toBe(true);
  const carte = page.frameLocator('iframe[title="Mon lecteur"]');
  const texte = carte.getByRole("textbox", { name: "Texte" });
  await texte.fill("brouillon");

  // Rien n'a changé pour elle : elle reste, sans rien demander.
  await allumer(true);
  await expect(texte).toHaveValue("brouillon");
  await page.getByRole("button", { name: "← Projets" }).click();
  const question = page.getByRole("dialog", { name: "Quitter sans enregistrer ?" });
  await page.screenshot({ path: info.outputPath("plugins-quitter.png") });
  await question.getByRole("button", { name: "Rester" }).click();
  await expect(texte).toHaveValue("brouillon");

  // Son plugin s'éteint : elle devrait se recharger, mais attend.
  await allumer(false);
  await expect(page.getByRole("button", { name: "Recharger quand même" })).toBeVisible();
  await expect(texte).toHaveValue("brouillon");
  await page.screenshot({ path: info.outputPath("plugins-attend.png") });
  await carte.getByRole("button", { name: "Enregistrer" }).click();
  await expect(page.getByRole("group", { name: "Plugin manquant" })).toBeVisible();
  await page.getByRole("button", { name: "← Projets" }).click();
  await expect(question).toBeHidden();
});

test("un plugin proposé se télécharge depuis la carte Fichier, puis ouvre le fichier", async ({ page }, info) => {
  const nom = `loin-${info.project.name}`;
  const id = await projet(page, `Proposé ${nom}`);
  const chemin = `essai.${nom}`;
  const travail = join(process.env.BINOME_E2E_DATA!, id, "espace-agents");
  mkdirSync(travail, { recursive: true });
  writeFileSync(join(travail, chemin), "Venu de loin");
  const pose = await page.request.post(`/api/projects/${id}/modeles/livre/fichier/poser`, {
    headers: entetes,
    data: { canevas: "root", x: 0, y: 0, titre: "Mon fichier", parametres: { chemin } },
  });
  expect(pose.ok(), await pose.text()).toBe(true);
  await page.getByRole("button", { name: `Ouvrir avec ${nom}` }).click();
  const avis = page.getByRole("status").filter({ hasText: "n'est pas sur ce PC" });
  await expect(avis).toContainText("à télécharger");
  await page.screenshot({ path: info.outputPath("plugins-a-telecharger.png") });
  await page.getByRole("button", { name: "Télécharger le plugin" }).click();
  const fiche = page.getByRole("dialog");
  await expect(fiche).toContainText("Lire des fichiers du projet : celui que tu choisis");
  await page.screenshot({ path: info.outputPath("plugins-fiche-proposee.png") });
  await fiche.getByRole("button", { name: /^Installer/ }).click();
  await expect(page.frameLocator('iframe[title^="essai."]').locator("#contenu")).toHaveText("Venu de loin");
});
