import { type Page, expect, test } from "@playwright/test";
import { type Server, createServer } from "node:http";
import type { AddressInfo } from "node:net";

// Le navigateur des agents (docs/navigateur.md) avec un vrai Chromium : un
// agent essaie un site, l'humain le voit en direct, prend la main et la rend.

test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };

const ACCUEIL = `<!doctype html><meta charset=utf-8><title>Boutique</title>
<style>body { font: 20px sans-serif; margin: 40px } input, button, select { font: inherit; padding: 8px }</style>
<h1>Boutique de graines</h1>
<form onsubmit="event.preventDefault(); document.getElementById('r').textContent = 'Commande de ' + nom.value + ' : ' + graine.value;">
<label>Ton nom <input id=nom></label>
<label>Graine <select id=graine><option value=t>Tomate</option><option value=c>Courge</option></select></label>
<label>Date <input type=date id=jour></label>
<button>Commander</button></form><p id=r role=status>Rien de commandé</p>
<button onclick="document.getElementById('r').textContent = confirm('Vider le panier ?') ? 'Vidé' : 'Gardé'">Vider</button>
<button onclick="setTimeout(() => window.open('/aide'), 0)">Aide</button>
<a href="/fichier">Télécharger</a>
<img src="http://image.invalid/a.png" alt="Une graine">
<script>console.error("souci connu"); fetch("http://127.0.0.1:45999/").catch(() => 0);</script>`;
const AIDE = `<!doctype html><meta charset=utf-8><title>Aide</title><h1>Aide</h1><input aria-label="Question">`;

let site: Server;
let port: number;
test.beforeAll(async () => {
  site = createServer((q, r) => {
    if (q.url === "/fichier") {
      r.setHeader("content-disposition", "attachment; filename=a.bin");
      return r.end("x");
    }
    r.setHeader("content-type", "text/html; charset=utf-8");
    r.end(q.url === "/aide" ? AIDE : ACCUEIL);
  });
  await new Promise<void>((f) => site.listen(0, "127.0.0.1", f));
  port = (site.address() as AddressInfo).port;
});
test.afterAll(() => site.close());

async function nouveauProjet(page: Page, nom: string): Promise<{ id: string; agents: { id: string; name: string }[] }> {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  return projets.find((x: { name: string }) => x.name === nom);
}

