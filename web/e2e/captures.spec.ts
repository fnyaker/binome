import { type Page, expect, test } from "@playwright/test";
import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";

// Images jointes et captures d'écran (docs/captures.md) : coller, choisir,
// retoucher sans que l'original parte, partager l'écran, agents qui lisent les
// images (faux harness `qwen`) ou non (`opencode`), `binome capture`.

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);
const champ = (p: Page) => p.locator('textarea[aria-label="Message"]');
const jointes = (p: Page) => p.locator(".images-jointes li");
const envoyer = (p: Page) => p.getByRole("button", { name: "Envoyer", exact: true });

async function regler(page: Page, patch: Record<string, unknown>) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const res = await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, ...patch } });
  expect(res.ok()).toBeTruthy();
}

/** Un projet neuf avec deux agents : Assistant, qui ne lit pas les images,
 * puis Œil, qui les lit. Rend son id. */
async function projet(page: Page, nom: string, agents = ["opencode", "qwen-code"]): Promise<string> {
  await regler(page, { defaultHarness: "opencode" });
  const p = await (await page.request.post("/api/projects", { headers: entetes, data: { name: nom } })).json();
  const noms = { opencode: "Assistant", "qwen-code": "Œil" } as Record<string, string>;
  const liste = agents.map((harness, i) => ({ id: `a${i}`, name: noms[harness], harness, model: null, effort: null }));
  const r = await page.request.put(`/api/projects/${p.id}/settings`, { headers: entetes, data: { agents: liste } });
  expect(r.ok()).toBeTruthy();
  await page.goto("/#token=e2e");
  await page.getByText(nom, { exact: true }).first().click();
  await expect(page.locator(".status.online")).toBeVisible();
  return p.id;
}

/** Colle dans le champ une image 200 × 100 : gauche unie, droite rayée d'un
 * pixel sur deux (le « secret » à flouter). */
const collerSecret = (page: Page) =>
  page.evaluate(async () => {
    const c = document.createElement("canvas");
    c.width = 200;
    c.height = 100;
    const ctx = c.getContext("2d")!;
    ctx.fillStyle = "#204060";
    ctx.fillRect(0, 0, 200, 100);
    ctx.fillStyle = "#ffffff";
    for (let x = 100; x < 200; x += 2) ctx.fillRect(x, 0, 1, 100);
    const blob = await new Promise<Blob>((ok) => c.toBlob((b) => ok(b!)));
    const d = new DataTransfer();
    d.items.add(new File([blob], "secret.png", { type: "image/png" }));
    document
      .querySelector('textarea[aria-label="Message"]')!
      .dispatchEvent(new ClipboardEvent("paste", { clipboardData: d, bubbles: true, cancelable: true }));
  });

/** Taille et couleurs distinctes d'une image servie par le moteur. */
const decrire = (page: Page, adresse: string) =>
  page.evaluate(async (a) => {
    const blob = await (await fetch(a, { headers: { "x-binome-token": "e2e" } })).blob();
    const b = await createImageBitmap(blob);
    const c = new OffscreenCanvas(b.width, b.height).getContext("2d")!;
    c.drawImage(b, 0, 0);
    const couleurs = (x: number, w: number) => {
      const p = c.getImageData(x, 0, w, b.height).data;
      const vues = new Set<string>();
      for (let i = 0; i < p.length; i += 4) vues.add([p[i], p[i + 1], p[i + 2]].join());
      return [...vues];
    };
    return { w: b.width, h: b.height, gauche: couleurs(0, 10), droite: couleurs(b.width - 40, 40) };
  }, adresse);

