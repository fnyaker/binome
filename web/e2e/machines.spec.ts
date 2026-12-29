import { type Page, expect, test } from "@playwright/test";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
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
  const [, secret] = commande.match(/^binome connecter 'https:\/\/[^#]+#([\w-]+)' --projets aucun$/)!;
  return spawn(BINOME, ["connecter", `http://127.0.0.1:${PORT}#${secret}`, "--nom", "Tour", "--coeurs", "1", "--memoire", "1024"], {
    env: { HOME: maison, PATH: process.env.PATH },
    stdio: "ignore",
  });
}

test("un PC s'ajoute avec une commande, se voit partir, puis se retire", async ({ page }) => {
  test.slow();
  await page.goto("/#token=e2e");
  await acces(page, false);
  const fenetre = await reglages(page, "Machines");
  const section = fenetre.locator("section.machines");
  await expect(section).toContainText("Aucune machine reliée.");

  // Sans accès ouvert, la rubrique mène au réglage qui l'ouvre.
  await section.getByRole("button", { name: "Ouvrir l'accès" }).click();
  await expect(fenetre.getByRole("tab", { name: "Appareils" })).toHaveAttribute("aria-selected", "true");
  await expect(fenetre.locator("[data-groupe='Accès depuis un téléphone']")).toBeInViewport();
  expect((await acces(page, true)).status()).toBe(200);
  await fenetre.getByRole("tab", { name: "Machines" }).click();

  await section.getByRole("button", { name: "Ajouter un PC" }).click();
  const commande = section.locator(".machines-commande").first().locator("code");
  // Le programme des essais, sans optimisation, est lent à relire en entier.
  await expect(commande).toContainText("./binome-pc connecter --installer 'https://pc.exemple.ts.net:", { timeout: 60_000 });
  // Le PC dit lui-même ce qu'il accepte : rien, tant qu'on ne l'a pas choisi.
  await expect(commande).toContainText("--projets aucun");
  await section.getByRole("radio", { name: "Tous mes projets" }).check();
  await expect(commande).toContainText("--projets tous");
  await section.getByRole("button", { name: "Fermer" }).click();
  await expect(commande).toHaveCount(0);
  await section.getByRole("button", { name: "Ajouter un PC" }).click();
  // Un PC qui a déjà Binome se relie sans rien installer.
  await section.getByText("un PC qui a déjà Binome").click();
  const deja = section.locator(".machines-autre code");
  pc = connecter(await deja.innerText(), mkdtempSync(join(tmpdir(), "binome-e2e-pc-")));

  // La commande disparaît dès que le PC est là.
  await expect(section.getByRole("status")).toHaveText("« tour » est relié.");
  await expect(commande).toHaveCount(0);
  const tour = section.locator("[data-machine='tour']");
  await expect(tour).toContainText("1 cœur, 1 Go de mémoire");
  await expect(tour).toContainText("Relié");

  // Rien n'y travaille : il peut s'éteindre aussitôt, ou se remettre au travail.
  await tour.getByRole("button", { name: "J'éteins ce PC" }).click();
  await expect(tour.getByRole("status")).toHaveText("Tu peux éteindre ce PC.");
  await expect(tour).toContainText("Peut s'éteindre");
  await tour.getByRole("button", { name: "Le remettre au travail" }).click();
  await expect(tour.getByRole("button", { name: "J'éteins ce PC" })).toBeVisible();
  await expect(tour).toContainText("Relié");

  pc.kill();
  await expect(tour).toContainText("Hors ligne");
  await expect(tour).toContainText("vu à l'instant");

  await tour.getByRole("button", { name: "Retirer tour" }).click();
  await tour.getByRole("button", { name: "Retirer pour de bon" }).click();
  await expect(section.getByRole("status")).toHaveText("« tour » n'est plus relié à Binome.");
  await expect(section).toContainText("Aucune machine reliée.");
});

