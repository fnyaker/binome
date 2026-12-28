import { type Browser, type Locator, type Page, type WebSocketRoute, expect, test } from "@playwright/test";
import { join } from "node:path";

import { la, outil, projet } from "./reperes";

// La carte Hublot (docs/hublot.md, § 5 et 6) dans le vrai Binome, devant un faux
// bureau : ce test tient la place du moteur sur /ws/hublot et sur …/backend.

test.use({ viewport: { width: 1440, height: 900 }, serviceWorkers: "block" });

const [LARGEUR, HAUTEUR] = [1280, 800];
const CAPTURES = process.env.BINOME_CAPTURES;
const montrer = async (page: Page, nom: string) => {
  if (CAPTURES) await page.screenshot({ path: join(CAPTURES, `${test.info().project.name}-${nom}.png`), animations: "disabled" });
};

const u16 = (n: number) => [n >> 8, n & 255];
const u32 = (n: number) => [...u16(n >>> 16), ...u16(n & 65535)];

/** Un bureau dessiné : l'image entière en PNG, et ses deux moitiés en JPEG. */
async function dessiner(page: Page) {
  const urls = await page.evaluate(
    ([l, h]) => {
      const c = Object.assign(document.createElement("canvas"), { width: l, height: h });
      const d = c.getContext("2d")!;
      const boite = (couleur: string, ...r: [number, number, number, number]) => ((d.fillStyle = couleur), d.fillRect(...r));
      boite("rgb(38, 70, 83)", 0, 0, l, h);
      boite("rgb(20, 20, 24)", 140, 110, 760, 480);
      boite("rgb(70, 74, 84)", 140, 80, 760, 30);
      d.font = "18px monospace";
      d.fillStyle = "rgb(230, 230, 230)";
      d.fillText("Terminal", 156, 101);
      ["hublot@bureau:~$ ls", "Documents  Images  essai.py", "hublot@bureau:~$ python3 essai.py", "12 essais, tout va bien", "hublot@bureau:~$ _"].forEach((t, i) =>
        d.fillText(t, 160, 146 + 28 * i),
      );
      const bande = (haut: number) => {
        const b = Object.assign(document.createElement("canvas"), { width: l, height: h / 2 });
        b.getContext("2d")!.drawImage(c, 0, -haut);
        return b.toDataURL("image/jpeg", 0.9);
      };
      return [c.toDataURL("image/png"), bande(0), bande(h / 2)];
    },
    [LARGEUR, HAUTEUR],
  );
  return urls.map((u) => [...Buffer.from(u.split(",")[1], "base64")]);
}

type Demande = { t: string; [cle: string]: unknown };

/** Le moteur et le bureau, vus de la page. */
class FauxBureau {
  etat = { type: "etat", ouvert: true, main: null as unknown, attend: false, agent: null as string | null };
  phase: { phase: string; raison: string } = { phase: "marche", raison: "" };
  /** Ce que la page a envoyé au bureau, et les gestes sur le back-end. */
  demandes: Demande[] = [];
  gestes: string[] = [];
  liens = 0;
  private prise: WebSocketRoute | null = null;
  private images: number[][] = [];

