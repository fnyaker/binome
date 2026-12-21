import { type Page, expect, test } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Fichiers liés aux cartes, agrandir et plein écran, glisser-déposer
// (docs/cartes.md § 14) : une carte liée à un fichier texte se recharge quand
// il change sur le disque ; une carte s'agrandit au canevas et Échap la rend
// à sa taille ; un fichier déposé est copié dans le dossier de travail et une
// carte le montre.

const entetes = { "x-binome-token": "e2e" };
// Le dossier des données du moteur, partagé par playwright.config.ts.
const DATA = process.env.BINOME_E2E_DATA!;

async function envoyer(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
}

/** L'agent (faux harness) appelle un outil MCP. */
const outil = (page: Page, nom: string, args: unknown) => envoyer(page, `outil:json ${nom} ${JSON.stringify(args)}`);

/** Crée le projet et rend son dossier de travail. */
async function nouveauProjet(page: Page, nom: string): Promise<string> {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const p = projets.find((x: { name: string }) => x.name === nom);
  return join(DATA, p.id, "espace-agents");
}

const LECTRICE = {
  titre: "Lectrice",
  html: '<pre id="t">…</pre>',
  manifeste: { fichiers: ["notes/*.txt"] },
  js: [
    "const t = document.getElementById('t');",
    "const voir = () => binome.fichiers.lire('notes/a.txt').then((s) => { t.textContent = s; }, (e) => { t.textContent = 'refus : ' + e.message; });",
    "voir();",
    "binome.fichiers.surChangement('notes/*.txt', voir);",
    "document.body.dataset.charge = String(Date.now());",
  ].join("\n"),
  x: 0,
  y: 0,
};

test("une carte liée à un fichier texte le relit quand il change sur le disque", async ({ page }) => {
  const travail = await nouveauProjet(page, "Fichiers lus");
  mkdirSync(join(travail, "notes"), { recursive: true });
  writeFileSync(join(travail, "notes", "a.txt"), "première version");
  await outil(page, "creer_carte", LECTRICE);
  const cadre = page.frameLocator(".element.carte iframe");
  await expect(cadre.locator("#t")).toHaveText("première version");
  const charge = await cadre.locator("body").getAttribute("data-charge");

  // Réécrit à côté de Binome : la carte relit le fichier, sans se recharger.
  writeFileSync(join(travail, "notes", "a.txt"), "deuxième version");
  await expect(cadre.locator("#t")).toHaveText("deuxième version");
  await expect(cadre.locator("body")).toHaveAttribute("data-charge", charge!);
});

test("une carte s'agrandit au canevas, passe en plein écran, et Échap la rend à sa taille", async ({ page }) => {
  await nouveauProjet(page, "Cartes agrandies");
  await outil(page, "creer_carte", {
    titre: "Grande",
    html: '<p id="p">prête</p>',
    js: "document.body.dataset.charge = String(Date.now());",
    x: 40,
    y: 40,
  });
  const carte = page.locator(".element.carte");
  const cadre = page.frameLocator(".element.carte iframe");
  await expect(cadre.locator("#p")).toHaveText("prête");
  const charge = await cadre.locator("body").getAttribute("data-charge");
  await page.getByRole("button", { name: "+ Note" }).click();
  const note = page.locator(".element.note");
  await expect(note).toBeVisible();
  await page.locator(".viewport").click({ position: { x: 5, y: 5 } });
  const avant = (await carte.boundingBox())!;

  // Agrandie : la carte occupe le canevas, la note se replie.
  await carte.getByRole("button", { name: "Agrandir" }).click();
  await expect(carte).toHaveClass(/agrandie/);
  await expect(note).toBeHidden();
  const cadreVue = (await page.locator(".viewport").boundingBox())!;
  const grande = (await carte.boundingBox())!;
  expect(grande.width).toBeGreaterThan(cadreVue.width - 40);
  expect(grande.height).toBeGreaterThan(cadreVue.height - 40);
  // La carte ne s'est pas rechargée : elle est restée un élément à sa place.
  await expect(cadre.locator("body")).toHaveAttribute("data-charge", charge!);

  // Échap dans la page : elle revient à sa taille.
  await page.keyboard.press("Escape");
  await expect(carte).not.toHaveClass(/agrandie/);
  await expect(note).toBeVisible();
  expect((await carte.boundingBox())!.width).toBeCloseTo(avant.width, 0);

  // Échap dans la carte elle-même : le pont le dit à l'interface.
  await carte.getByRole("button", { name: "Agrandir" }).click();
  await expect(carte).toHaveClass(/agrandie/);
  await cadre.locator("#p").click();
  await page.keyboard.press("Escape");
  await expect(carte).not.toHaveClass(/agrandie/);

  // Plein écran : le canevas occupe l'écran, la carte agrandie l'occupe.
  await carte.getByRole("button", { name: "Plein écran" }).click();
  await expect(carte).toHaveClass(/agrandie/);
  await expect.poll(() => page.evaluate(() => document.fullscreenElement?.classList.contains("viewport"))).toBe(true);
  await page.keyboard.press("Escape");
  await expect(carte).not.toHaveClass(/agrandie/);
  await expect.poll(() => page.evaluate(() => document.fullscreenElement === null)).toBe(true);
  await expect(cadre.locator("body")).toHaveAttribute("data-charge", charge!);
});

