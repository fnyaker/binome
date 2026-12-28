import { type Page, expect, test } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { crc32 } from "node:zlib";

import { reglages, reglagesProjet, rubrique } from "./rubriques";

// Les plugins (docs/plugins.md) : installer un paquet par l'interface,
// l'allumer dans un projet, poser sa carte, qui charge un module de
// `fichiers/`, puis l'éteindre et le retirer.

test.use({ viewport: { width: 1440, height: 900 } });

const entetes = { "x-binome-token": "e2e" };
const PART = "io.github.fnyaker.binome";

/** Un zip sans compression : de quoi faire un paquet sans dépendance. */
function zip(fichiers: Record<string, string>): Buffer {
  const locaux: Buffer[] = [];
  const centre: Buffer[] = [];
  let place = 0;
  for (const [chemin, texte] of Object.entries(fichiers)) {
    const [nom, corps] = [Buffer.from(chemin), Buffer.from(texte)];
    // Version, drapeaux (noms en UTF-8), sans compression, date, CRC, tailles, longueur du nom.
    const commun = Buffer.alloc(26);
    commun.writeUInt16LE(20, 0);
    commun.writeUInt16LE(0x0800, 2);
    commun.writeUInt16LE(0x21, 8);
    commun.writeUInt32LE(crc32(corps), 10);
    commun.writeUInt32LE(corps.length, 14);
    commun.writeUInt32LE(corps.length, 18);
    commun.writeUInt16LE(nom.length, 22);
    const local = Buffer.concat([Buffer.from("PK\x03\x04", "latin1"), commun, nom, corps]);
    const fin = Buffer.alloc(14);
    fin.writeUInt32LE(place, 10);
    centre.push(Buffer.concat([Buffer.from("PK\x01\x02", "latin1"), Buffer.from([20, 0]), commun, fin, nom]));
    locaux.push(local);
    place += local.length;
  }
  const repertoire = Buffer.concat(centre);
  const bout = Buffer.alloc(22);
  bout.write("PK\x05\x06", "latin1");
  bout.writeUInt16LE(centre.length, 8);
  bout.writeUInt16LE(centre.length, 10);
  bout.writeUInt32LE(repertoire.length, 12);
  bout.writeUInt32LE(place, 16);
  return Buffer.concat([...locaux, repertoire, bout]);
}

const plugin = (nom: string, titre: string) =>
  zip({
    "plugin.json": JSON.stringify({
      $schema: "https://agent-plugins.org/schemas/1.1.0/plugin.schema.json",
      name: nom,
      version: "1.2.0",
      description: "Une carte dont le texte vient d'un module.",
      author: { name: "Léa" },
      license: "MIT",
      extensions: { [PART]: { format: 1, binome: ">=0.1", ouvre: [{ motif: `**/*.${nom}`, modele: "lecteur", parametre: "fichier" }] } },
    }),
    [`${PART}/modeles/salut/modele.json`]: JSON.stringify({
      id: "salut",
      nom: titre,
      version: 1,
      description: "Dit ce que dit son module.",
      largeur: 320,
      hauteur: 200,
      parametres: [],
    }),
    [`${PART}/modeles/salut/carte.html`]: '<p id="t">Chargement</p>',
    [`${PART}/modeles/salut/carte.js`]:
      'import(binome.plugin.adresse("textes/salut.js")).then((m) => { document.getElementById("t").textContent = m.dire(binome.plugin.nom); });',
    [`${PART}/modeles/lecteur/modele.json`]: JSON.stringify({
      id: "lecteur",
      nom: `Lecteur ${nom}`,
      version: 1,
      description: "Dit le fichier qu'on lui donne.",
      largeur: 320,
      hauteur: 200,
      parametres: [{ nom: "fichier", libelle: "Fichier", sorte: "fichier", defaut: "" }],
      manifeste: { fichiers: ["{{fichier}}"] },
    }),
    [`${PART}/modeles/lecteur/carte.html`]: '<p id="chemin"></p><p id="contenu"></p>',
    [`${PART}/modeles/lecteur/carte.js`]: [
      'const chemin = binome.parametres.lire("fichier");',
      'document.getElementById("chemin").textContent = chemin;',
      'binome.fichiers.lire(chemin).then((t) => { document.getElementById("contenu").textContent = typeof t === "string" ? t : new TextDecoder().decode(t); });',
    ].join("\n"),
    [`${PART}/fichiers/textes/salut.js`]: "export const dire = (nom) => `Bonjour depuis le module de ${nom}`;",
  });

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
