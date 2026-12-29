import { type Browser, type Locator, type Page, expect, test } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// La carte Croquis (docs/reperes.md § 6) sur le vrai moteur : dessiner à la
// main, au clavier, au doigt et à deux, et l'envoyer à un agent. Assistant (faux
// harness `opencode`) ne lit pas les images ; Œil (`qwen`) les lit.

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);

/** Un projet neuf et sa carte Croquis, ouverts dans la page. */
async function croquis(page: Page, nom: string, plus: { fond?: string; carte?: string } = {}) {
  const p = await (await page.request.post("/api/projects", { headers: entetes, data: { name: nom } })).json();
  const agents = [
    ["Assistant", "opencode"],
    ["Œil", "qwen-code"],
  ].map(([name, harness], i) => ({ id: `a${i}`, name, harness, model: null, effort: null }));
  const r = await page.request.put(`/api/projects/${p.id}/settings`, { headers: entetes, data: { agents } });
  expect(r.ok()).toBe(true);
  if (plus.fond) {
    const travail = join(DATA, p.id, "espace-agents");
    mkdirSync(travail, { recursive: true });
    writeFileSync(join(travail, plus.fond), PNG);
  }
  const data = { canevas: "root", x: 0, y: 0, titre: "Plan", parametres: plus.fond ? { fond: plus.fond } : {} };
  const pose = await page.request.post(`/api/projects/${p.id}/modeles/livre/croquis/poser`, { headers: entetes, data });
  expect(pose.ok(), await pose.text()).toBe(true);
  const id = (await pose.json()).elements[0] as string;
  await page.goto("/#token=e2e");
  await page.getByText(nom, { exact: true }).first().click();
  await expect(page.locator(".status.online")).toBeAttached();
  return { projet: p.id as string, id, c: page.locator(`[data-id="${id}"]`) };
}

const formes = (c: Locator) => c.locator(".croquis-papier svg > :is(path[d^=M], text)");
const outil = (c: Locator, nom: string) => c.getByRole("button", { name: nom, exact: true });
/** Un point de la feuille, sur l'écran. */
async function sur(c: Locator, x: number, y: number): Promise<[number, number]> {
  const b = (await c.locator(".croquis-papier").boundingBox())!;
  return [b.x + (x / 1200) * b.width, b.y + (y / 800) * b.height];
}
async function tirer(page: Page, c: Locator, ...points: [number, number][]) {
  const [depart, ...suite] = await Promise.all(points.map(([x, y]) => sur(c, x, y)));
  await page.mouse.move(...depart);
  await page.mouse.down();
  for (const p of suite) await page.mouse.move(...p, { steps: 6 });
  await page.mouse.up();
}
/** Ce que le moteur dit de la feuille. */
const mots = async (page: Page, projet: string, id: string) =>
  (await (await page.request.get(`/api/projects/${projet}/cartes/${id}/croquis`, { headers: entetes })).json()).texte as string;

