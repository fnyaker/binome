import { type FrameLocator, type Page, expect, test } from "@playwright/test";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// La carte Vue 3D (docs/modeles.md) : de vraies pièces, la mesure, la coupe,
// la sélection partagée, et ce que son ouvrier n'a pas le droit de faire.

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
/** Chromium donne à la page un clic trop proche de l'affichage du cadre. */
const cliquer = (clic: () => Promise<void>, vu: () => Promise<void>) =>
  expect(async () => {
    await clic();
    await vu();
  }).toPass();

const EXEMPLE = (nom: string) => readFileSync(join(import.meta.dirname, "exemples", nom));

/** Un tétraèdre de 30 × 20 × 10, en STL. */
const STL = (() => {
  const [o, x, y, z] = ["0 0 0", "30 0 0", "0 20 0", "0 0 10"];
  const faces = [[o, y, x], [o, x, z], [o, z, y], [x, y, z]];
  return `solid cale\n${faces.map((f) => `facet normal 0 0 0\nouter loop\n${f.map((p) => `vertex ${p}`).join("\n")}\nendloop\nendfacet`).join("\n")}\nendsolid cale\n`;
})();

test("un assemblage STEP : ses pièces, une mesure, une coupe, la pièce choisie partagée", async ({ page }) => {
  const { outil, ecrire } = await nouveauProjet(page, "Mécanique");
  ecrire("meca/boitier.step", EXEMPLE("boitier.step"));
  const id = idDe(await outil("creer_carte", { modele: "vue-3d", titre: "Boîtier", x: 0, y: 0, parametres: { fichier: "meca/boitier.step", publie: "projet/cotes" } }));
  await outil("creer_carte", { modele: "tableau", titre: "Cotes", x: 700, y: 0, parametres: { ecoute: "projet/cotes" } });
  await outil("creer_carte", {
    titre: "Choix", x: 0, y: 500, html: "<p id=p>rien</p><button id=b>Vis</button>",
    js: 'const c = binome.canal("projet/selection"); c.surChangement((d) => { document.getElementById("p").textContent = d.ids.join("+") || "rien"; }); document.getElementById("b").onclick = () => c.ecrire({ ids: ["Vis"], sorte: "piece" });',
    manifeste: { ecoute: ["projet/selection"], publie: ["projet/selection"] },
  });
  const v = cadre(page, "Boîtier");
  await expect(v.locator("#toile")).toHaveAttribute("aria-label", "Pièce meca/boitier.step", { timeout: 20_000 });
  const panneau = v.getByRole("button", { name: "Pièces et mesures" });
  await cliquer(
    () => panneau.click(),
    () => expect(v.locator("#cote")).toBeVisible({ timeout: 500 }),
  );
  await expect(v.locator("#pieces li")).toHaveText(["Boitier", "Fond", "Couvercle", "Vis", "Vis"]);
  await expect(v.locator("#fiche")).toContainText("Encombrement : 60 × 40 × 18 mm");

  // De dessus, un clic au milieu d'un bord du couvercle le choisit.
  await v.getByLabel("Regarder depuis").selectOption("dessus");
  const vue = v.locator("#vue");
  const milieu = async () => {
    const b = (await vue.boundingBox())!;
    const zoom = page.locator('.element.carte iframe[title="Boîtier"]');
    const { width } = (await zoom.boundingBox())!;
    const reel = await vue.evaluate((e) => [e.clientWidth, e.clientHeight, innerWidth]);
    return { x: reel[0] / 2, y: reel[1] / 2, l: reel[0], h: reel[1], k: width / reel[2], b };
  };
  /** Le point (x, y) du dessus de la pièce, en mm depuis son centre. */
  const dessus = async (x: number, y: number) => {
    const m = await milieu();
    const angle = Math.min((35 * Math.PI) / 360, Math.atan(Math.tan((35 * Math.PI) / 360) * (m.l / m.h)));
    const distance = Math.hypot(60, 40, 18) / 2 / Math.sin(angle);
    // Le couvercle est à z = 16 ; le centre de la boîte, à z = 9.
    const mm = m.h / 2 / Math.tan((35 * Math.PI) / 360) / (distance - 7);
    return { x: m.x + x * mm, y: m.y - y * mm };
  };
  await vue.click({ position: await dessus(0, 15) });
  const choix = cadre(page, "Choix");
  await expect(choix.locator("#p")).toHaveText("Couvercle");
  await expect(v.locator("#pieces button[aria-pressed=true]")).toHaveText("Couvercle");
  // Choisie ailleurs, elle s'éclaire ici.
  await choix.getByRole("button", { name: "Vis" }).click();
  await expect(v.locator("#pieces button[aria-pressed=true]")).toHaveText(["Vis", "Vis"]);

  // Deux coins du couvercle : la cote est juste, et part sur le bus.
  await v.getByRole("button", { name: "Mesurer", exact: true }).click();
  await vue.click({ position: await dessus(-29.6, -19.6) });
  await expect(v.locator("#consigne")).toHaveText("Clique le second point.");
  await vue.click({ position: await dessus(29.6, -19.6) });
  await expect(v.locator("#mesures b")).toHaveText("60 mm");
  await v.getByLabel("Nom de la mesure 1").fill("Longueur");
  await v.getByLabel("Nom de la mesure 1").blur();
  await expect(cadre(page, "Cotes").locator("tbody")).toContainText("Longueur");
  await page.keyboard.press("Escape");

  await v.getByLabel("Regarder depuis").selectOption("iso");
  await v.getByRole("button", { name: "Couper" }).click();
  await v.getByLabel("Endroit de la coupe").fill("60");
  await photo(page, "vue-3d");
  // Coupée au ras du fond, le couvercle ne se clique plus : on voit à travers.
  await v.getByLabel("Couper le long de").selectOption("z");
  await v.getByLabel("Endroit de la coupe").fill("50");
  await v.getByLabel("Regarder depuis").selectOption("dessus");
  await vue.click({ position: await dessus(0, 15) });
  await expect(choix.locator("#p")).toHaveText("Fond");

  // Le fichier change : la carte suit, et ce qu'on cachait le reste.
  await v.getByLabel("Montrer Couvercle").uncheck();
  ecrire("meca/boitier.step", EXEMPLE("boitier.step").toString().replaceAll("'Fond'", "'Bac'"));
  await expect(v.locator("#pieces li").nth(1)).toHaveText("Bac");
  await expect(v.getByLabel("Montrer Couvercle")).not.toBeChecked();
  // Un fichier cassé se dit.
  ecrire("meca/boitier.step", "ISO-10303-21;\n");
  await expect(v.locator("#attente")).toContainText("OpenCascade n'a pas su lire ce fichier.");
  expect(await outil("lire_carte", { id })).toContain("Longueur");
});

