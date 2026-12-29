import { type Locator, type Page, expect, test } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { type Server, createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";

import { plugin } from "./plugin-faux";

// La carte Image (docs/images.md) sur le vrai moteur : créer avec un faux serveur
// d'images qui parle comme OpenAI, retoucher par des outils exacts, et ne changer
// qu'une zone avec un modèle. Toute la suite passe dans les deux thèmes.

test.use({ viewport: { width: 1500, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;

type Couleur = [number, number, number];
const BLEU: Couleur = [20, 60, 200];
const VERT: Couleur = [30, 160, 70];
const ROUGE: Couleur = [220, 30, 30];

/** Un PNG, un point après l'autre. */
function png(l: number, h: number, couleur: (x: number, y: number) => Couleur): Buffer {
  const morceau = (nom: string, corps: Buffer) => {
    const [taille, somme, dedans] = [Buffer.alloc(4), Buffer.alloc(4), Buffer.concat([Buffer.from(nom), corps])];
    taille.writeUInt32BE(corps.length);
    somme.writeUInt32BE(crc32(dedans));
    return Buffer.concat([taille, dedans, somme]);
  };
  const tete = Buffer.alloc(13);
  tete.writeUInt32BE(l, 0);
  tete.writeUInt32BE(h, 4);
  tete.set([8, 2, 0, 0, 0], 8);
  const lignes = Array.from({ length: h }, (_, y) => Buffer.from([0, ...Array.from({ length: l }, (_, x) => couleur(x, y)).flat()]));
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    morceau("IHDR", tete),
    morceau("IDAT", deflateSync(Buffer.concat(lignes))),
    morceau("IEND", Buffer.alloc(0)),
  ]);
}
/** Bleue à gauche, verte à droite. */
const PAYSAGE = png(400, 200, (x) => (x < 200 ? BLEU : VERT));

/** La taille d'une image écrite par le moteur, et quelques-uns de ses points. */
const lire = (page: Page, octets: Buffer, points: [number, number][]) =>
  page.evaluate(
    async ([b64, points]) => {
      const image = await createImageBitmap(new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))]));
      const toile = new OffscreenCanvas(image.width, image.height).getContext("2d")!;
      toile.drawImage(image, 0, 0);
      return { taille: [image.width, image.height], points: points.map(([x, y]) => [...toile.getImageData(x, y, 1, 1).data].slice(0, 3)) };
    },
    [octets.toString("base64"), points] as const,
  );

// ---- Le faux serveur d'images : il peint tout en rouge, ou refuse « interdit » ----------------

let serveur: Server;
let adresse: string;
let recus: { url: string; corps: string }[] = [];
test.beforeAll(async () => {
  serveur = createServer((q, r) => {
    const bouts: Buffer[] = [];
    q.on("data", (b: Buffer) => bouts.push(b));
    q.on("end", () => {
      const corps = Buffer.concat(bouts).toString("latin1");
      recus.push({ url: q.url!, corps });
      const rendre = (code: number, x: object) => {
        r.writeHead(code, { "content-type": "application/json" });
        r.end(JSON.stringify(x));
      };
      if (q.url === "/v1/models") return rendre(200, { object: "list", data: [{ id: "peintre-a" }, { id: "peintre-b" }] });
      if (corps.includes("interdit")) return rendre(400, { error: { message: "Consigne refusee par le peintre" } });
      rendre(200, { created: 1, data: [{ b64_json: png(256, 256, () => ROUGE).toString("base64") }] });
    });
  });
  await new Promise<void>((f) => serveur.listen(0, "127.0.0.1", f));
  adresse = `http://127.0.0.1:${(serveur.address() as AddressInfo).port}/v1`;
});
test.afterAll(() => serveur.close());

/** Les modèles d'images de l'application : les autres essais n'en ont pas. */
async function regler(page: Page, imageModels: object[]) {
  const avant = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const r = await page.request.put("/api/settings", { headers: entetes, data: { ...avant, imageModels } });
  expect(r.ok(), await r.text()).toBe(true);
}
test.beforeEach(async ({ page }) => {
  recus = [];
  await regler(page, []);
});
test.afterEach(({ page }) => regler(page, []));

