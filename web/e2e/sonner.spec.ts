import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { type BrowserContext, type Page, expect, test } from "@playwright/test";

import { reglages } from "./rubriques";

// Binome fermé (docs/sonner.md, docs/telephone.md) : les notifications, les
// partages d'une autre application et les raccourcis de l'icône, sur un
// téléphone simulé. Le service de Google est un faux (faux-modeles.mjs) : le
// navigateur du test ne sait pas s'abonner au vrai.

const LOT = "sonner";
const entetes = { "x-binome-token": "e2e" };
const FAUX = `http://127.0.0.1:${Number(process.env.BINOME_E2E_PORT || 7171) + 1}/sonner/`;

test.use({
  // Le Chromium allégé que Playwright prend d'office refuse toute notification.
  channel: "chromium",
  viewport: { width: 390, height: 844 },
  hasTouch: true,
  isMobile: true,
  serviceWorkers: "allow",
  permissions: ["microphone", "notifications"],
});

async function regler(page: Page, change: object) {
  const r = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...r, ...change } });
}

async function projet(page: Page, nom: string) {
  await regler(page, { defaultHarness: "opencode" });
  await page.goto("/#token=e2e");
  await page.evaluate(() => navigator.serviceWorker.ready);
  await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").tap();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
  await expect(page.locator(".status.online")).toBeAttached();
  return new URL(page.url()).searchParams.get("projet")!;
}

const capture = async (page: Page, path: string) => {
  await page.evaluate(() => Promise.all(document.getAnimations().filter((a) => a.effect?.getComputedTiming().iterations === 1).map((a) => a.finished.catch(() => null))));
  await page.screenshot({ path });
};

/** Le navigateur s'abonne auprès du faux service. */
const abonnable = (page: Page, adresse: string) =>
  page.addInitScript((endpoint) => {
    let present: object | null = null;
    PushManager.prototype.getSubscription = async () => present as PushSubscription | null;
    PushManager.prototype.subscribe = async (options) => {
      const { publicKey } = await crypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, true, ["deriveBits"]);
      const point = new Uint8Array(await crypto.subtle.exportKey("raw", publicKey));
      const base64url = (o: Uint8Array) => btoa(String.fromCharCode(...o)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
      const cle = options!.applicationServerKey as Uint8Array;
      present = {
        endpoint,
        options: { applicationServerKey: cle.buffer },
        unsubscribe: async () => ((present = null), true),
        toJSON: () => ({ keys: { p256dh: base64url(point), auth: base64url(new Uint8Array(16)) } }),
      };
      return present as PushSubscription;
    };
  }, adresse);

const serviceWorker = (context: BrowserContext) => context.serviceWorkers().find((w) => w.url().endsWith("/sw.js"))!;

test("allumée, elle s'essaie ; éteinte, le moteur l'oublie", async ({ page }, info) => {
  const adresse = `${FAUX}${info.project.name}-${Date.now()}`;
  await abonnable(page, adresse);
  await page.goto("/#token=e2e");
  await page.evaluate(() => navigator.serviceWorker.ready);
  const f = await reglages(page, "Appareils");
  const fermee = f.getByRole("checkbox", { name: "Même quand Binome est fermé" });
  const ouverte = f.getByRole("checkbox", { name: "Me prévenir quand les agents ont fini ou m'attendent" });
  await expect(fermee).not.toBeChecked();
  await expect(ouverte).not.toBeChecked();
  await fermee.click();
  await expect(fermee).toBeChecked();
  await expect(ouverte).toBeChecked();
  await f.getByRole("button", { name: "Essayer", exact: true }).tap();
  await expect(f.getByRole("status").filter({ hasText: "Envoyée" })).toBeVisible();
  const recues = async () => (await page.request.get(adresse)).json();
  expect(await recues()).toEqual([{ adresse: new URL(adresse).pathname, urgence: "high", octets: expect.any(Number) }]);
  await fermee.scrollIntoViewIfNeeded();
  await capture(page, info.outputPath(`${LOT}-reglage.png`));

  // Éteindre la première éteint les deux, chez le moteur aussi.
  await ouverte.click();
  await expect(fermee).not.toBeChecked();
  await expect(f.getByRole("button", { name: "Essayer", exact: true })).toHaveCount(0);
  const abonnements = async () => (await (await page.request.get("/api/sonnerie", { headers: entetes })).json()).abonnements;
  await expect.poll(abonnements).toEqual([]);
});