  async brancher(page: Page) {
    this.images = await dessiner(page);
    await page.route(/\/cartes\/[^/]+\/backend$/, async (r) => {
      if (r.request().method() === "POST") {
        const { geste } = r.request().postDataJSON();
        this.gestes.push(geste);
        if (this.phase.phase !== "marche") this.phase = { phase: "preparation", raison: "l'image du bureau se prépare" };
      }
      await r.fulfill({ json: { etat: this.phase, journal: "" } });
    });
    await page.route("**/api/cartes/manifeste", (r) => r.fulfill({ json: { manifeste: r.request().postDataJSON().manifeste } }));
    // Le vrai moteur allume aussi un (faux) conteneur : la page n'en entend rien.
    await page.routeWebSocket(/\/ws\/projects\//, (ws) => {
      const moteur = ws.connectToServer();
      moteur.onMessage((m) => {
        if (typeof m !== "string" || JSON.parse(m).type !== "backend") ws.send(m);
      });
    });
    await page.routeWebSocket(/\/ws\/hublot\//, (ws) => {
      this.prise = ws;
      this.liens += 1;
      ws.onMessage((m) => (typeof m === "string" ? this.texte(JSON.parse(m)) : this.demande(JSON.parse(m.subarray(1).toString()))));
      this.dire();
    });
  }
  dire(p: Partial<FauxBureau["etat"]> = {}) {
    const ouvrait = p.ouvert ?? this.etat.ouvert;
    Object.assign(this.etat, p);
    this.prise?.send(JSON.stringify(this.etat));
    if (ouvrait) this.json(3, { largeur: LARGEUR, hauteur: HAUTEUR, codec: "jpeg", images: 30, debit: 6000 });
  }
  erreur(texte: string) {
    this.prise!.send(JSON.stringify({ type: "erreur", texte }));
  }
  couper() {
    this.etat.main = null;
    void this.prise!.close();
  }
  de = (...t: string[]) => this.demandes.filter((d) => t.includes(d.t));

  private json(sorte: number, o: object) {
    this.prise?.send(Buffer.from([sorte, ...Buffer.from(JSON.stringify(o))]));
  }
  private texte(m: { prendre: boolean; nom: string }) {
    this.dire({ main: m.prendre ? { sorte: "humain", nom: m.nom, moi: true } : null, attend: false });
  }
  private demande(d: Demande) {
    this.demandes.push(d);
    const [png, ...bandes] = this.images;
    if (d.t === "capture") this.prise!.send(Buffer.from([4, ...u32(d.id as number), ...png]));
    if (d.t !== "regarder") return;
    bandes.forEach((octets, i) =>
      this.prise!.send(Buffer.from([1, 2, 1, ...u32(i + 1), ...u16(LARGEUR), ...u16(HAUTEUR), ...u16((i * HAUTEUR) / 2), ...u16(HAUTEUR / 2), ...octets])),
    );
  }
}

/** Colle une carte Hublot sur le canevas : elle s'écrit dans le document partagé,
 * comme une carte copiée d'un autre projet. */
async function poser(page: Page, etat: object = {}, w = 900, h = 620): Promise<string> {
  const manifeste = { backend: { hublot: { depart: "foot" }, veille: 30 }, tunnels: { ecran: "complet" } };
  const element = { canvas: "root", kind: "carte", x: 0, y: 0, w, h, text: "Bureau d'essai", html: "", css: "", js: "", manifeste, etat };
  await expect(page.locator(".status.online")).toBeVisible();
  await page.evaluate((e) => {
    (document.activeElement as HTMLElement | null)?.blur();
    localStorage.setItem("binome.presse", JSON.stringify({ cle: "e2e", copies: [{ id: "x", element: e }] }));
    const clipboardData = new DataTransfer();
    clipboardData.setData("application/x-binome", "e2e");
    window.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true }));
  }, element);
  const carte = page.locator(".element.carte", { has: page.locator(".hublot") });
  await expect(carte).toBeVisible();
  return (await carte.getAttribute("data-id"))!;
}

async function ouvrir(page: Page, nom: string, etat: object = {}, regler?: (b: FauxBureau) => void) {
  const bureau = new FauxBureau();
  regler?.(bureau);
  await bureau.brancher(page);
  const agent = await projet(page, nom);
  const id = await poser(page, etat);
  return { bureau, id, agent, c: la(page, id) };
}

const bouton = (c: Locator, name: string) => c.getByRole("button", { name, exact: true });
/** La couleur de la toile en un point du bureau ; `null` : pas de cette taille. */
const couleur = (c: Locator, x: number, y: number) =>
  c.locator("canvas").evaluate((t: HTMLCanvasElement, [x, y, l, h]) => {
    if (t.width !== l || t.height !== h || t.hidden) return null;
    return [...t.getContext("2d")!.getImageData(x, y, 1, 1).data].slice(0, 3);
  }, [x, y, LARGEUR, HAUTEUR]);