test("une image collée se retouche : l'original d'une zone floutée ne part jamais", async ({ page }) => {
  const id = await projet(page, "Captures floues", ["qwen-code"]);
  const envois: Buffer[] = [];
  page.on("request", (r) => {
    if (r.method() === "POST" && r.url().includes("/images?")) envois.push(r.postDataBuffer()!);
  });
  await champ(page).focus();
  await collerSecret(page);
  await expect(jointes(page)).toHaveCount(1);
  await expect(champ(page)).toHaveValue("");
  await page.getByRole("button", { name: "Retoucher secret.png" }).click();
  const editeur = page.getByRole("dialog", { name: "Retoucher secret.png" });
  const toile = editeur.locator("canvas");
  await expect(editeur.getByRole("button", { name: "Joindre" })).toBeEnabled();
  const glisser = async (x0: number, y0: number, x1: number, y1: number) => {
    const b = (await toile.boundingBox())!;
    await page.mouse.move(b.x + x0 * b.width, b.y + y0 * b.height);
    await page.mouse.down();
    await page.mouse.move(b.x + ((x0 + x1) / 2) * b.width, b.y + ((y0 + y1) / 2) * b.height);
    await page.mouse.move(b.x + x1 * b.width, b.y + y1 * b.height);
    await page.mouse.up();
  };
  // Floute la moitié droite, dessine, annule le dessin, puis recadre en hauteur.
  await editeur.getByRole("radio", { name: "Flouter" }).click();
  await glisser(0.48, 0.0, 0.999, 0.999);
  await editeur.getByRole("radio", { name: "Dessiner" }).click();
  await glisser(0.01, 0.1, 0.04, 0.9);
  // Le trait se voit : la couleur « danger » du thème, pas du noir.
  const trait = await toile.evaluate((c: HTMLCanvasElement) => {
    const p = c.getContext("2d")!.getImageData(0, 0, Math.round(c.width * 0.1), c.height).data;
    let rouges = 0;
    for (let i = 0; i < p.length; i += 4) if (p[i] > 120 && p[i] > p[i + 1] * 1.3 && p[i] > p[i + 2] * 1.3) rouges += 1;
    return rouges;
  });
  expect(trait).toBeGreaterThan(20);
  await editeur.getByRole("button", { name: "Annuler le geste" }).click();
  await editeur.getByRole("radio", { name: "Recadrer" }).click();
  await glisser(0.0, 0.0, 0.999, 0.5);
  await editeur.getByRole("button", { name: "Joindre" }).click();
  await expect(editeur).toBeHidden();
  // Rien n'est encore parti.
  expect(envois).toHaveLength(0);

  await champ(page).fill("@Œil regarde");
  await envoyer(page).click();
  const reponse = page.locator('article[data-author-kind="agent"]');
  await expect(reponse).toContainText("Images : image/png");
  await expect(jointes(page)).toHaveCount(0);
  // Une seule image a quitté la page : la retouchée.
  expect(envois).toHaveLength(1);
  const [fichier] = readdirSync(join(DATA, id, "images"));
  const image = await decrire(page, `/api/projects/${id}/images/${fichier}`);
  expect(image.w).toBe(200);
  expect(Math.abs(image.h - 50)).toBeLessThanOrEqual(1);
  expect(image.gauche).toEqual(["32,64,96"]);
  // Les rayures ont disparu : quelques pavés unis, sans blanc.
  expect(image.droite.length).toBeLessThanOrEqual(3);
  expect(image.droite).not.toContain("255,255,255");

  // Dans le fil : une vignette, qui s'agrandit et se pose dans le canevas.
  const vignette = page.getByRole("button", { name: "Agrandir secret.png" });
  await expect(vignette.locator("img")).toHaveJSProperty("complete", true);
  await vignette.click();
  const grande = page.getByRole("dialog", { name: "secret.png" });
  await grande.getByRole("button", { name: "Poser dans le canevas" }).click();
  await expect(grande.getByRole("status")).toContainText("deposes/secret.png");
  await page.keyboard.press("Escape");
  await expect(page.locator(".element.carte .carte-titre")).toHaveValue("secret.png");
  expect(existsSync(join(DATA, id, "espace-agents", "deposes", "secret.png"))).toBe(true);
  // Relue après rechargement ; sans jeton, rien.
  await page.reload();
  await expect(page.getByRole("button", { name: "Agrandir secret.png" })).toBeVisible();
  expect((await page.request.get(`/api/projects/${id}/images/${fichier}`)).status()).toBe(401);
});

test("un agent qui ne lit pas les images : dit avant l'envoi, un autre est proposé", async ({ page }) => {
  await projet(page, "Captures sans vision");
  await page.getByLabel("Image à joindre").setInputFiles([
    { name: "a.png", mimeType: "image/png", buffer: PNG },
    { name: "plan.svg", mimeType: "image/svg+xml", buffer: Buffer.from("<svg/>") },
  ]);
  await expect(jointes(page)).toHaveCount(1);
  // Ce qui n'est pas une image se copie dans le dossier de travail.
  await expect(champ(page)).toHaveValue("`deposes/plan.svg`");
  await expect(page.locator(".chat-input")).toContainText("Copié dans le dossier de travail");
  const avertissement = page.locator(".images-avertissement");
  await expect(avertissement).toContainText("Assistant ne lit pas les images");
  await champ(page).fill("que vois-tu ?");
  await expect(envoyer(page)).toBeDisabled();
  await champ(page).press("Enter");
  await expect(page.locator("article.chat-message")).toHaveCount(0);

  await avertissement.getByRole("button", { name: "Envoyer à Œil" }).click();
  await expect(page.locator('article[data-author-kind="human"]')).toContainText("@Œil que vois-tu ?");
  await expect(page.locator('article[data-author-kind="agent"]')).toContainText("Images : image/png");
  await expect(avertissement).toBeHidden();

  // Quand même : le texte part, et le fil dit que l'image n'a pas été transmise.
  await page.getByLabel("Image à joindre").setInputFiles({ name: "b.png", mimeType: "image/png", buffer: PNG });
  await page.getByRole("button", { name: "Envoyer quand même" }).click();
  await expect(page.locator('article[data-author-kind="system"]')).toContainText("b.png");
  await expect(page.getByRole("button", { name: "Agrandir b.png" })).toBeVisible();

  // Une commande n'emporte pas l'image : elle reste jointe.
  await page.getByLabel("Image à joindre").setInputFiles({ name: "c.png", mimeType: "image/png", buffer: PNG });
  await champ(page).fill("/contexte ");
  await expect(avertissement).toBeHidden();
  await envoyer(page).click();
  await expect(champ(page)).toHaveValue("");
  await expect(jointes(page)).toHaveCount(1);
  await page.getByRole("button", { name: "Retirer c.png" }).click();
  await expect(jointes(page)).toHaveCount(0);
});