test("reçue, elle se montre ; touchée, elle mène à la demande", async ({ page, context, baseURL }) => {
  const id = await projet(page, "Sonnerie");
  await page.getByLabel("Message", { exact: true }).fill("une permission svp");
  await page.getByRole("button", { name: "Envoyer" }).tap();
  await expect(page.locator(".permission-card").filter({ visible: true }).first()).toBeVisible({ timeout: 15_000 });
  const centre = await (await page.request.get("/api/notifications", { headers: entetes })).json();
  const { ou } = centre.find((p: { id: string }) => p.id === id).attentes[0];
  const ici = `/?projet=${id}&voir=${encodeURIComponent(`${ou.t}:${ou.id}`)}`;

  // Le navigateur remet au service worker ce qu'il a déchiffré ; pas encore
  // actif, il ne reçoit rien.
  await page.evaluate(async () => {
    const lui = (await navigator.serviceWorker.ready).active!;
    if (lui.state !== "activated") await new Promise((ok) => lui.addEventListener("statechange", ok, { once: true }));
  });
  const cdp = await context.newCDPSession(page);
  const pret = new Promise<string>((r) =>
    cdp.on("ServiceWorker.workerRegistrationUpdated", (e) => {
      const lui = e.registrations.find((x) => x.scopeURL.startsWith(baseURL!) && !x.isDeleted);
      if (lui) r(lui.registrationId);
    }),
  );
  await cdp.send("ServiceWorker.enable");
  const data = JSON.stringify({ titre: "Sonnerie", texte: "Assistant attend ton autorisation.", etiquette: "e1", adresse: ici });
  const registrationId = await pret;
  const montrees = () =>
    page.evaluate(async () => (await (await navigator.serviceWorker.ready).getNotifications()).map((n) => [n.title, n.body, n.tag]));
  // Chromium répond « remis » sans attendre, même quand il n'a pas pu réveiller
  // le service worker : on remet de nouveau. Même étiquette, même notification.
  await expect(async () => {
    await cdp.send("ServiceWorker.deliverPushMessage", { origin: baseURL!, registrationId, data });
    await expect.poll(montrees, { timeout: 2000 }).toEqual([["Sonnerie", "Assistant attend ton autorisation.", "e1"]]);
  }).toPass({ timeout: 15_000 });

  // Touchée pendant qu'un autre endroit de Binome est ouvert.
  await page.goto("/");
  await expect(page.locator(".new-project input")).toBeVisible();
  await serviceWorker(context).evaluate(async () => {
    const moi = self as unknown as { registration: ServiceWorkerRegistration };
    const [notification] = await moi.registration.getNotifications();
    self.dispatchEvent(new (self as unknown as { NotificationEvent: new (t: string, o: object) => Event }).NotificationEvent("notificationclick", { notification }));
  });
  await expect(page).toHaveURL(new RegExp(`projet=${id}$`));
  await expect(page.locator(".permission-card").filter({ visible: true }).first()).toBeInViewport({ timeout: 15_000 });
  await expect.poll(montrees).toEqual([]);

  // Binome fermé : la même adresse s'ouvre seule, et ne reste pas.
  await page.goto("about:blank");
  await page.goto(ici);
  await expect(page.locator(".permission-card").filter({ visible: true }).first()).toBeInViewport({ timeout: 15_000 });
  await expect(page).toHaveURL(new RegExp(`projet=${id}$`));
});