test("se dessine à la main, s'annule trait par trait et reste", async ({ page }) => {
  const { projet, id, c } = await croquis(page, "Croquis main");
  await expect(outil(c, "Stylo")).toHaveAttribute("aria-pressed", "true");
  await tirer(page, c, [100, 100], [300, 300], [500, 100]);
  await expect(formes(c)).toHaveCount(1);
  await outil(c, "Rouge").click();
  await outil(c, "Épais").click();
  await outil(c, "Rectangle").click();
  await tirer(page, c, [900, 500], [600, 300]);
  await outil(c, "Flèche").click();
  await tirer(page, c, [100, 700], [500, 500]);
  await expect(formes(c)).toHaveCount(3);
  await expect.poll(() => mots(page, projet, id)).toMatch(/tracé libre.*\n- rectangle de \((599|600|601), (299|300|301)\) à .*rouge, épais.*\n- flèche de \((99|100|101), /);

  // Un texte s'écrit tel quel : il ne devient jamais une page.
  await outil(c, "Texte").click();
  await page.mouse.click(...(await sur(c, 200, 600)));
  await page.keyboard.type("<b>Quai</b>");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("nord");
  await page.keyboard.press("Enter");
  await expect(c.locator("text.croquis-texte tspan")).toHaveText(["<b>Quai</b>", "nord"]);

  await outil(c, "Annuler").click();
  await expect(formes(c)).toHaveCount(3);
  await outil(c, "Annuler").click();
  await expect(formes(c)).toHaveCount(2);
  await outil(c, "Rétablir").click();
  await expect(formes(c)).toHaveCount(3);

  // La gomme prend les traits qu'elle touche, et en une étape.
  await outil(c, "Gomme").click();
  await tirer(page, c, [600, 60], [600, 760]);
  await expect(formes(c)).toHaveCount(2);
  await tirer(page, c, [50, 200], [350, 200], [350, 780], [250, 550]);
  await expect(formes(c)).toHaveCount(0);
  await page.keyboard.press("Control+z");
  await expect(formes(c)).toHaveCount(2);

  // Choisir, déplacer, tirer le bout, recolorer.
  await outil(c, "Choisir").click();
  await tirer(page, c, [300, 600], [400, 600]);
  await expect.poll(() => mots(page, projet, id)).toMatch(/flèche de \((199|200|201), /);
  const bout = (await c.locator(".croquis-coin").boundingBox())!;
  await page.mouse.move(bout.x + bout.width / 2, bout.y + bout.height / 2);
  await page.mouse.down();
  await page.mouse.move(...(await sur(c, 1000, 700)), { steps: 5 });
  await page.mouse.up();
  await outil(c, "Vert").click();
  await expect.poll(() => mots(page, projet, id)).toMatch(/flèche de \((199|200|201), .* vers \((99\d|100\d), (69\d|70\d)\), vert/);
  await page.reload();
  await expect(formes(c)).toHaveCount(2);

  // Tout effacer se reprend.
  await outil(c, "Options du croquis").click();
  await c.getByRole("button", { name: "Tout effacer" }).click();
  await expect(formes(c)).toHaveCount(0);
  await c.locator(".code-avis").getByRole("button", { name: "Annuler" }).click();
  await expect(formes(c)).toHaveCount(2);
});

test("se fait entièrement au clavier", async ({ page }) => {
  const { projet, id, c } = await croquis(page, "Croquis clavier");
  // Une barre : un seul arrêt de Tab, puis les flèches.
  await outil(c, "Stylo").focus();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(outil(c, "Flèche")).toBeFocused();
  await page.keyboard.press("Enter");
  const feuille = c.getByRole("application", { name: "Feuille du croquis Plan" });
  await feuille.focus();
  await page.keyboard.press("Enter");
  await expect(c.locator(".croquis-annonce")).toHaveText("Posé. Flèche, au milieu");
  await expect.poll(() => mots(page, projet, id)).toContain("flèche de (520, 400) vers (680, 400)");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Shift+ArrowRight");
  await expect.poll(() => mots(page, projet, id)).toContain("flèche de (520, 410) vers (690, 410)");
  await page.keyboard.press("t");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Enter");
  await expect(c.getByLabel("Texte sur la feuille")).toBeFocused();
  await page.keyboard.type("Entrée");
  await page.keyboard.press("Enter");
  await expect(c.locator("text.croquis-texte")).toHaveText("Entrée");
  await page.keyboard.press("n");
  await expect(c.locator(".croquis-annonce")).toHaveText("Flèche, au milieu");
  await page.keyboard.press("Delete");
  await expect(formes(c)).toHaveCount(1);
  // La carte, elle, est toujours là.
  await expect(c).toBeVisible();
  await page.keyboard.press("Control+z");
  await expect(formes(c)).toHaveCount(2);
});

async function second(browser: Browser, chemin: string) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 720 }, colorScheme: test.info().project.use.colorScheme });
  const page = await ctx.newPage();
  await page.goto("/#token=e2e");
  await page.locator(".me input").fill("Seconde");
  await page.locator(".me input").press("Tab");
  await page.goto(chemin);
  await expect(page.locator(".status.online")).toBeAttached();
  return page;
}