const dessine = async (c: Locator) => {
  // Le haut et le bas : les deux bandes.
  for (const [x, y] of [[20, 20], [20, 780]])
    await expect.poll(async () => Math.abs(((await couleur(c, x, y)) ?? [0, 0, 0])[2] - 83)).toBeLessThan(6);
};
/** L'endroit de l'écran où est un point du bureau (image entière et centrée). */
async function endroit(c: Locator, x: number, y: number): Promise<[number, number]> {
  const b = (await c.locator("canvas").boundingBox())!;
  const e = Math.min(b.width / LARGEUR, b.height / HAUTEUR);
  return [b.x + (b.width - LARGEUR * e) / 2 + (x + 0.5) * e, b.y + (b.height - HAUTEUR * e) / 2 + (y + 0.5) * e];
}
const vue = (page: Page) => page.locator(".world").getAttribute("style");

test("une image fixe d'abord, puis le direct quand l'humain le lance", async ({ page }) => {
  const { bureau, c } = await ouvrir(page, "Hublot image");
  await dessine(c);
  await expect(c.getByRole("status")).toHaveText("Image fixe");
  expect(bureau.demandes.map((d) => d.t)).toEqual(["capture"]);
  // Regarder une image fixe ne garde pas le bureau allumé.
  expect(bureau.gestes).toEqual([]);
  await montrer(page, "bureau-1-image-fixe");

  await bouton(c, "Actualiser l'image").click();
  await expect.poll(() => bureau.de("capture").length).toBe(2);

  await bouton(c, "En direct").click();
  await expect(c.getByRole("status")).toHaveText("En direct");
  await expect.poll(() => bureau.de("regarder")).toMatchObject([{ qualite: { mode: "auto" } }]);
  await expect.poll(() => bureau.de("recu").at(-1)).toMatchObject({ numero: 2 });
  await dessine(c);
  expect(bureau.gestes).toEqual(["vue"]);
  await montrer(page, "bureau-2-direct");

  await bouton(c, "Arrêter le direct").click();
  await expect.poll(() => bureau.de("arreter").length).toBe(1);
  // La dernière image reste, sans en redemander une.
  await dessine(c);
  expect(bureau.de("capture")).toHaveLength(2);
});

test("l'humain prend la main : ses gestes vont au bureau, pas au canevas", async ({ page }) => {
  const { bureau, c, id, agent } = await ouvrir(page, "Hublot main");
  await dessine(c);
  bureau.dire({ main: { sorte: "agent", id: agent }, agent });
  await expect(c.getByRole("status")).toContainText("Assistant a la main");
  await bouton(c, "Prendre la main").click();
  await expect(c.getByRole("status")).toHaveText("En directTu as la main");
  await expect(c.getByLabel(/^Clavier du bureau/)).toBeFocused();
  bureau.dire({ attend: true });
  await expect(c.getByText("Un agent attend que tu rendes la main.")).toBeVisible();
  await montrer(page, "bureau-3-main");

  const avant = [await vue(page), await la(page, id).getAttribute("style")];
  bureau.demandes = [];
  await page.mouse.move(...(await endroit(c, 640, 400)));
  await page.mouse.down();
  await page.mouse.move(...(await endroit(c, 700, 420)), { steps: 3 });
  await page.mouse.up();
  await page.mouse.click(...(await endroit(c, 100, 100)), { button: "middle" });
  await page.mouse.wheel(0, 100);
  await page.keyboard.type("aé");
  await page.keyboard.press("Escape");
  await expect.poll(() => bureau.de("bouton", "molette", "touche", "texte")).toEqual([
    { t: "bouton", bouton: "gauche", bas: true },
    { t: "bouton", bouton: "gauche", bas: false },
    { t: "bouton", bouton: "milieu", bas: true },
    { t: "bouton", bouton: "milieu", bas: false },
    { t: "molette", dx: 0, dy: 1 },
    { t: "touche", code: "KeyA", bas: true },
    { t: "touche", code: "KeyA", bas: false },
    { t: "texte", texte: "é" },
    { t: "touche", code: "Escape", bas: true },
    { t: "touche", code: "Escape", bas: false },
  ]);
  for (const [x, y] of [[640, 400], [700, 420], [100, 100]])
    expect(bureau.de("souris").some((s) => Math.abs((s.x as number) - x) <= 1 && Math.abs((s.y as number) - y) <= 1)).toBe(true);
  // Pincer un pavé tactile ne zoome pas le canevas non plus.
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, 100);
  await page.keyboard.up("Control");
  expect([await vue(page), await la(page, id).getAttribute("style")]).toEqual(avant);

  // Maj+Échap rend le clavier à la page ; la main reste.
  bureau.demandes = [];
  await page.keyboard.press("Shift+Escape");
  await expect(bouton(c, "Rendre la main")).toBeFocused();
  await expect(c.locator(".hublot-qui")).toHaveText("Tu as la main");
  expect(bureau.de("touche").filter((t) => t.code === "Escape")).toEqual([]);

  await bouton(c, "Rendre la main").click();
  await expect(bouton(c, "Prendre la main")).toBeVisible();
  bureau.demandes = [];
  await page.mouse.move(...(await endroit(c, 640, 400)));
  await page.mouse.wheel(0, 100);
  await expect.poll(() => vue(page)).not.toBe(avant[0]);
  expect(bureau.de("souris", "molette")).toEqual([]);
});