test("un worker s'ajoute avec une commande qui installe tout, au téléphone aussi", async ({ page }, info) => {
  test.slow();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/#token=e2e");
  await acces(page, true);
  const section = (await reglages(page, "Machines")).locator("section.machines");
  await section.getByRole("button", { name: "Ajouter un worker" }).click();
  const code = section.locator("code");
  // Le programme des essais, sans optimisation, est lent à relire en entier.
  await expect(code).toContainText("sudo ./binome-worker worker --paquets 'https://pc.exemple.ts.net:", { timeout: 60_000 });
  const commande = await code.innerText();
  await page.screenshot({ path: info.outputPath("worker.png") });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false);

  // La même commande, sans sudo ni service : télécharger, vérifier, s'inscrire.
  const maison = mkdtempSync(join(tmpdir(), "binome-e2e-worker-"));
  const ici = commande.replaceAll(/https:\/\/pc\.exemple\.ts\.net:\d+/g, `http://127.0.0.1:${PORT}`).replace("sudo ./binome-worker worker --paquets", "./binome-worker connecter");
  const outils = { cwd: maison, env: { HOME: maison, PATH: process.env.PATH, no_proxy: "127.0.0.1" } };
  execFileSync("sh", ["-c", `${ici} --worker --nom ferme --projets aucun`], outils);
  pc = spawn("./binome-worker", ["connecter"], { ...outils, stdio: "ignore" });
  await expect(section.getByRole("status")).toHaveText("« ferme » est relié.", { timeout: 15_000 });
  const ferme = section.locator("[data-machine='ferme']");
  await expect(ferme).toContainText("Worker");
  // Il s'est relié un instant pour s'inscrire, avant que le service se relie à son tour.
  await expect(async () => {
    await ferme.getByRole("button", { name: "J'éteins ce worker" }).click({ timeout: 1000 });
    await expect(ferme.getByRole("status")).toHaveText("Tu peux éteindre ce worker.", { timeout: 3000 });
  }).toPass({ timeout: 30_000 });
  pc.kill();
  await ferme.getByRole("button", { name: "Retirer ferme" }).click();
  await ferme.getByRole("button", { name: "Retirer pour de bon" }).click();
  await expect(section).toContainText("Aucune machine reliée.");
  rmSync(maison, { recursive: true });
});

test("un PC qui ne peut pas recevoir ce Binome garde la commande simple, au téléphone aussi", async ({ page }, info) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/#token=e2e");
  await acces(page, true);
  let telecharge = false;
  await page.route("**/api/machines/code", (r) =>
    r.fulfill({ json: { commande: "curl -fSko binome-pc …", telecharge, processeur: "x86_64", invitation: "https://pc.exemple.ts.net#abc", secondes: 900 } }),
  );
  const section = (await reglages(page, "Machines")).locator("section.machines");
  await section.getByRole("button", { name: "Ajouter un PC" }).click();
  await expect(section.locator("code")).toHaveText("binome connecter 'https://pc.exemple.ts.net#abc' --projets aucun");
  await section.getByRole("button", { name: "Fermer" }).click();
  telecharge = true;
  await section.getByRole("button", { name: "Ajouter un PC" }).click();
  await section.getByText("un PC qui a déjà Binome").click();
  await expect(section.locator("code")).toHaveCount(2);
  await page.screenshot({ path: info.outputPath("pc.png") });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false);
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

test("l'arrêt d'un PC se suit, se débloque et dit ce qui reste, au téléphone aussi", async ({ page }, info) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const tour = (arret: object | null) => ({
    id: "m1",
    nom: "tour",
    inscriteLe: "2026-12-28T10:00:00Z",
    vueLe: new Date().toISOString(),
    reliee: true,
    worker: false,
    moyens: { coeurs: 12, memoireMo: 32_768 },
    arret,
  });
  const etape = { projet: "Boutique", faits: 0, total: 2, depuis: "2026-12-28T10:00:00Z", restes: [] };
  let arret: object | null = null;
  const rendre = () => ({ json: { adresse: "https://pc.exemple.ts.net", machines: [tour(arret)] } });
  await page.route("**/api/machines", (r) => r.fulfill(rendre()));
  const ordres: string[] = [];
  await page.route("**/api/machines/m1/arret", (r) => {
    const forcer = r.request().method() === "POST" && r.request().postDataJSON().forcer;
    ordres.push(forcer ? "forcer" : r.request().method());
    if (forcer)
      arret = {
        ...etape,
        faits: 2,
        projet: null,
        etape: { genre: "pret" },
        restes: [{ projet: "Boutique", raison: "trop gros, secrets, ou d'un genre qui ne se partage pas", fichiers: ["films/essai.mov", ".env"], nombre: 5 }],
      };
    else if (r.request().method() === "DELETE") arret = null;
    else arret = { ...etape, etape: { genre: "bloque", raison: "Certains programmes ne se figent pas." } };
    return r.fulfill(rendre());
  });
  await page.goto("/#token=e2e");
  const section = (await reglages(page, "Machines")).locator("section.machines");
  const ligne = section.locator("[data-machine='tour']");
  await ligne.getByRole("button", { name: "J'éteins ce PC" }).click();
  await expect(ligne.getByRole("alert")).toContainText("(1 sur 2) bloqué : Certains programmes ne se figent pas.");
  await page.screenshot({ path: info.outputPath("bloque.png") });
  await ligne.getByRole("button", { name: "Réessayer" }).click();
  await ligne.getByRole("button", { name: "Arrêter quand même" }).click();
  await expect(ligne.getByRole("status")).toHaveText("Tu peux éteindre ce PC.");
  await expect(ligne).toContainText("films/essai.mov, .env et 3 autres");
  await page.screenshot({ path: info.outputPath("pret.png") });
  const deborde = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
  expect(deborde).toBe(false);
  await ligne.getByRole("button", { name: "Le remettre au travail" }).click();
  await expect(ligne.getByRole("button", { name: "J'éteins ce PC" })).toBeVisible();
  expect(ordres).toEqual(["POST", "POST", "forcer", "DELETE"]);
});