test("un STL déposé dit son unité au choix ; une carte vide mène à ses réglages", async ({ page }) => {
  const { outil, ecrire } = await nouveauProjet(page, "Pièces");
  ecrire("cale.stl", STL);
  await outil("creer_carte", { modele: "vue-3d", titre: "Cale", x: 0, y: 0, parametres: { fichier: "cale.stl" } });
  await outil("creer_carte", { modele: "vue-3d", titre: "Vide", x: 700, y: 0 });
  const v = cadre(page, "Cale");
  await cliquer(
    () => v.getByRole("button", { name: "Pièces et mesures" }).click(),
    () => expect(v.locator("#cote")).toBeVisible({ timeout: 500 }),
  );
  await expect(v.locator("#fiche")).toContainText("30 × 20 × 10 mm");
  await v.getByLabel("Unité du fichier").selectOption("cm");
  await expect(v.locator("#fiche")).toContainText("30 × 20 × 10 cm");
  // Au clavier : la vue tourne, elle n'est plus « Face ».
  await v.getByLabel("Regarder depuis").selectOption("face");
  await v.locator("#vue").press("ArrowRight");
  await expect(v.getByLabel("Regarder depuis")).toHaveValue("");
  const vide = cadre(page, "Vide");
  await expect(vide.locator("#attente")).toContainText("Aucune pièce.");
  await photo(page, "vue-3d-stl");
  // La vue glisse d'abord jusqu'à la carte : le cadre vient de bouger.
  await cliquer(
    () => vide.getByRole("button", { name: "Choisir un fichier" }).click(),
    () => expect(page.getByRole("dialog").getByLabel("Fichier", { exact: true })).toBeVisible({ timeout: 2000 }),
  );
});

test("l'ouvrier d'une carte ne sort pas ; sans occt, elle n'en a pas", async ({ page }) => {
  const { outil } = await nouveauProjet(page, "Ouvriers");
  const js = `const dire = (t) => { document.getElementById("p").textContent = t; };
    try {
      const o = new Worker(URL.createObjectURL(new Blob(['fetch("' + location.origin.replace(/:\\d+$/, ":" + (location.port - 1)) + '/api/settings", { mode: "no-cors" }).then(() => postMessage("sorti"), () => postMessage("refusé"))'])));
      o.onmessage = (e) => dire(e.data);
      o.onerror = () => dire("interdit");
    } catch { dire("interdit"); }`;
  await outil("creer_carte", { titre: "Avec", x: 0, y: 0, html: "<p id=p></p>", js, manifeste: { bibliotheques: ["occt"] } });
  await outil("creer_carte", { titre: "Sans", x: 400, y: 0, html: "<p id=p></p>", js, manifeste: { bibliotheques: ["trois"] } });
  await expect(cadre(page, "Avec").locator("#p")).toHaveText("refusé");
  await expect(cadre(page, "Sans").locator("#p")).toHaveText("interdit");
});