test("éteint, refusé, en échec ou coupé : la carte le dit, et se rallume", async ({ page }) => {
  const { bureau, c } = await ouvrir(page, "Hublot éteint", {}, (b) => {
    b.etat.ouvert = false;
    b.phase = { phase: "arrete", raison: "" };
  });
  await expect(c.getByText("Le bureau est éteint.")).toBeVisible();
  await expect(bouton(c, "Prendre la main")).toHaveCount(0);
  await montrer(page, "bureau-4-eteint");
  // La voir ne la rallume pas.
  expect(bureau.gestes).toEqual([]);
  await bouton(c, "Rallumer").click();
  await expect(c.getByText("Le bureau s'allume…")).toBeVisible();
  await expect(c.getByText("L'image du bureau se prépare.")).toBeVisible();
  expect(bureau.gestes).toEqual(["vue"]);
  await montrer(page, "bureau-5-preparation");
  bureau.phase = { phase: "marche", raison: "" };
  bureau.dire({ ouvert: true });
  await dessine(c);

  bureau.erreur("Le bureau ne répond plus.");
  await expect(c.getByRole("alert")).toContainText("Le bureau ne répond plus.");
  await bouton(c, "Fermer ce message").click();
  await expect(c.getByRole("alert")).toHaveCount(0);

  await bouton(c, "Prendre la main").click();
  await expect(c.getByRole("status")).toContainText("Tu as la main");
  bureau.couper();
  await expect(c.getByRole("status")).toHaveText("Reconnexion…");
  await expect.poll(() => bureau.liens).toBe(2);
  // La main se redemande ; l'image revient.
  await expect(bouton(c, "Prendre la main")).toBeVisible();
  await dessine(c);

  bureau.phase = { phase: "echec", raison: "Podman manque sur ce PC" };
  bureau.etat.ouvert = false;
  await page.reload();
  await expect(c.getByText("Le bureau n'a pas pu s'allumer.")).toBeVisible();
  await expect(c.locator(".carte-figee").getByText("Podman manque sur ce PC.")).toBeVisible();
  await montrer(page, "bureau-6-echec");
  await bouton(c, "Réessayer").click();
  await expect.poll(() => bureau.gestes.at(-1)).toBe("relancer");
});

