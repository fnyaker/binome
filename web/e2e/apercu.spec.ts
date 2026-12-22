import { type Page, expect, test } from "@playwright/test";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Les recettes et la carte Aperçu (docs/apercu.md) : l'application du projet
// tourne dans le (faux) conteneur, sans réseau, et se montre dans une carte.

test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;

const APPLICATION = `
const fs = require("fs");
const version = fs.readFileSync("version.txt", "utf8").trim();
if (version === "casse") { console.error("Error: version cassée"); process.exit(3); }
require("http").createServer((q, r) => {
  r.setHeader("content-type", "text/html; charset=utf-8");
  r.end(\`<!doctype html><meta name=viewport content="width=device-width"><h1>version \${version}</h1><p id="l"></p><p id="i"></p>
<script>
  // La taille d'un cadre d'un autre processus arrive un peu après la page.
  const mesurer = () => { document.getElementById("l").textContent = "largeur " + innerWidth; };
  mesurer(); addEventListener("resize", mesurer);
  localStorage.setItem("a", "1");
  let i; try { i = parent.document.title; } catch { i = "isolée"; }
  fetch("https://exemple.invalid/").catch(() => 0);
  document.getElementById("i").textContent = i;
  console.error("souci en version \${version}");
</script>\`);
}).listen(process.env.PORT);
`;

async function nouveauProjet(page: Page, nom: string): Promise<string> {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  return projets.find((x: { name: string }) => x.name === nom).id;
}

test("l'application du projet se montre, suit les changements et garde la dernière version qui marche", async ({ page }) => {
  const id = await nouveauProjet(page, "Aperçu");
  const travail = join(DATA, id, "espace-agents");
  mkdirSync(travail, { recursive: true });
  const ecrire = (nom: string, contenu: string) => writeFileSync(join(travail, nom), contenu);
  ecrire("package.json", JSON.stringify({ name: "x", scripts: { dev: "node appli.js", test: "node --test" } }));
  ecrire("appli.js", APPLICATION);
  ecrire("version.txt", "1");

  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: "Poser Aperçu", exact: true }).click();
  const carte = page.locator(".element.carte");
  // Pas encore de recettes : Binome les propose d'après le projet.
  await carte.getByRole("button", { name: "Utiliser ces recettes" }).click();
  await expect(carte.getByRole("button", { name: "Lancer l'application" })).toBeVisible();
  expect(existsSync(join(travail, ".binome/recettes.json"))).toBe(true);
  // Le projet précise les siennes ; une commande sans npm, absent d'ici.
  ecrire(
    ".binome/recettes.json",
    JSON.stringify({
      version: 1,
      recettes: {
        montrer: { commande: "exec node appli.js", serveur: true },
        verifier: { commande: "echo tout va bien; echo 'error: presque' >&2; exit 1", description: "Relire le code" },
      },
    }),
  );
  await carte.getByRole("button", { name: "Lancer l'application" }).click();
  const appli = page.frameLocator(".apercu-page");
  await expect(appli.locator("h1")).toHaveText("version 1");
  await expect(carte.getByRole("status")).toHaveText("En marche");
  await expect(appli.locator("#i")).toHaveText("isolée");

  // La taille d'un téléphone est celle que voit la page.
  await carte.getByRole("button", { name: "Téléphone" }).click();
  await carte.getByRole("button", { name: "Recharger" }).click();
  await expect(appli.locator("#l")).toHaveText("largeur 390");

  // Un fichier change : la nouvelle version se montre seule.
  ecrire("version.txt", "2");
  await expect(appli.locator("h1")).toHaveText("version 2");
  // Une version cassée : l'erreur à côté, la dernière qui marche reste.
  ecrire("version.txt", "casse");
  const echec = carte.locator(".apercu-echec");
  await expect(echec).toContainText("voici la dernière qui marche");
  await expect(echec).toContainText("version cassée");
  await expect(appli.locator("h1")).toHaveText("version 2");
  ecrire("version.txt", "3");
  await expect(appli.locator("h1")).toHaveText("version 3");
  await expect(echec).toHaveCount(0);

  // Les autres recettes se lancent d'ici, avec leur journal.
  await carte.getByRole("button", { name: "Recettes" }).click();
  await carte.getByRole("button", { name: "Lancer verifier" }).click();
  const ligne = carte.getByRole("listitem").filter({ hasText: "Relire le code" });
  await expect(ligne).toContainText("Échouée");
  await carte.getByRole("button", { name: "Journal de verifier" }).click();
  await expect(carte.locator(".apercu-journal")).toContainText("tout va bien");
  await carte.getByRole("button", { name: "Recettes" }).click();

  // L'agent voit la même chose que l'humain, console comprise.
  const agents = (await (await page.request.get("/api/projects", { headers: entetes })).json()).find(
    (p: { id: string }) => p.id === id,
  ).agents;
  const reponse = await page.request.post(`/api/projects/${id}/mcp?agent=${agents[0].id}`, {
    headers: entetes,
    data: {
      jsonrpc: "2.0",
      id: 1,
      method: "tools/call",
      params: { name: "capturer_apercu", arguments: { taille: "telephone", attendre: 1 } },
    },
  });
  const contenu = (await reponse.json()).result.content;
  expect(contenu[0].text).toContain("/ en 390×844.");
  expect(contenu[0].text).toContain("souci en version 3 (/:");
  // Le réseau est en liste blanche : la page ne sort pas.
  expect(contenu[0].text).toContain("exemple.invalid");
  const png = Buffer.from(contenu[1].data, "base64");
  expect(png.subarray(1, 4).toString()).toBe("PNG");
  expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([390, 844]);

  await carte.getByRole("button", { name: "Arrêter", exact: true }).click();
  await expect(carte.getByRole("status")).toHaveText("Arrêtée");
  await expect(carte.getByRole("button", { name: "Lancer l'application" })).toBeVisible();
});
