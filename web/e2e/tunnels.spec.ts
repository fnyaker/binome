import { type FrameLocator, type Page, expect, test } from "@playwright/test";

// Les tunnels (docs/back-end.md § 4) dans le vrai Binome : des octets d'une
// carte à l'autre, par le pont, l'interface et le moteur.

const entetes = { "x-binome-token": "e2e" };

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const projet = projets.find((x: { name: string }) => x.name === nom);
  return async (name: string, args: object = {}) => {
    const r = await page.request.post(`/api/projects/${projet.id}/mcp?agent=${projet.agents[0].id}`, {
      headers: entetes,
      timeout: 100_000,
      data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } },
    });
    return (await r.json()).result.content[0].text as string;
  };
}

const idDe = (texte: string) => texte.match(/Carte (\S+) créée/)?.[1] ?? texte;
const cadre = (page: Page, titre: string): FrameLocator => page.frameLocator(`.element.carte iframe[title="${titre}"]`);

// La source envoie d'un coup 300 messages de 64 Kio, plus que la limite de 50
// appels par seconde et que la place d'un tunnel. En complet, elle attend chaque
// départ ; en direct, rien ne la retient. Un second clic ne renvoie rien.
const SOURCE = `const t = binome.tunnel("projet/flot");
const dit = document.getElementById("dit");
t.surOuverture = () => { dit.textContent = "relié"; };
t.surFermeture = () => { dit.textContent = "seul"; };
let lance = false;
document.getElementById("b").onclick = async () => {
  if (lance) return;
  lance = true;
  const m = new Uint32Array(16384);
  for (let i = 0; i < 300; i++) { m.fill(i); const p = t.envoyer(m); if (ATTENDRE) await p; }
  dit.textContent = "envoyé";
};`;
const PUITS = `const t = binome.tunnel("projet/flot");
let n = 0, ordre = true, dernier = -1;
t.surMessage = (o) => {
  const m = new Uint32Array(o.buffer);
  ordre &&= m.length === 16384 && m[0] > dernier && m[16383] === m[0];
  dernier = m[0]; n += 1;
  const fin = Date.now() + LENTEUR; while (Date.now() < fin);
  document.getElementById("dit").textContent = n + " messages, dernier " + dernier + (ordre ? ", en ordre" : ", mélangés");
};`;

const deuxCartes = async (outil: (nom: string, args: object) => Promise<string>, mode: string, lenteur: number) => {
  const manifeste = { tunnels: { "projet/flot": mode } };
  const source = await outil("creer_carte", { titre: "Source", x: 0, y: 0, html: '<button id="b">Envoyer</button><p id="dit">seul</p>', js: SOURCE.replace("ATTENDRE", String(mode === "complet")), manifeste });
  const puits = await outil("creer_carte", { titre: "Puits", x: 400, y: 0, html: '<p id="dit">rien</p>', js: PUITS.replace("LENTEUR", String(lenteur)), manifeste });
  return { source: idDe(source), puits: idDe(puits) };
};

const lancer = (page: Page) =>
  // Chromium donne encore à la page un clic trop proche de l'affichage du cadre.
  expect(async () => {
    await cadre(page, "Source").locator("#b").click();
    await expect(cadre(page, "Source").locator("#dit")).toHaveText("envoyé", { timeout: 5000 });
  }).toPass();

test("complet : une carte lente reçoit tout, dans l'ordre, et se relie quand l'autre revient", async ({ page }) => {
  const outil = await nouveauProjet(page, "Tunnel complet");
  const { source, puits } = await deuxCartes(outil, "complet", 2);
  const [s, p] = [cadre(page, "Source").locator("#dit"), cadre(page, "Puits").locator("#dit")];
  await expect(s).toHaveText("relié");
  await lancer(page);
  await expect(p).toHaveText(/dernier 299, en ordre/);
  expect(await p.textContent()).toBe("300 messages, dernier 299, en ordre");

  // L'agent change le manifeste de l'une : l'autre est seule, puis reliée.
  await outil("modifier_carte", { id: puits, manifeste: {} });
  await expect(s).toHaveText("seul");
  await expect(page.locator(".element.carte").filter({ has: page.locator('iframe[title="Puits"]') }).getByRole("button", { name: "1 erreur" })).toBeVisible();
  await outil("modifier_carte", { id: puits, manifeste: { tunnels: { "projet/flot": "complet" } } });
  await expect(s).toHaveText("relié");

  // Un agent voit ce qui passe.
  const essai = await outil("essayer_carte", { id: source, avec: [puits], gestes: [{ action: "cliquer", cible: "Envoyer" }, { action: "attendre", secondes: 4 }] });
  expect(essai).toMatch(/Tunnels pendant l'essai :\n- « Source », projet\/flot \(complet\) : la page a envoyé 300 messages \(19200 Kio\)/);
  expect(essai).toContain("- « Puits », projet/flot (complet) : la page a envoyé 0 message (0 octets)");
  expect(essai).toContain("Texte affiché :\nEnvoyer\nenvoyé");
});

test("direct : une carte lente ne fait attendre personne et finit sur le dernier message", async ({ page }) => {
  const outil = await nouveauProjet(page, "Tunnel direct");
  await deuxCartes(outil, "direct", 30);
  const p = cadre(page, "Puits").locator("#dit");
  await expect(cadre(page, "Source").locator("#dit")).toHaveText("relié");
  await lancer(page);
  await expect(p).toHaveText(/dernier 299, en ordre/);
  expect(parseInt((await p.textContent())!)).toBeLessThan(250);
});