test("les réglages : l'image tout de suite, le bureau sur un bouton", async ({ page }) => {
  const { bureau, c, id, agent } = await ouvrir(page, "Hublot réglages", { direct: "visible" });
  await expect(c.getByRole("status")).toHaveText("En direct");
  await c.hover();
  await bouton(c, "Réglages").click();
  const r = c.getByRole("region", { name: "Réglages du bureau" });
  await r.getByLabel("Qualité").selectOption({ label: "Je la choisis" });
  await r.getByLabel("Images par seconde").selectOption({ label: "15, un peu saccadé" });
  await expect.poll(() => bureau.de("regarder").at(-1)).toMatchObject({ qualite: { mode: "manuelle", images: 15, debit: 4000, nettete: 25 } });
  await r.getByLabel("Taille de l'écran").selectOption({ label: "Autre…" });
  await r.getByLabel("Largeur en points").fill("1367");
  await r.getByRole("button", { name: "Changer la taille" }).click();
  await expect(r.getByLabel("Largeur en points")).toHaveValue("1366");
  await montrer(page, "bureau-7-reglages");

  const appliquer = r.getByRole("button", { name: "Appliquer et rouvrir" });
  await expect(appliquer).toBeDisabled();
  await r.getByLabel("Paquets Debian à ajouter").fill("gimp, vlc");
  await r.getByLabel("Internet").check();
  await expect(r.getByText("Binome te demandera ton accord")).toBeVisible();
  await montrer(page, "bureau-8-reglages-accord");
  await appliquer.click();
  await expect(appliquer).toBeDisabled();
  await expect.poll(() => outil(page, agent, "lire_carte", { id })).toContain("vlc");
  // Ce qui est écrit revient avec la page.
  await page.reload();
  await c.hover();
  await bouton(c, "Réglages").click();
  await expect(r.getByLabel("Paquets Debian à ajouter")).toHaveValue("gimp vlc");
  await expect(r.getByLabel("Internet")).toBeChecked();
  await expect(r.getByLabel(/S'éteint sans usage/)).toHaveValue("30");
  await expect(r.getByLabel("Largeur en points")).toHaveValue("1366");
  await r.getByRole("button", { name: "Autres réglages de la carte" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  /** Pose la carte depuis un ordinateur : le téléphone n'a pas de canevas où coller. */
  async function depuisUnPc(browser: Browser, nom: string) {
    const contexte = await browser.newContext({ viewport: { width: 1440, height: 900 }, serviceWorkers: "block", baseURL: test.info().project.use.baseURL });
    const page = await contexte.newPage();
    await ouvrir(page, nom);
    await expect(page.locator(".status.online")).toBeVisible();
    // Le moteur l'a reçue.
    await page.reload();
    await expect(page.locator(".hublot")).toBeVisible();
    await contexte.close();
  }

  test("la carte s'ouvre en plein écran, au doigt et au clavier du téléphone", async ({ page, browser }) => {
    await depuisUnPc(browser, "Hublot téléphone");
    const bureau = new FauxBureau();
    await page.goto("/#token=e2e");
    await bureau.brancher(page);
    await page.getByText("Hublot téléphone", { exact: true }).first().click();
    const ligne = page.locator(".liste-cartes li", { hasText: "Bureau d'essai" });
    if (!(await ligne.isVisible().catch(() => false))) await page.getByRole("tab", { name: "Cartes" }).click();
    await expect(ligne).toContainText("Hublot");
    await ligne.getByRole("button").tap();
    const c = page.getByRole("main", { name: "Carte ouverte" });
    await dessine(c);
    await montrer(page, "telephone-1-image-fixe");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);

    await bouton(c, "Prendre la main").tap();
    await expect(c.getByRole("status")).toContainText("Tu as la main");
    const champ = c.getByLabel(/^Clavier du bureau/);
    await expect(champ).not.toBeFocused();
    bureau.demandes = [];
    await page.touchscreen.tap(...(await endroit(c, 500, 300)));
    await expect.poll(() => bureau.de("bouton")).toEqual([
      { t: "bouton", bouton: "gauche", bas: true },
      { t: "bouton", bouton: "gauche", bas: false },
    ]);
    await bouton(c, "Clavier").tap();
    await expect(champ).toBeFocused();
    await page.keyboard.insertText("été");
    await expect.poll(() => bureau.de("texte")).toEqual([{ t: "texte", texte: "été" }]);
    await montrer(page, "telephone-2-main");
    await bouton(c, "Clavier").tap();
    await expect(champ).not.toBeFocused();
    await bouton(c, "Rendre la main").tap();
    await expect(bouton(c, "Prendre la main")).toBeVisible();

    await bouton(c, "Réglages").tap();
    await expect(c.getByRole("region", { name: "Réglages du bureau" })).toBeVisible();
    await montrer(page, "telephone-3-reglages");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  });
});
