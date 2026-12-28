import { type FrameLocator, type Page, expect, test } from "@playwright/test";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Les cartes Graphique, Diagramme et Vue 2D (docs/modeles.md) : de vrais
// fichiers, le bus, les réglages, et ce qu'elles disent quand il manque quelque chose.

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

const idDe = (texte: string) => texte.match(/Carte (\S+) créée/)?.[1] ?? texte;
const cadre = (page: Page, titre: string): FrameLocator => page.frameLocator(`.element.carte iframe[title="${titre}"]`);
const photo = async (page: Page, nom: string) => {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};
/** Chromium perd ou donne à la page un clic trop proche de l'affichage d'un cadre. */
const cliquer = (clic: () => Promise<void>, vu: () => Promise<void>) =>
  expect(async () => {
    await clic();
    await vu();
  }).toPass();

/** Clique le point (x, y) d'un dessin vu en entier : la vue lui laisse 16 pixels de marge. */
async function viserDans(v: FrameLocator, [l, h]: [number, number], x: number, y: number) {
  const b = (await v.locator("#vue").boundingBox())!;
  const zoom = Math.min((b.width - 32) / l, (b.height - 32) / h);
  await v.locator("#vue").click({ position: { x: b.width / 2 + (x - l / 2) * zoom, y: b.height / 2 + (y - h / 2) * zoom } });
}

test("un graphique : un fichier suivi, les valeurs, la légende, un flux et du texte collé", async ({ page }) => {
  const { outil, ecrire } = await nouveauProjet(page, "Graphiques");
  ecrire("mesures/essai.csv", "date;tension;courant\n2026-01-01;3,3;0,1\n2026-01-02;3,1;0,4\n2026-01-03;2,9;0,2\n");
  await outil("creer_carte", { modele: "graphique", titre: "Mesures", x: 0, y: 0, parametres: { fichier: "mesures/essai.csv", unite: "V" } });
  await outil("creer_carte", { modele: "graphique", titre: "Flux", x: 600, y: 0, parametres: { ecoute: "projet/temp" } });
  await outil("creer_carte", { modele: "graphique", titre: "Collé", x: 0, y: 420 });
  const m = cadre(page, "Mesures");
  await cliquer(
    () => m.getByRole("button", { name: "Valeurs" }).click(),
    () => expect(m.locator("tbody tr")).toHaveCount(3, { timeout: 500 }),
  );
  await expect(m.locator("tbody tr").first()).toContainText("3,3");
  // Le fichier change sur le disque : la carte suit.
  ecrire("mesures/essai.csv", "date;tension;courant\n2026-01-01;3,3;0,1\n2026-01-02;5;0,4\n");
  await expect(m.locator("tbody tr")).toHaveCount(2);
  await expect(m.locator("tbody tr").nth(1)).toContainText("5");
  // Un fichier cassé se dit ; le dernier dessin reste.
  await m.getByRole("button", { name: "Valeurs" }).click();
  await expect(m.locator("canvas")).toBeVisible();

  const f = cadre(page, "Flux");
  await expect(f.locator("#attente")).toContainText("projet/temp");
  for (const v of [20, 21, 23, 22]) await outil("publier_evenement", { sujet: "projet/temp", donnees: { valeur: v }, portee: "projet" });
  await expect(f.locator("canvas")).toBeVisible();
  await cliquer(
    () => f.getByRole("button", { name: "Valeurs" }).click(),
    () => expect(f.locator("tbody tr")).toHaveCount(4, { timeout: 500 }),
  );

  const c = cadre(page, "Collé");
  await c.locator("textarea").fill("mois,ventes\njanvier,12\nfévrier,19\nmars,7\n");
  // La vue a suivi la carte « Flux » : le bouton est passé sous la barre latérale.
  await c.getByRole("button", { name: "Dessiner" }).press("Enter");
  await expect(c.locator("canvas")).toBeVisible();
  await photo(page, "graphique");
  await page.reload();
  await expect(cadre(page, "Collé").locator("canvas")).toBeVisible();
});