/** Un projet neuf et sa carte Image. `avecImage` : `photos/plage.png` y est déjà. */
async function carteImage(page: Page, nom: string, avecImage = true) {
  const p = await (await page.request.post("/api/projects", { headers: entetes, data: { name: nom } })).json();
  const dossier = join(DATA, p.id, "espace-agents");
  mkdirSync(join(dossier, "photos"), { recursive: true });
  if (avecImage) writeFileSync(join(dossier, "photos/plage.png"), PAYSAGE);
  const data = { canevas: "root", x: 0, y: 0, titre: "Image", parametres: avecImage ? { chemin: "photos/plage.png" } : {} };
  const pose = await page.request.post(`/api/projects/${p.id}/modeles/livre/image/poser`, { headers: entetes, data });
  expect(pose.ok(), await pose.text()).toBe(true);
  const id = (await pose.json()).elements[0] as string;
  await page.goto("/#token=e2e");
  await page.getByText(nom, { exact: true }).first().click();
  await expect(page.locator(".status.online")).toBeAttached();
  const c = page.locator(`[data-id="${id}"]`);
  return { c, panneau: c.getByRole("region", { name: "Retoucher" }), fichier: (chemin: string) => join(dossier, chemin) };
}
const ajouter = (panneau: Locator, nom: string) => panneau.getByRole("group", { name: "Ajouter une retouche" }).getByRole("button", { name: nom, exact: true }).click();
const autreGeste = async (page: Page, c: Locator, nom: string) => {
  await c.getByRole("button", { name: "Autres gestes sur cette image" }).click();
  await page.getByRole("button", { name: nom, exact: true }).click();
};

test("règle un modèle depuis la carte vide, puis crée une image", async ({ page }) => {
  const { c, fichier } = await carteImage(page, "Image créée", false);
  await expect(c.getByText("Aucun modèle d'images n'est réglé.")).toBeVisible();
  await c.getByRole("button", { name: "Régler un modèle" }).click();

  // Sur ce PC : « Essayer » demande ses modèles au serveur, sans rien créer.
  const section = page.locator("section.modeles-image");
  await section.getByRole("button", { name: "Sur ce PC" }).click();
  await section.getByLabel("Nom", { exact: true }).fill("Peintre");
  await section.getByLabel("Adresse", { exact: true }).fill(adresse);
  await section.getByRole("button", { name: "Essayer", exact: true }).click();
  await section.getByLabel("Modèles du serveur").selectOption("peintre-b");
  await section.getByRole("button", { name: "Enregistrer le modèle" }).click();
  await expect(section.locator("[data-modele-image]")).toHaveCount(1);
  expect(recus.map((r) => r.url)).toEqual(["/v1/models"]);
  await page.keyboard.press("Escape");
  await expect(section).toHaveCount(0);

  // Un refus du serveur se lit, et la description reste.
  const creer = c.getByRole("form", { name: "Créer une image" });
  const description = creer.getByLabel("Ce que l'image montre");
  await expect(creer.getByRole("button", { name: "Créer l'image" })).toBeDisabled();
  await description.fill("Un phare interdit");
  await creer.getByRole("button", { name: "Créer l'image" }).click();
  await expect(c.getByRole("alert")).toContainText("Consigne refusee par le peintre");
  await expect(description).toHaveValue("Un phare interdit");
  await c.getByRole("button", { name: "Fermer l'avis" }).click();
  await expect(c.getByRole("alert")).toHaveCount(0);

  await description.fill("Un phare rouge");
  await creer.getByText("Paysage", { exact: true }).click();
  await description.press("Control+Enter");
  await expect(c.getByText("Image créée : images/un-phare-rouge.png.")).toBeVisible();
  await expect(c.getByRole("region", { name: "Retoucher" })).toBeVisible();
  const envoi = recus.at(-1)!;
  expect(envoi.url).toBe("/v1/images/generations");
  expect(JSON.parse(envoi.corps)).toMatchObject({ model: "peintre-b", prompt: "Un phare rouge" });
  expect((await lire(page, readFileSync(fichier("images/un-phare-rouge.png")), [[5, 5]])).points).toEqual([ROUGE]);
});

