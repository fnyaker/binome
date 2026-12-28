import { type Page, expect, test } from "@playwright/test";

import { reglages } from "./rubriques";

// Notifications du système (docs/telephone.md) : éteintes tant que l'humain ne
// les allume pas, et seulement quand la page n'est pas regardée. Chromium sans
// écran n'en montre pas : le faux `Notification` retient ce qui serait affiché.

const entetes = { "x-binome-token": "e2e" };

type Fenetre = Window & { avis: string[]; cachee: boolean };
const avis = (page: Page) => page.evaluate(() => (window as unknown as Fenetre).avis);
const cacher = (page: Page, cachee: boolean) =>
  page.evaluate((c) => ((window as unknown as Fenetre).cachee = c), cachee);

async function ecrire(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
}

test("allumées, elles préviennent quand l'agent a fini ou attend, page non regardée", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as Fenetre;
    w.avis = [];
    w.cachee = false;
    class Faux {
      static permission = localStorage.getItem("faux.permission") ?? "default";
      static async requestPermission() {
        localStorage.setItem("faux.permission", "granted");
        return (Faux.permission = "granted");
      }
      constructor(_: string, o: { body: string }) {
        w.avis.push(o.body);
      }
    }
    Object.defineProperty(window, "Notification", { value: Faux });
    Object.defineProperty(ServiceWorkerContainer.prototype, "getRegistration", { value: async () => undefined });
    Object.defineProperty(document, "hidden", { get: () => w.cachee });
    Object.defineProperty(document, "visibilityState", { get: () => (w.cachee ? "hidden" : "visible") });
    document.hasFocus = () => !w.cachee;
  });
  const s = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...s, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Prévenir");
  await page.locator(".new-project button").click();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
  // Un message écrit avant la fin de la connexion est refusé (« Hors ligne »).
  await expect(page.getByRole("status").filter({ hasText: "Synchronisé" })).toBeVisible();
  const finis = page.locator("article.chat-message[data-author-kind='agent'][data-status='done']");

  // Éteintes : rien, même page cachée.
  await cacher(page, true);
  await ecrire(page, "bonjour");
  await expect(finis).toHaveCount(1, { timeout: 15_000 });
  await cacher(page, false);
  const boite = (await reglages(page, "Appareils")).getByLabel("Me prévenir quand les agents ont fini");
  await expect(boite).not.toBeChecked();
  await boite.check();
  await page.keyboard.press("Escape");

  // Allumées, mais la page est regardée : rien non plus.
  await ecrire(page, "encore");
  await expect(finis).toHaveCount(2, { timeout: 15_000 });
  expect(await avis(page)).toEqual([]);

  await cacher(page, true);
  await ecrire(page, "toujours");
  await expect.poll(() => avis(page), { timeout: 15_000 }).toEqual(["Assistant a fini."]);
  await ecrire(page, "demande la permission");
  await expect.poll(() => avis(page), { timeout: 15_000 }).toEqual(["Assistant a fini.", "Assistant attend ton autorisation."]);
});