test("un diagramme : un exemple, une erreur expliquée, un fichier et un nœud choisi", async ({ page }) => {
  const { outil, ecrire } = await nouveauProjet(page, "Diagrammes");
  const libre = idDe(await outil("creer_carte", { modele: "diagramme", titre: "Libre", x: 0, y: 0 }));
  ecrire("docs/flux.mmd", "flowchart LR\n  capteur[Capteur] --> carte[Carte]\n");
  await outil("creer_carte", { modele: "diagramme", titre: "Fichier", x: 600, y: 0, parametres: { fichier: "docs/flux.mmd" } });
  await outil("creer_carte", {
    titre: "Choix", x: 0, y: 440, html: "<p id=p>rien</p>",
    js: 'binome.canal("projet/selection").surChangement((d) => { document.getElementById("p").textContent = d.ids.join("+") || "rien"; });',
    manifeste: { ecoute: ["projet/selection"] },
  });
  const d = cadre(page, "Libre");
  await cliquer(
    () => d.getByRole("button", { name: "Organigramme" }).click(),
    () => expect(d.locator("#dessin svg")).toBeVisible({ timeout: 2000 }),
  );
  await expect(d.locator("#dessin .node")).toHaveCount(4);
  const texte = d.getByLabel("Texte du diagramme (Mermaid)");
  await texte.fill("flowchart LR\n  a --> b\n  b --> [");
  await expect(d.getByRole("alert")).toContainText("Erreur à la ligne 3");
  // Le dernier bon dessin reste.
  await expect(d.locator("#dessin .node")).toHaveCount(4);
  await texte.fill("flowchart LR\n  a[Un] --> b[Deux]");
  await expect(d.locator("#dessin .node")).toHaveCount(2);
  await expect(d.getByRole("alert")).toBeHidden();
  await texte.blur();
  // L'agent le change : le dessin suit.
  await expect.poll(() => outil("lire_carte", { id: libre })).toContain("Deux");
  await outil("modifier_carte", { id: libre, etat: { source: "sequenceDiagram\n  A->>B: Bonjour" } });
  await expect(d.locator("#dessin")).toContainText("Bonjour");

  const f = cadre(page, "Fichier");
  await f.locator("#dessin .node", { hasText: "Capteur" }).click();
  await expect(cadre(page, "Choix").locator("#p")).toHaveText("Capteur+capteur");
  await expect(f.locator("#dessin .node.choisi")).toHaveText("Capteur");
  ecrire("docs/flux.mmd", "flowchart LR\n  capteur[Capteur] --> carte[Carte] --> ecran[Écran]\n");
  await expect(f.locator("#dessin .node")).toHaveCount(3);
  await photo(page, "diagramme");
  // Chaque exemple proposé se dessine.
  const vide = idDe(await outil("creer_carte", { modele: "diagramme", titre: "Exemples", x: 600, y: 440 }));
  const e = cadre(page, "Exemples");
  await expect(e.locator("#exemples button")).toHaveCount(7);
  for (const nom of await e.locator("#exemples button").allTextContents()) {
    await cliquer(
      () => e.getByRole("button", { name: nom, exact: true }).click({ timeout: 2000 }),
      () => expect(e.getByLabel("Texte du diagramme (Mermaid)")).toBeVisible({ timeout: 500 }),
    );
    await expect(e.locator("#dessin svg"), nom).toBeVisible();
    await expect(e.getByRole("alert"), nom).toBeHidden();
    // Le moteur a l'exemple : sinon l'effacement passerait avant lui, et il reviendrait.
    const [debut] = (await e.getByLabel("Texte du diagramme (Mermaid)").inputValue()).split("\n");
    await expect.poll(() => outil("lire_carte", { id: vide })).toContain(debut);
    await e.getByRole("button", { name: "Fermer le texte" }).click();
    await outil("modifier_carte", { id: vide, etat: { source: null } });
    await expect(e.locator("#exemples")).toBeVisible();
  }
});

const DXF = (l: number) =>
  ["0", "SECTION", "2", "HEADER", "9", "$INSUNITS", "70", "4", "0", "ENDSEC", "0", "SECTION", "2", "TABLES", "0", "TABLE", "2", "LAYER"]
    .concat(["0", "LAYER", "2", "CONTOUR", "70", "0", "62", "5", "0", "LAYER", "2", "TROUS", "70", "0", "62", "1", "0", "ENDTAB", "0", "ENDSEC"])
    .concat(["0", "SECTION", "2", "ENTITIES"])
    .concat(["0", "LWPOLYLINE", "8", "CONTOUR", "90", "4", "70", "1", "10", "0", "20", "0", "10", `${l}`, "20", "0", "10", `${l}`, "20", "50", "10", "0", "20", "50"])
    .concat(["0", "CIRCLE", "8", "TROUS", "10", "20", "20", "25", "40", "8"])
    .concat(["0", "ENDSEC", "0", "EOF", ""])
    .join("\n");

