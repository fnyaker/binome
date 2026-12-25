import { type FrameLocator, type Page, expect, test } from "@playwright/test";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// La carte Électronique (docs/modeles.md) : un schéma et ses feuilles, son
// circuit, le composant choisi dans l'un éclairé dans l'autre, la nomenclature.

test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toHaveCount(1);
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const projet = projets.find((x: { name: string }) => x.name === nom);
  const travail = join(DATA, projet.id, "espace-agents");
  return {
    /** L'agent appelle un outil ; rend son texte. */
    outil: async (name: string, args: object = {}): Promise<string> => {
      const r = await page.request.post(`/api/projects/${projet.id}/mcp?agent=${projet.agents[0].id}`, {
        headers: entetes,
        timeout: 100_000,
        data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } },
      });
      const { result } = await r.json();
      const { text } = result.content[0];
      expect(result.isError, text).toBeFalsy();
      return text;
    },
    ecrire: (chemin: string, contenu: string | Buffer) => {
      mkdirSync(join(travail, chemin, ".."), { recursive: true });
      writeFileSync(join(travail, chemin), contenu);
    },
  };
}

const cadre = (page: Page, titre: string): FrameLocator => page.frameLocator(`.element.carte iframe[title="${titre}"]`);
const photo = async (page: Page, nom: string) => {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};
const EXEMPLE = (nom: string) => readFileSync(join(import.meta.dirname, "exemples", nom));

/** Le point (x, y) en millimètres d'un dessin vu en entier dans la boîte `b`. */
async function viser(v: FrameLocator, [x0, y0, x1, y1]: number[], x: number, y: number) {
  const [l, h] = await v.locator("#vue").evaluate((e) => [e.clientWidth, e.clientHeight]);
  const k = Math.min((l - 32) / (x1 - x0), (h - 32) / (y1 - y0));
  await v.locator("#vue").click({ position: { x: l / 2 + (x - (x0 + x1) / 2) * k, y: h / 2 + (y - (y0 + y1) / 2) * k } });
}
const CIRCUIT = [99.95, 99.95, 140.05, 125.05];
const poser = (ecrire: (c: string, t: Buffer) => void) => {
  for (const f of ["alim.kicad_sch", "temoin.kicad_sch", "alim.kicad_pcb"]) ecrire(`carte/${f}`, EXEMPLE(f));
};

test("un schéma et son circuit se répondent, la nomenclature arrive dans un tableau", async ({ page }) => {
  const { outil, ecrire } = await nouveauProjet(page, "Carte mère");
  poser(ecrire);
  await outil("creer_carte", { modele: "electronique", titre: "Schéma", x: 0, y: 0, hauteur: 370, parametres: { fichier: "carte/alim.kicad_sch", publie: "projet/nomenclature" } });
  await outil("creer_carte", { modele: "electronique", titre: "Circuit", x: 0, y: 390, largeur: 700, hauteur: 410, parametres: { fichier: "carte/alim.kicad_pcb" } });
  await outil("creer_carte", { modele: "tableau", titre: "Nomenclature", x: 720, y: 0, parametres: { ecoute: "projet/nomenclature" } });
  const s = cadre(page, "Schéma");
  const c = cadre(page, "Circuit");
  await expect(s.locator("#toile")).toHaveAttribute("aria-label", "Schéma carte/alim.kicad_sch");
  await expect(c.locator("#toile")).toHaveAttribute("aria-label", "Circuit carte/alim.kicad_pcb");
  // Les composants de la feuille « Témoin » y sont aussi.
  const lignes = cadre(page, "Nomenclature").locator("tbody tr");
  await expect(lignes).toHaveCount(4);
  await expect(lignes.nth(1)).toContainText("R1, R2");
  await expect(s.getByLabel("Feuille", { exact: true }).locator("option")).toHaveText(["Première feuille", "Témoin"]);

  // Un composant cliqué sur le circuit s'éclaire sur le schéma, à sa feuille.
  // Chromium donne à la page un clic trop proche de l'affichage du cadre.
  await expect(async () => {
    await viser(c, CIRCUIT, 126, 118);
    await expect(s.getByLabel("Feuille", { exact: true })).toHaveValue("1", { timeout: 1000 });
  }).toPass();
  await s.getByRole("button", { name: "Composants et couches" }).click();
  await expect(s.locator("#composants button[aria-pressed=true]")).toHaveText("R10330");
  // Et l'inverse, par la recherche : une valeur choisit tous ceux qui l'ont.
  await s.getByLabel("Chercher un composant").fill("1µF");
  await s.getByLabel("Chercher un composant").press("Enter");
  await expect(s.getByLabel("Feuille", { exact: true })).toHaveValue("0");
  await c.getByRole("button", { name: "Composants et couches" }).click();
  await expect(c.locator("#composants button[aria-pressed=true] b")).toHaveText(["C1", "C2"]);
  await photo(page, "electronique");
  await s.getByLabel("Chercher un composant").fill("Z9");
  await s.getByLabel("Chercher un composant").press("Enter");
  expect(await s.getByLabel("Chercher un composant").evaluate((e: HTMLInputElement) => e.validationMessage)).toBe("Aucun composant n'a ce repère ni cette valeur.");

  // Le schéma change : la carte et la nomenclature suivent.
  ecrire("carte/temoin.kicad_sch", EXEMPLE("temoin.kicad_sch").toString().replace('"330"', '"470"'));
  await expect(cadre(page, "Nomenclature").locator("tbody")).toContainText("470");
});