test("l'écran partagé se capture au bouton et au raccourci, en clip, avec un témoin", async ({ page }) => {
  await regler(page, { captureShortcut: "Ctrl+Alt+C", clipSeconds: 2, clipFrames: 3 });
  await projet(page, "Captures d'écran", ["qwen-code"]);
  const temoin = page.locator(".partage");
  await expect(temoin).toHaveCount(0);
  // Le raccourci sans partage le demande, sans rien capturer.
  await page.keyboard.press("Control+Alt+c");
  await expect(temoin).toContainText("Écran partagé");
  await expect(jointes(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Partager l'écran" })).toHaveCount(0);

  await temoin.getByRole("button", { name: "Capturer" }).click();
  await expect(jointes(page)).toHaveCount(1);
  await page.keyboard.press("Control+Alt+c");
  await expect(jointes(page)).toHaveCount(2);

  // Le témoin reste, conversation repliée.
  await page.getByRole("button", { name: "Replier la conversation" }).click();
  await expect(temoin).toBeVisible();
  await page.getByRole("button", { name: "Ouvrir la conversation" }).click();
  await expect(jointes(page)).toHaveCount(2);
  for (const nom of ["Retirer capture.png", "Retirer capture.png"]) await page.getByRole("button", { name: nom }).first().click();
  await expect(jointes(page)).toHaveCount(0);

  // Un clip où l'écran change sans cesse : trois images au plus, et plus d'une.
  await page.evaluate(() => {
    const d = document.createElement("div");
    d.id = "clignote";
    d.style.cssText = "position:fixed;inset:0 50% 0 0;z-index:99999;pointer-events:none";
    document.body.append(d);
    let n = 0;
    setInterval(() => (d.style.background = n++ % 2 ? "#000000" : "#ffffff"), 300);
  });
  await temoin.getByRole("button", { name: "Clip" }).click();
  await expect(temoin).toContainText("Clip en cours…");
  await expect(temoin).toContainText("Écran partagé", { timeout: 10_000 });
  await expect(jointes(page)).toHaveCount(3);

  await temoin.getByRole("button", { name: "Arrêter le partage" }).click();
  await expect(temoin).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Partager l'écran" })).toBeVisible();
  await regler(page, { clipSeconds: 5, clipFrames: 4 });
});

test("une capture de « binome capture » attend dans le compositeur, jamais envoyée seule", async ({ page }) => {
  const id = await projet(page, "Captures du bureau", ["qwen-code"]);
  const capturer = () =>
    page.request.post("/api/captures?nom=bureau.png&projet=Captures du bureau", { headers: entetes, data: PNG });
  await page.getByRole("button", { name: "Replier la conversation" }).click();
  expect((await capturer()).status()).toBe(201);
  await expect(jointes(page)).toHaveCount(1);
  await expect(page.locator("article.chat-message")).toHaveCount(0);
  // Elle revient après un rechargement tant qu'elle n'est ni envoyée ni écartée.
  await page.reload();
  await expect(jointes(page)).toHaveCount(1);
  expect(existsSync(join(DATA, id, "images"))).toBe(false);
  await champ(page).fill("vois");
  await envoyer(page).click();
  await expect(page.locator('article[data-author-kind="agent"]')).toContainText("Images : image/png");
  await expect(jointes(page)).toHaveCount(0);
  // Écartée : elle ne revient pas.
  expect((await capturer()).status()).toBe(201);
  await page.getByRole("button", { name: "Retirer bureau.png" }).click();
  await expect(jointes(page)).toHaveCount(0);
  await page.reload();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(jointes(page)).toHaveCount(0);
});

test("les Réglages règlent les images et le raccourci", async ({ page }) => {
  await page.goto("/#token=e2e");
  await page.getByTitle("Réglages", { exact: true }).click();
  const section = page.getByRole("dialog", { name: "Réglages" }).locator("section.captures");
  const lu = async () => (await page.request.get("/api/settings", { headers: entetes })).json();
  await section.getByLabel("Images par message").fill("99");
  await section.getByLabel("Images par message").press("Tab");
  await expect.poll(async () => (await lu()).imageMaxCount).toBe(20);
  await expect(section.getByLabel("Images par message")).toHaveValue("20");
  await section.getByLabel("Raccourci de capture").press("Alt+x");
  await expect.poll(async () => (await lu()).captureShortcut).toBe("Alt+X");
  await regler(page, { imageMaxCount: 8, captureShortcut: "Ctrl+Alt+C" });
});