/** Une autre application partage : le navigateur envoie ce formulaire. */
const partager = (page: Page, champs: Record<string, string>, avecPhoto: boolean) =>
  page.evaluate(
    async ([champs, avecPhoto]) => {
      const f = document.body.appendChild(document.createElement("form"));
      Object.assign(f, { method: "POST", action: "/partager", enctype: "multipart/form-data" });
      for (const [name, value] of Object.entries(champs)) f.append(Object.assign(document.createElement("input"), { name, value }));
      if (avecPhoto) {
        const toile = Object.assign(document.createElement("canvas"), { width: 320, height: 200 });
        const c = toile.getContext("2d")!;
        c.fillStyle = "teal";
        c.fillRect(0, 0, 320, 200);
        const image = await new Promise<Blob>((r) => toile.toBlob((b) => r(b!)));
        const d = new DataTransfer();
        d.items.add(new File([image], "photo.png", { type: "image/png" }));
        d.items.add(new File(["quelques notes"], "notes.txt", { type: "text/plain" }));
        const e = Object.assign(document.createElement("input"), { type: "file", name: "fichiers", multiple: true });
        e.files = d.files;
        f.append(e);
      }
      f.submit();
    },
    [champs, avecPhoto] as const,
  );

test("un partage attend dans le message du projet choisi, et ne part pas seul", async ({ page }, info) => {
  await projet(page, "Autre projet");
  const id = await projet(page, `Cuisine ${info.project.name}`);
  await page.goto("/");
  await partager(page, { titre: "Un article", texte: "https://exemple.fr/pain" }, true);
  const f = page.getByRole("dialog", { name: "Partager vers Binome" });
  await expect(f).toContainText("https://exemple.fr/pain");
  await expect(f.getByRole("img", { name: "photo.png" })).toBeVisible();
  await expect(f.getByRole("list", { name: "Fichiers reçus" })).toContainText("notes.txt");
  // Le dernier projet visité d'abord.
  await expect(f.getByLabel("Projet", { exact: true })).toHaveValue(id);
  await capture(page, info.outputPath(`${LOT}-partage.png`));
  await f.getByRole("button", { name: "Mettre dans le message" }).tap();

  const message = page.getByLabel("Message", { exact: true });
  await expect(message).toHaveValue(/^Un article\nhttps:\/\/exemple\.fr\/pain.*`.*notes\.txt`/s, { timeout: 15_000 });
  await expect(page.locator(".images-jointes li")).toHaveCount(1);
  await expect(page.locator("article.chat-message")).toHaveCount(0);
  await expect(page).toHaveURL(new RegExp(`projet=${id}$`));
  await capture(page, info.outputPath(`${LOT}-message.png`));
  // Pris une fois : recharger ne le redemande pas.
  await page.reload();
  await expect(message).toHaveValue(/^Un article/);
  await expect(f).toHaveCount(0);

  // Écarté, il ne revient pas. Vers un projet neuf, il le crée.
  await partager(page, { texte: "à jeter" }, false);
  await f.getByRole("button", { name: "Ne pas garder" }).tap();
  await expect(f).toHaveCount(0);
  await partager(page, { texte: "Idée de tarte" }, false);
  await expect(f.locator("blockquote")).toHaveText("Idée de tarte");
  await f.getByLabel("Projet", { exact: true }).selectOption({ label: "Nouveau projet…" });
  await expect(f.getByRole("button", { name: "Mettre dans le message" })).toBeDisabled();
  await f.getByLabel("Nom du nouveau projet").fill("Tartes");
  await f.getByRole("button", { name: "Mettre dans le message" }).tap();
  await expect(message).toHaveValue("Idée de tarte", { timeout: 15_000 });
  await expect(page).not.toHaveURL(new RegExp(id));
});

test("les raccourcis de l'icône ouvrent la dictée du dernier projet, ou ce qui attend", async ({ page }) => {
  const modelsDir = mkdtempSync(join(tmpdir(), "binome-e2e-raccourci-"));
  await regler(page, { voiceEngine: "binome", modelsDir });
  try {
    const id = await projet(page, "Raccourci");
    await page.goto("/?raccourci=dicter");
    // Aucun modèle ici : la dictée, demandée, propose d'en installer un.
    await expect(page.getByRole("dialog", { name: "Installer un modèle de transcription" })).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`projet=${id}$`));
    await page.goto("/?raccourci=notifications");
    await expect(page.getByRole("dialog", { name: "Notifications" })).toBeVisible();
  } finally {
    await regler(page, { modelsDir: null });
  }
});