test("une vue 2D : un DXF mesuré, ses couches, une table qui reçoit les cotes, un SVG désarmé", async ({ page }) => {
  const { outil, ecrire } = await nouveauProjet(page, "Plans");
  ecrire("meca/plaque.dxf", DXF(100));
  ecrire(
    "meca/logo.svg",
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50" onload="document.title=\'pris\'"><script>document.title="pris"</script><g id="fond"><rect width="100" height="50" fill="none" stroke="black"/></g><g id="rond"><circle cx="50" cy="25" r="20"/></g></svg>',
  );
  await outil("creer_carte", { modele: "vue-2d", titre: "Plaque", x: 0, y: 0, parametres: { fichier: "meca/plaque.dxf", publie: "projet/cotes" } });
  await outil("creer_carte", { modele: "tableau", titre: "Cotes", x: 700, y: 0, parametres: { ecoute: "projet/cotes" } });
  await outil("creer_carte", { modele: "vue-2d", titre: "Logo", x: 0, y: 480, parametres: { fichier: "meca/logo.svg" } });
  const v = cadre(page, "Plaque");
  await expect(v.getByRole("img", { name: "Dessin meca/plaque.dxf" })).toBeVisible();
  await cliquer(
    () => v.getByRole("button", { name: "Mesurer" }).click(),
    () => expect(v.getByRole("button", { name: "Mesurer" })).toHaveAttribute("aria-pressed", "true", { timeout: 500 }),
  );
  // Deux coins, visés à quelques pixels près : l'accroche les trouve.
  const viser = (x: number, y: number) => viserDans(v, [100, 50], x + 0.5, 50 - y - 0.5);
  await viser(0, 0);
  await expect(v.locator("#consigne")).toHaveText("Clique le second point.");
  await viser(100, 0);
  await expect(v.locator("#mesures li b")).toHaveText("100 mm");
  await v.getByLabel("Nom de la mesure 1").fill("Longueur");
  await v.getByLabel("Nom de la mesure 1").press("Enter");
  await v.getByRole("button", { name: "Mesurer" }).click();
  // La table d'à côté reçoit la cote, et la suivante.
  const t = cadre(page, "Cotes");
  await expect(t.locator("tbody tr")).toHaveCount(1);
  await expect(t.locator("tbody")).toContainText("Longueur");
  await expect(t.locator("tbody")).toContainText("100");
  // Une couche s'éteint ; elle le reste quand le fichier change.
  await v.getByRole("checkbox", { name: "TROUS" }).uncheck();
  ecrire("meca/plaque.dxf", DXF(120));
  await v.getByRole("button", { name: "Tout voir" }).click();
  await expect(v.getByRole("checkbox", { name: "TROUS" })).not.toBeChecked();
  await photo(page, "vue-2d");
  await v.getByRole("button", { name: "Supprimer la mesure 1" }).click();
  await expect(v.locator("#sans-mesure")).toBeVisible();

  // Le SVG se voit, sans son script ni ses gestes.
  const l = cadre(page, "Logo");
  await expect(l.locator("#fond svg circle")).toBeVisible();
  await expect(l.locator("#fond script")).toHaveCount(0);
  expect(await l.locator("#fond svg").getAttribute("onload")).toBeNull();
});