test("un agent essaie un site dans un vrai navigateur, l'humain le voit et prend la main", async ({ page }) => {
  test.setTimeout(90_000);
  const projet = await nouveauProjet(page, "Navigateur");
  const outil = async (name: string, args: object = {}) => {
    const r = await page.request.post(`/api/projects/${projet.id}/mcp?agent=${projet.agents[0].id}`, {
      headers: entetes,
      timeout: 60_000,
      data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } },
    });
    return (await r.json()).result as { content: { type: string; text: string; data: string }[]; isError?: boolean };
  };
  const texte = async (name: string, args: object = {}) => (await outil(name, args)).content[0].text;
  const ref = (rapport: string, nom: string) => {
    const ligne = rapport.split("\n").find((l) => l.includes(nom) && l.includes(" ["));
    return ligne?.match(/\[(\d+e\d+)\]/)?.[1] ?? `« ${nom} » absent de ${rapport}`;
  };

  // Le site se demande à l'humain, une fois.
  const ouverture = texte("ouvrir_page", { adresse: `localhost:${port}` });
  await expect(page.getByText(`Ouvrir localhost:${port} dans le navigateur`).first()).toBeVisible();
  await page.getByRole("button", { name: "Autoriser ce domaine" }).first().click();
  const accueil = await ouverture;
  expect(accueil).toContain("Page « Boutique »");
  expect(accueil).toContain('heading "Boutique de graines" (niveau 1)');
  expect(accueil).toContain("error : souci connu");
  expect(accueil).toContain("image.invalid");
  expect(accueil).toContain("localhost:45999");

  // La carte s'est posée seule et montre la page.
  const carte = page.locator(".element.carte", { has: page.locator(".navigateur") });
  await expect(carte.getByRole("status")).toContainText("a la main");
  await expect(carte.getByLabel("Adresse")).toHaveValue(`http://localhost:${port}/`);
  const dessinee = () =>
    carte.locator("canvas").evaluate((c: HTMLCanvasElement) => {
      const d = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
      let sombres = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i + 3] === 255 && d[i] < 90) sombres++;
      return c.width === 1280 && sombres > 200;
    });
  await expect.poll(dessinee).toBe(true);
  // Rien de ce que Chromium demande pour lui-même.
  await expect(carte.locator(".navigateur-avis")).toContainText("réseau : image.invalid, localhost:45999Autoriser");

  // L'agent remplit et envoie le formulaire.
  await texte("agir_page", { action: "ecrire", ref: ref(accueil, "Ton nom"), texte: "Ada" });
  await texte("agir_page", { action: "ecrire", ref: ref(accueil, "Graine"), texte: "Courge" });
  const date = await texte("agir_page", { action: "ecrire", ref: ref(accueil, "Date"), texte: "2026-12-31" });
  expect(date).toContain('textbox "Ton nom"');
  expect(date).toContain("Ada");
  const commande = await texte("agir_page", { action: "cliquer", ref: ref(accueil, "Commander") });
  expect(commande).toContain("Commande de Ada : c");
  // Une question de la page est refusée, sauf si l'agent l'accepte.
  const vider = { action: "cliquer", ref: ref(accueil, '"Vider"') };
  expect(await texte("agir_page", vider)).toContain("Gardé");
  expect(await texte("agir_page", { ...vider, accepter: true })).toContain("Vidé");
  // Ni fichier du PC, ni téléchargement, ni Binome lui-même.
  expect((await outil("ouvrir_page", { adresse: "file:///etc/passwd" })).isError).toBe(true);
  expect(await texte("ouvrir_page", { adresse: `localhost:${port}/fichier` })).toContain("fichier à télécharger");
  expect(await texte("ouvrir_page", { adresse: page.url() })).toContain("c'est Binome lui-même");
  const image = await outil("voir_page");
  const png = Buffer.from(image.content[1].data, "base64");
  expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([1280, 800]);

  // L'humain prend la main : l'agent attend.
  await texte("ouvrir_page", { adresse: `localhost:${port}` });
  await carte.getByRole("button", { name: "Agrandir" }).click();
  await carte.getByRole("button", { name: "Prendre la main" }).click();
  await expect(carte.getByRole("status")).toHaveText("Tu as la main");
  expect(await texte("lire_page")).toContain("L'humain a pris la main");
  /** Clique dans l'image, aux coordonnées de la page. */
  const cliquer = async (x: number, y: number) => {
    const b = (await carte.locator("canvas").boundingBox())!;
    await page.mouse.click(b.x + (x / 1280) * b.width, b.y + (y / 800) * b.height);
  };
  await cliquer(230, 122);
  await page.keyboard.type("Zoé");
  await page.keyboard.press("Enter");
  await page.screenshot({ path: test.info().outputPath("navigateur.png") });
  // Il rend la main : l'agent est prévenu dans le fil, et lit ce qu'il a fait.
  await carte.getByRole("button", { name: "Rendre la main" }).click();
  await expect(page.getByText(/t'a rendu la main sur le navigateur/).first()).toBeVisible();
  expect(await texte("lire_page")).toContain("Commande de Zoé : t");

  // Un onglet de plus, au format d'un téléphone.
  await texte("agir_page", { action: "cliquer", ref: ref(await texte("lire_page"), '"Aide"') });
  // Sur une machine chargée, la réponse arrive avant le titre du nouvel onglet.
  await expect.poll(() => texte("lire_page"), { timeout: 15_000 }).toContain("Onglets : 1 « Boutique » 2 « Aide » (ici)");
  await expect(carte.getByRole("group", { name: "Onglets" })).toBeVisible();
  await texte("agir_page", { action: "taille", texte: "telephone" });
  await expect.poll(() => carte.locator("canvas").evaluate((c: HTMLCanvasElement) => c.width)).toBe(390);

  // Une adresse de l'humain vaut accord, et lui donne la main.
  await carte.getByLabel("Adresse").fill(`127.0.0.1:${port}/aide`);
  await carte.getByRole("button", { name: "Aller" }).click();
  await expect(carte.getByRole("status")).toHaveText("Tu as la main");
  await expect(carte.getByLabel("Adresse")).toHaveValue(`http://127.0.0.1:${port}/aide`);
  await carte.getByRole("button", { name: "Fermer", exact: true }).click();
  await expect(carte.getByText("Aucun navigateur n'est ouvert.")).toBeVisible();
  expect(await texte("lire_page")).toContain("Aucune page ouverte");
});