test("empile des retouches exactes, enregistre une copie, puis remplace et annule", async ({ page }) => {
  const { c, panneau, fichier } = await carteImage(page, "Image retouchée");
  const pile = panneau.locator(".image-op");
  const copie = panneau.getByRole("button", { name: "Enregistrer une copie" });
  await expect(copie).toBeDisabled();

  await ajouter(panneau, "Retourner");
  await ajouter(panneau, "Recadrer");
  await panneau.getByLabel("Largeur (%)").fill("50");
  await panneau.getByLabel("Largeur (%)").press("Enter");
  await panneau.getByLabel("Gauche (%)").fill("0");
  await panneau.getByLabel("Gauche (%)").press("Enter");
  await panneau.getByLabel("Haut (%)").fill("0");
  await panneau.getByLabel("Haut (%)").press("Enter");
  await panneau.getByLabel("Hauteur (%)").fill("100");
  await panneau.getByLabel("Hauteur (%)").press("Enter");
  await ajouter(panneau, "Couleurs");
  await panneau.getByLabel("Saturation").fill("-100");
  await expect(pile).toHaveCount(3);

  // Masquée, retirée, annulée : la pile se défait pas à pas.
  await panneau.getByRole("button", { name: "Masquer Couleurs" }).click();
  await expect(pile.nth(2)).toContainText("masquée");
  await panneau.getByRole("button", { name: "Retirer Retourner" }).click();
  await expect(pile).toHaveCount(2);
  await panneau.getByRole("button", { name: "Annuler", exact: true }).click();
  await expect(pile).toHaveCount(3);

  // Rien n'a bougé sur le disque. La copie : retournée et coupée, sans l'opération masquée.
  expect(readFileSync(fichier("photos/plage.png")).equals(PAYSAGE)).toBe(true);
  await copie.click();
  await expect(c.getByText(/^Copie enregistrée : .*plage-2\.png/)).toBeVisible();
  await expect(pile).toHaveCount(0);
  expect(readFileSync(fichier("photos/plage.png")).equals(PAYSAGE)).toBe(true);
  expect(await lire(page, readFileSync(fichier("photos/plage-2.png")), [[0, 0], [199, 199]])).toEqual({ taille: [200, 200], points: [VERT, VERT] });

  // Comparer avec l'image d'avant, puis y revenir.
  await c.getByRole("button", { name: "Comparer", exact: true }).click();
  await expect(c.getByText("Image d'avant").first()).toBeVisible();
  await c.getByRole("button", { name: "Comparer", exact: true }).click();
  await autreGeste(page, c, "Revenir à l'image d'avant");
  await expect(c.getByText("400 × 200")).toBeVisible();

  // Remplacer écrit le fichier ; annuler rend les octets d'avant et la pile, en une étape.
  await ajouter(panneau, "Retourner");
  await panneau.getByRole("button", { name: "Remplacer" }).click();
  await expect(c.getByText("Image remplacée.")).toBeVisible();
  await expect(pile).toHaveCount(0);
  expect((await lire(page, readFileSync(fichier("photos/plage.png")), [[0, 0], [399, 0]])).points).toEqual([VERT, BLEU]);
  await panneau.getByRole("button", { name: "Annuler", exact: true }).click();
  await expect(pile).toHaveCount(1);
  await expect.poll(() => readFileSync(fichier("photos/plage.png")).equals(PAYSAGE)).toBe(true);
  await panneau.getByRole("button", { name: "Annuler", exact: true }).click();
  await expect(pile).toHaveCount(0);

  // Sous un autre nom, dans un dossier neuf et un autre format.
  await autreGeste(page, c, "Enregistrer sous un autre nom…");
  const nom = page.getByRole("form", { name: "Enregistrer sous un autre nom" });
  await nom.getByRole("textbox").fill("affiches/plage.jpg");
  await nom.getByRole("button", { name: "Enregistrer" }).click();
  await expect(c.getByText(/^Copie enregistrée : .*plage\.jpg/)).toBeVisible();
  expect([...readFileSync(fichier("affiches/plage.jpg")).subarray(0, 2)]).toEqual([0xff, 0xd8]);
});

