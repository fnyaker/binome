// Un projet et sa carte Code, pour les tests qui s'en servent (code, copies).

import { type Page, expect } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;

export async function envoyer(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
}

/** Crée le projet et sa carte Code ; rend son dossier de travail. */
export async function projetAvecCode(page: Page, nom: string, fichiers: Record<string, string> = {}): Promise<string> {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const travail = join(DATA, projets.find((x: { name: string }) => x.name === nom).id, "espace-agents");
  for (const [chemin, texte] of Object.entries(fichiers)) {
    mkdirSync(join(travail, chemin, ".."), { recursive: true });
    writeFileSync(join(travail, chemin), texte);
  }
  await page.getByRole("button", { name: "+ Code" }).click();
  await expect(page.locator(".code")).toBeVisible();
  return travail;
}

export const carte = (page: Page) => page.locator(".element.carte");