test("une image sans échelle se règle d'après une longueur connue, et un fichier absent se choisit", async ({ page }) => {
  const { outil, ecrire } = await nouveauProjet(page, "Images");
  // Une image de 8 × 4 pixels, toute blanche.
  ecrire("photos/carte.png", Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAgAAAAECAIAAAA8r+mnAAAAEElEQVR4nGP4jwMwDHUJAAzHX6EHU7DWAAAAAElFTkSuQmCC", "base64"));
  await outil("creer_carte", { modele: "vue-2d", titre: "Photo", x: 0, y: 0 });
  const v = cadre(page, "Photo");
  await expect(v.getByText("Aucun dessin.")).toBeVisible();
  await cliquer(
    () => v.getByRole("button", { name: "Choisir un fichier" }).click({ timeout: 2000 }),
    () => expect(page.getByRole("dialog")).toBeVisible({ timeout: 1000 }),
  );
  const champ = page.getByRole("dialog").getByLabel("Fichier", { exact: true });
  await expect(champ).toHaveAttribute("placeholder", "Choisis ou tape un chemin");
  await expect(page.getByRole("dialog").locator('option[value="photos/carte.png"]')).toHaveCount(1);
  await champ.fill("photos/rien.png");
  await page.getByRole("dialog").getByRole("button", { name: "Appliquer" }).click();
  await expect(v.locator("#attente")).toContainText("rien.png");
  await champ.fill("photos/carte.png");
  await page.getByRole("dialog").getByRole("button", { name: "Appliquer" }).click();
  await cliquer(
    () => page.getByRole("dialog").getByTitle("Fermer").click({ timeout: 2000 }),
    () => expect(page.getByRole("dialog")).toHaveCount(0, { timeout: 1000 }),
  );
  await expect(v.locator("#fond img")).toBeVisible();

  await cliquer(
    () => v.getByRole("button", { name: "Régler l'échelle" }).click(),
    () => expect(v.locator("#consigne")).toContainText("Clique les deux bouts", { timeout: 500 }),
  );
  const viser = (x: number) => viserDans(v, [8, 4], x, 2);
  await viser(1);
  await viser(5);
  await v.getByLabel("Longueur réelle de ce trait").fill("40");
  await v.getByRole("button", { name: "Appliquer" }).click();
  await v.getByRole("button", { name: "Mesurer" }).click();
  await viser(2);
  await viser(7);
  await expect(v.locator("#mesures li b")).toHaveText("50 mm");
  await photo(page, "vue-2d-image");
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("les cartes tiennent dans l'écran, et vides elles disent quoi faire", async ({ page }) => {
    test.setTimeout(60_000);
    const { outil, ecrire } = await nouveauProjet(page, "Dessins étroits");
    ecrire("a.csv", "mois;ventes;achats\njanvier;12;8\nfévrier;19;11\nmars;7;9\n");
    ecrire("a.mmd", "flowchart TD\n  a[Mesurer] --> b{Bon ?}\n  b -- oui --> c[Garder]\n  b -- non --> a\n");
    ecrire("a.dxf", DXF(100));
    ecrire("a.stl", "solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 3 0 0\nvertex 0 2 1\nendloop\nendfacet\nendsolid a\n");
    ecrire("a.kicad_sch", readFileSync(join(import.meta.dirname, "exemples", "alim.kicad_sch")));
    const cas = [
      ["graphique", "a.csv", "#graphe canvas, canvas", "Dessiner"],
      ["diagramme", "a.mmd", "#dessin svg", "Organigramme"],
      ["vue-2d", "a.dxf", "#toile", "Choisir un fichier"],
      ["vue-3d", "a.stl", "#toile", "Choisir un fichier"],
      ["electronique", "a.kicad_sch", "#toile", "Choisir un fichier"],
    ];
    const ouverte = page.locator(".carte-ouverte");
    const c = page.frameLocator(".carte-ouverte iframe");
    const tient = async (nom: string) => {
      expect(await c.locator("body").evaluate(() => document.documentElement.scrollWidth - innerWidth), nom).toBe(0);
      await photo(page, `tel-${nom}`);
      await page.goBack();
      await expect(ouverte).toHaveCount(0);
    };
    for (const [modele, fichier, dessin, vide] of cas) {
      await outil("creer_carte", { modele, titre: `${modele} plein`, parametres: { fichier } });
      await outil("creer_carte", { modele, titre: `${modele} vide` });
      await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
      await page.locator(".liste-cartes li").getByRole("button", { name: new RegExp(`${modele} plein`) }).tap();
      await expect(c.locator(dessin).first()).toBeVisible();
      await tient(modele);
      await page.locator(".liste-cartes li").getByRole("button", { name: new RegExp(`${modele} vide`) }).tap();
      await expect(c.getByRole("button", { name: vide, exact: true })).toBeVisible();
      await tient(`${modele}-vide`);
    }
  });
});