test("ne change avec un modèle que la zone tracée", async ({ page }) => {
  await regler(page, [{ id: "peintre", nom: "Peintre", sorte: "openai", adresse, modele: "peintre-a" }]);
  const { c, panneau, fichier } = await carteImage(page, "Image par zone");
  await panneau.getByText("Modèle", { exact: true }).click();
  const formulaire = panneau.getByRole("form", { name: "Modifier avec un modèle" });
  await formulaire.getByLabel("Ce qu'il faut changer").fill("Une bouée rouge");
  await formulaire.getByLabel("Seulement dans une zone").check();
  // Elle se trace sur l'image, de son coin haut gauche à son milieu.
  const b = (await c.locator(".image-cadre").boundingBox())!;
  await page.mouse.move(b.x + 2, b.y + 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2, { steps: 6 });
  await page.mouse.up();
  await expect(formulaire.getByLabel("Largeur (%)")).toHaveValue(/^(49|50)/);
  await formulaire.getByRole("button", { name: "Modifier l'image" }).click();
  await expect(c.getByText("C'est fait : plage-2.png. L'image d'avant n'a pas changé.")).toBeVisible();

  const envoi = recus.at(-1)!;
  expect(envoi.url).toBe("/v1/images/edits");
  expect(envoi.corps).toContain("peintre-a");
  expect(readFileSync(fichier("photos/plage.png")).equals(PAYSAGE)).toBe(true);
  // Le milieu de la zone est repeint ; loin d'elle, chaque point est celui d'avant.
  const r = await lire(page, readFileSync(fichier("photos/plage-2.png")), [[100, 50], [100, 180], [300, 50], [399, 199]]);
  expect(r).toEqual({ taille: [400, 200], points: [ROUGE, BLEU, VERT, VERT] });
});

test("s'ouvre dans la carte d'un plugin, qui reçoit le même fichier", async ({ page }) => {
  // Un plugin pour « **/*.png », retiré à la fin : les autres essais ne doivent pas le voir.
  const examen = await page.request.post("/api/plugins/examiner", {
    headers: { ...entetes, "content-type": "application/octet-stream" },
    data: plugin("png", "Salut png"),
  });
  expect(examen.ok(), await examen.text()).toBe(true);
  const { empreinte } = (await examen.json()).plugin;
  expect((await page.request.post("/api/plugins/installer", { headers: entetes, data: { empreinte } })).ok()).toBe(true);
  try {
    const { c } = await carteImage(page, "Image et plugin");
    await c.getByRole("button", { name: "Ouvrir avec Lecteur png" }).click();
    await expect(page.frameLocator('iframe[title^="plage.png"]').locator("#chemin")).toHaveText("photos/plage.png");
    // La carte Image reste là, sur la même image.
    await expect(c.getByText("400 × 200")).toBeVisible();
  } finally {
    expect((await page.request.delete(`/api/plugins/png/${empreinte}`, { headers: entetes })).ok()).toBe(true);
  }
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("se retouche au doigt, sans rien qui dépasse", async ({ page }) => {
    const { fichier } = await carteImage(page, "Image de poche");
    await page.getByRole("tab", { name: "Cartes" }).tap();
    await page.locator(".liste-cartes button").first().tap();
    const panneau = page.getByRole("region", { name: "Retoucher" });
    await panneau.getByRole("button", { name: "Retourner", exact: true }).tap();
    await expect(panneau.locator(".image-op")).toHaveCount(1);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    // Le panneau et ses boutons tiennent dans l'écran.
    const copie = panneau.getByRole("button", { name: "Enregistrer une copie" });
    for (const x of [panneau, copie]) {
      const b = (await x.boundingBox())!;
      expect(b.x).toBeGreaterThanOrEqual(0);
      expect(b.x + b.width).toBeLessThanOrEqual(390);
    }
    await copie.tap();
    await expect(page.getByText(/^Copie enregistrée : /)).toBeVisible();
    expect(existsSync(fichier("photos/plage-2.png"))).toBe(true);
    expect((await lire(page, readFileSync(fichier("photos/plage-2.png")), [[0, 0]])).points).toEqual([VERT]);
  });
});
