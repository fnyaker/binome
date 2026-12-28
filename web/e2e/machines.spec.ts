import { type Page, expect, test } from "@playwright/test";
import { type ChildProcess, spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { reglages } from "./rubriques";

// Les PC reliés (docs/connecteur.md) : la vraie commande `binome connecter`,
// lancée comme sur un autre PC, avec son propre dossier personnel.

const PORT = Number(process.env.BINOME_E2E_PORT || 7171);
const entetes = { "x-binome-token": "e2e" };
const BINOME = resolve("..", process.env.CARGO_TARGET_DIR || "target", "debug", "binome");
let pc: ChildProcess | undefined;

const acces = (page: Page, actif: boolean) =>
  page.request.put("/api/acces", { headers: entetes, data: { actif, mode: "tailscale", nom: actif ? "pc.exemple.ts.net" : "", apercus: 0 } });

test.afterEach(async ({ page }) => {
  pc?.kill();
  await acces(page, false);
});

/** Lance la commande copiée ; ce test ne peut joindre que l'adresse locale. */
function connecter(commande: string, maison: string) {
  const [, secret] = commande.match(/^binome connecter 'https:\/\/[^#]+#([\w-]+)'$/)!;
  return spawn(BINOME, ["connecter", `http://127.0.0.1:${PORT}#${secret}`, "--nom", "Tour", "--coeurs", "1", "--memoire", "1024"], {
    env: { HOME: maison, PATH: process.env.PATH },
    stdio: "ignore",
  });
}

test("un PC s'ajoute avec une commande, se voit partir, puis se retire", async ({ page }) => {
  await page.goto("/#token=e2e");
  await acces(page, false);
  const fenetre = await reglages(page, "Machines");
  const section = fenetre.locator("section.machines");
  await expect(section).toContainText("Aucun PC relié.");

  // Sans accès ouvert, la rubrique mène au réglage qui l'ouvre.
  await section.getByRole("button", { name: "Ouvrir l'accès" }).click();
  await expect(fenetre.getByRole("tab", { name: "Appareils" })).toHaveAttribute("aria-selected", "true");
  await expect(fenetre.locator("[data-groupe='Accès depuis un téléphone']")).toBeInViewport();
  expect((await acces(page, true)).status()).toBe(200);
  await fenetre.getByRole("tab", { name: "Machines" }).click();

  await section.getByRole("button", { name: "Ajouter un PC" }).click();
  const commande = section.locator("code");
  await expect(commande).toContainText("binome connecter 'https://pc.exemple.ts.net:");
  await section.getByRole("button", { name: "Fermer" }).click();
  await expect(commande).toHaveCount(0);
  await section.getByRole("button", { name: "Ajouter un PC" }).click();
  pc = connecter(await commande.innerText(), mkdtempSync(join(tmpdir(), "binome-e2e-pc-")));

  // La commande disparaît dès que le PC est là.
  await expect(section.getByRole("status")).toHaveText("« tour » est relié.");
  await expect(commande).toHaveCount(0);
  const tour = section.locator("[data-machine='tour']");
  await expect(tour).toContainText("1 cœur, 1 Go de mémoire");
  await expect(tour).toContainText("Relié");

  pc.kill();
  await expect(tour).toContainText("Hors ligne");
  await expect(tour).toContainText("vu à l'instant");

  await tour.getByRole("button", { name: "Retirer tour" }).click();
  await tour.getByRole("button", { name: "Retirer pour de bon" }).click();
  await expect(section.getByRole("status")).toHaveText("« tour » n'est plus relié à Binome.");
  await expect(section).toContainText("Aucun PC relié.");
});

test("une commande périmée ou une panne se disent", async ({ page }) => {
  await page.goto("/#token=e2e");
  await acces(page, true);
  await page.route("**/api/machines/code", async (r) => {
    const code = await (await r.fetch()).json();
    await r.fulfill({ json: { ...code, secondes: 0 } });
  });
  const section = (await reglages(page, "Machines")).locator("section.machines");
  await section.getByRole("button", { name: "Ajouter un PC" }).click();
  await expect(section.getByRole("status")).toContainText("n'est plus valable");
  await page.route("**/api/machines/code", (r) => r.fulfill({ status: 500, body: "La liste des machines est illisible" }));
  await section.getByRole("button", { name: "Ajouter un PC" }).click();
  await expect(section.getByRole("alert")).toContainText("La liste des machines est illisible");
});