test("un fichier déposé dans le canevas est copié dans le dossier de travail et une carte le montre", async ({ page }) => {
  const travail = await nouveauProjet(page, "Fichiers déposés");
  const viewport = page.locator(".viewport");
  const boite = (await viewport.boundingBox())!;
  const transfert = await page.evaluateHandle(() => {
    const d = new DataTransfer();
    d.items.add(new File(["bonjour du disque"], "note.txt", { type: "text/plain" }));
    return d;
  });
  const place = { clientX: boite.x + 200, clientY: boite.y + 150 };
  await viewport.dispatchEvent("dragover", { dataTransfer: transfert, ...place });
  await expect(viewport).toHaveClass(/survol/);
  await viewport.dispatchEvent("drop", { dataTransfer: transfert, ...place });
  await expect(viewport).not.toHaveClass(/survol/);

  // La copie, sous le dossier des fichiers déposés ; la carte qui la montre.
  const copie = join(travail, "deposes", "note.txt");
  await expect.poll(() => existsSync(copie)).toBe(true);
  expect(readFileSync(copie, "utf8")).toBe("bonjour du disque");
  const carte = page.locator(".element.carte");
  await expect(carte.locator(".carte-titre")).toHaveValue("note.txt");
  const cadre = page.frameLocator('iframe[title="note.txt"]');
  await expect(cadre.locator("#vue")).toContainText("bonjour du disque");

  // Un second dépôt du même nom ne l'écrase pas.
  await viewport.dispatchEvent("drop", { dataTransfer: transfert, ...place });
  await expect.poll(() => existsSync(join(travail, "deposes", "note (2).txt"))).toBe(true);
  await expect(page.locator(".element.carte")).toHaveCount(2);

  // La carte suit le fichier : réécrit sur le disque, elle le montre.
  writeFileSync(copie, "réécrit à côté");
  await expect(cadre.locator("#vue")).toContainText("réécrit à côté");
});

test("une image collée dans le fil ou le canevas est copiée dans le dossier de travail", async ({ page }) => {
  const travail = await nouveauProjet(page, "Images collées");
  // Un PNG d'un pixel, sans nom : le presse-papiers n'en donne pas toujours.
  const coller = (selecteur: string) =>
    page.evaluate((s) => {
      const octets = Uint8Array.from(
        atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="),
        (c) => c.charCodeAt(0),
      );
      const d = new DataTransfer();
      d.items.add(new File([octets], "", { type: "image/png" }));
      document.querySelector(s)!.dispatchEvent(new ClipboardEvent("paste", { clipboardData: d, bubbles: true, cancelable: true }));
    }, selecteur);

  // Dans le fil : la copie, et le message dit où elle est.
  const champ = page.locator('textarea[aria-label="Message"]');
  await champ.fill("regarde");
  await coller('textarea[aria-label="Message"]');
  await expect(champ).toHaveValue("regarde [image collée : deposes/collage.png]");
  expect(existsSync(join(travail, "deposes", "collage.png"))).toBe(true);
  await expect(page.locator(".element.carte")).toHaveCount(0);

  // Dans le canevas : une seconde copie, et une carte qui la montre.
  await page.locator(".viewport").click({ position: { x: 5, y: 5 } });
  await coller(".viewport");
  await expect(page.locator(".element.carte .carte-titre")).toHaveValue("collage (2).png");
  expect(existsSync(join(travail, "deposes", "collage (2).png"))).toBe(true);
  await expect(page.frameLocator(".element.carte iframe").locator("#vue img")).toBeVisible();
});