test("l'entraxe de deux trous se mesure, une couche s'éteint, une feuille absente se dit", async ({ page }) => {
  const { outil, ecrire } = await nouveauProjet(page, "Trous");
  ecrire("alim.kicad_pcb", EXEMPLE("alim.kicad_pcb"));
  ecrire("alim.kicad_sch", EXEMPLE("alim.kicad_sch"));
  const cree = await outil("creer_carte", { modele: "electronique", titre: "Circuit", x: 0, y: 0, parametres: { fichier: "alim.kicad_pcb" } });
  await outil("creer_carte", { modele: "electronique", titre: "Schéma", x: 0, y: 520, largeur: 600, hauteur: 360, parametres: { fichier: "alim.kicad_sch" } });
  const c = cadre(page, "Circuit");
  await expect(c.locator("#toile")).toHaveAttribute("aria-label", /Circuit/);
  await expect(async () => {
    await c.getByRole("button", { name: "Mesurer", exact: true }).click();
    await expect(c.locator("#consigne")).toBeVisible({ timeout: 500 });
  }).toPass();
  await viser(c, CIRCUIT, 104.3, 104.3);
  await viser(c, CIRCUIT, 135.8, 104.2);
  await expect(c.locator("#mesures b")).toHaveText("32 mm");
  await page.keyboard.press("Escape");
  await expect(c.locator("#consigne")).toBeHidden();
  await c.getByLabel("B.Cu, plans").uncheck();
  // Relu, le circuit garde ses couches éteintes.
  ecrire("alim.kicad_pcb", EXEMPLE("alim.kicad_pcb").toString().replaceAll('"R10"', '"R11"'));
  await expect(c.locator("#composants")).toContainText("R11");
  await expect(c.getByLabel("B.Cu, plans")).not.toBeChecked();
  await photo(page, "electronique-mesure");
  const id = cree.match(/Carte (\S+) créée/)?.[1];
  expect(await outil("lire_carte", { id })).toContain("mesure:");

  const s = cadre(page, "Schéma");
  await s.getByRole("button", { name: "Composants et couches" }).click();
  await expect(s.locator("#remarques")).toContainText("Feuille « temoin.kicad_sch »");
  // Elle arrive : la carte l'ouvre d'un clic sur son cadre.
  ecrire("temoin.kicad_sch", EXEMPLE("temoin.kicad_sch"));
  await expect(s.locator("#remarques")).toHaveText("");
  await expect(s.getByLabel("Feuille", { exact: true })).toBeVisible();
  ecrire("alim.kicad_pcb", "EESchema Schematic File Version 4");
  await expect(c.locator("#attente")).toContainText("Ce schéma vient de KiCad 5");
});