test("se dessine à deux onglets, et s'envoie à un agent", async ({ page, browser }) => {
  const { projet, id, c } = await croquis(page, "Croquis à deux");
  const autre = await second(browser, `/${new URL(page.url()).search}`);
  const d = autre.locator(`[data-id="${id}"]`);
  await expect(d.locator(".croquis-papier")).toBeVisible();
  // En même temps : rien ne se perd.
  await Promise.all([tirer(page, c, [100, 100], [500, 200]), tirer(autre, d, [100, 600], [500, 700])]);
  for (const x of [c, d]) await expect(formes(x)).toHaveCount(2);
  // Chacun n'annule que les siens.
  await outil(d, "Annuler").click();
  await expect(formes(c)).toHaveCount(1);
  await outil(c, "Texte").click();
  await page.mouse.click(...(await sur(c, 300, 400)));
  await page.keyboard.type("Quai nord");
  await page.keyboard.press("Enter");
  await expect(d.locator("text.croquis-texte")).toHaveText("Quai nord");

  // À qui ne lit pas les images : les formes en mots.
  const images = page.locator('[aria-label="Images jointes"] img');
  await page.locator('textarea[aria-label="Message"]').fill("Bonjour @Assistant @Œil");
  await page.getByRole("button", { name: "Envoyer", exact: true }).click();
  const envoyer = c.getByRole("button", { name: "Envoyer à l'agent" });
  await envoyer.click();
  const envoi = c.getByRole("form", { name: "Envoyer le croquis" });
  await expect(envoi).toContainText("Assistant ne lit pas les images");
  await envoi.getByLabel("Ton message").fill("Où est le quai ?");
  await envoi.getByRole("button", { name: "Envoyer à Assistant" }).click();
  await expect(c.getByText("Envoyé à Assistant, dans le fil.")).toBeVisible();
  await expect(envoi).toHaveCount(0);
  const joint = page.locator(".context-chip", { hasText: "Croquis « Plan »" });
  await expect(joint).toHaveCount(1);
  await expect(images).toHaveCount(0);

  // À qui les lit : l'image aussi, aux couleurs de la feuille.
  await envoyer.click();
  await envoi.getByLabel("À qui").selectOption({ label: "Œil" });
  await expect(envoi).toContainText("L'image du croquis");
  await envoi.getByRole("button", { name: "Envoyer à Œil" }).click();
  await expect(joint).toHaveCount(2);
  await expect(images).toHaveCount(1);
  await expect.poll(() => images.evaluate((i: HTMLImageElement) => [i.naturalWidth, i.naturalHeight])).toEqual([1500, 1000]);

  // L'agent dessine à son tour ; ce qu'il écrit n'est que du texte.
  const traits = [
    { forme: "ellipse", x: 600, y: 300, largeur: 200, hauteur: 100, couleur: "bleu" },
    { forme: "texte", x: 640, y: 330, texte: "<img src=x onerror=alert(1)>" },
  ];
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json dessiner_croquis ${JSON.stringify({ carte: id, traits })}`);
  await page.getByRole("button", { name: "Envoyer", exact: true }).click();
  // Il finit d'abord ses échanges avec Œil, qui se répondent depuis le premier message.
  for (const x of [c, d]) await expect(formes(x)).toHaveCount(4, { timeout: 30_000 });
  await expect(c.locator(".croquis-papier img")).toHaveCount(0);
  await expect.poll(() => mots(page, projet, id)).toContain("texte « Quai nord »");
  await autre.context().close();
});

test("se dessine sur une image du projet", async ({ page }) => {
  const { c } = await croquis(page, "Croquis fond", { fond: "plan.png" });
  const fond = c.locator(".croquis-papier img");
  await expect(fond).toBeVisible();
  expect(await fond.evaluate((i: HTMLImageElement) => i.decode().then(() => i.naturalWidth))).toBe(1);
  await tirer(page, c, [100, 100], [500, 200]);
  await expect(formes(c)).toHaveCount(1);
  // L'encre se lit sur l'image, dans les deux thèmes : elle est celle du papier.
  expect(await c.locator(".croquis-papier").evaluate((e) => getComputedStyle(e).colorScheme)).toContain("light");
  await outil(c, "Options du croquis").click();
  await c.getByRole("button", { name: "Image de fond…" }).click();
  await expect(page.getByRole("dialog")).toContainText("Image de fond");
});

test("le stylet appuie plus ou moins, et un projet en lecture seule se regarde seulement", async ({ page }) => {
  const { c } = await croquis(page, "Croquis stylet");
  const cdp = await page.context().newCDPSession(page);
  for (let i = 0; i <= 10; i++) {
    const [x, y] = await sur(c, 200 + 60 * i, 300);
    const type = i === 0 ? "mousePressed" : i < 10 ? "mouseMoved" : "mouseReleased";
    await cdp.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: i < 10 ? 1 : 0, clickCount: 1, pointerType: "pen", force: i / 10 });
  }
  await expect(formes(c)).toHaveCount(1);
  // Un ruban qui s'élargit, rempli : pas une ligne d'une seule épaisseur.
  await expect(formes(c)).toHaveAttribute("stroke", "none");
  await expect(formes(c)).toHaveAttribute("fill", /croquis-encre/);

  // Un projet d'un Binome plus récent : le moteur l'annonce à l'ouverture.
  await page.routeWebSocket(/\/ws/, (ws) => {
    const moteur = ws.connectToServer();
    moteur.onMessage((m) => ws.send(typeof m === "string" ? m.replace('"type":"welcome"', '"type":"welcome","readOnly":true') : m));
  });
  await page.reload();
  await expect(formes(c)).toHaveCount(1);
  await expect(outil(c, "Stylo")).toHaveCount(0);
  await tirer(page, c, [100, 600], [500, 700]);
  await c.locator(".croquis-scene").press("n");
  await expect(c.locator(".croquis-annonce")).toHaveText("Trait, au milieu");
  await page.keyboard.press("Delete");
  await expect(formes(c)).toHaveCount(1);
});

/** Des doigts pour de vrai (le navigateur en fait des évènements de pointeur). */
async function doigts(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  const envoyer = (type: "touchStart" | "touchMove" | "touchEnd", points: [number, number][]) =>
    cdp.send("Input.dispatchTouchEvent", { type, touchPoints: points.map(([x, y], id) => ({ x, y, id })) });
  return async (de: [number, number][], a: [number, number][]) => {
    await envoyer("touchStart", de);
    for (let i = 1; i <= 8; i++)
      await envoyer("touchMove", de.map(([x, y], n) => [x + ((a[n][0] - x) * i) / 8, y + ((a[n][1] - y) * i) / 8]));
    await envoyer("touchEnd", []);
  };
}

test.describe("au doigt", () => {
  test.use({ hasTouch: true });
  test("le doigt dessine sans déplacer le canevas, deux doigts zooment la feuille", async ({ page }) => {
    const { c } = await croquis(page, "Croquis doigt");
    const glisser = await doigts(page);
    // Choisie, la carte se dessine sans s'agrandir.
    const tete = (await c.locator(".handle").boundingBox())!;
    await page.touchscreen.tap(tete.x + 60, tete.y + 12);
    await expect(c).toHaveClass(/selected/);
    const avant = await c.boundingBox();
    await glisser([await sur(c, 100, 100)], [await sur(c, 700, 500)]);
    await expect(formes(c)).toHaveCount(1);
    await glisser([await sur(c, 500, 400), await sur(c, 700, 400)], [await sur(c, 300, 400), await sur(c, 900, 400)]);
    // Le premier doigt n'a pas laissé de trait.
    await expect(formes(c)).toHaveCount(1);
    expect(await c.boundingBox()).toEqual(avant);
    await expect.poll(async () => (await c.locator(".croquis-papier").boundingBox())!.width).toBeGreaterThan(avant!.width * 1.5);
  });
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test("se dessine au doigt, en plein écran", async ({ page }) => {
    const { id } = await croquis(page, "Croquis téléphone");
    await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
    await page.getByRole("button", { name: /Plan/ }).first().tap();
    const c = page.locator(".carte-ouverte");
    await expect(c.locator(".croquis-papier")).toBeVisible();
    const glisser = await doigts(page);
    await glisser([await sur(c, 100, 100)], [await sur(c, 1100, 700)]);
    await expect(formes(c)).toHaveCount(1);
    for (const nom of ["Choisir", "Gomme", "Rouge", "Épais", "Annuler"]) {
      const b = (await outil(c, nom).boundingBox())!;
      expect(Math.min(b.width, b.height), nom).toBeGreaterThanOrEqual(44);
    }
    await outil(c, "Texte").tap();
    await page.touchscreen.tap(...(await sur(c, 300, 200)));
    await expect(c.getByLabel("Texte sur la feuille")).toBeFocused();
    await page.keyboard.type("Ici");
    await page.keyboard.press("Enter");
    await expect(c.locator("text.croquis-texte")).toHaveText("Ici");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
    expect(id).toBeTruthy();
  });
});
