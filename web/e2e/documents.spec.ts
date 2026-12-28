import { type Page, expect, test } from "@playwright/test";

// Les documents (docs/back-end.md § 5) : une carte en dépose un, une autre le
// reçoit par sa référence et le lit, dans deux cadres d'une autre origine.

test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toHaveCount(1);
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const projet = projets.find((x: { name: string }) => x.name === nom);
  return async (name: string, args: object): Promise<string> => {
    const r = await page.request.post(`/api/projects/${projet.id}/mcp?agent=${projet.agents[0].id}`, {
      headers: entetes,
      data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } },
    });
    const { result } = await r.json();
    expect(result.isError, result.content[0].text).toBeFalsy();
    return result.content[0].text;
  };
}

const cadre = (page: Page, titre: string) => page.frameLocator(`.element.carte iframe[title="${titre}"]`);

const DEPOSE = `
const c = binome.canal("projet/piece");
const publier = async (contenu, options) => c.ecrire(await binome.documents.deposer(contenu, options));
document.getElementById("image").onclick = async () => {
  const toile = Object.assign(document.createElement("canvas"), { width: 40, height: 30 });
  toile.getContext("2d").fillRect(0, 0, 40, 30);
  const blob = await new Promise((ok) => toile.toBlob(ok));
  await publier(new File([blob], "carré.png", { type: "image/png" }));
};
document.getElementById("gros").onclick = () => publier(new Uint8Array(3 << 20).fill(7), { nom: "gros.bin" });
document.getElementById("page").onclick = () =>
  publier("<script>parent.postMessage('execute', '*')</scr" + "ipt>bonjour", { nom: "page.html", type: "text/html" });`;

const RECOIT = `
const dire = (t) => { document.getElementById("p").textContent = t; };
addEventListener("message", (e) => { if (e.data === "execute") dire("exécuté"); });
binome.canal("projet/piece").surChangement(async (r) => {
  const octets = new Uint8Array(await binome.documents.lire(r));
  const url = await binome.documents.url(r);
  if (r.type.startsWith("image/")) {
    const img = document.getElementById("i");
    img.src = url;
    await img.decode();
    return dire([r.nom, octets.length === r.taille, img.naturalWidth, img.naturalHeight].join(" "));
  }
  if (r.type === "text/html") {
    const reponse = await fetch(url);
    return dire([r.nom, reponse.headers.get("content-type"), (await reponse.text()).endsWith("bonjour")].join(" "));
  }
  const morceau = await fetch(url, { headers: { range: "bytes=1-4" } });
  dire([r.nom, octets.length, octets.every((o) => o === 7), morceau.status, (await morceau.arrayBuffer()).byteLength].join(" "));
});`;

test("une carte dépose une image, un gros contenu et une page, une autre les lit", async ({ page }) => {
  const outil = await nouveauProjet(page, "Documents des cartes");
  await outil("creer_carte", {
    titre: "Envoi", x: 0, y: 0, js: DEPOSE,
    html: "<button id=image>Image</button><button id=gros>Gros</button><button id=page>Page</button>",
    manifeste: { publie: { "projet/piece": "document" } },
  });
  await outil("creer_carte", {
    titre: "Réception", x: 700, y: 0, js: RECOIT, html: "<p id=p>rien</p><img id=i alt=''>",
    manifeste: { ecoute: { "projet/piece": "document" } },
  });
  const [envoi, recu] = [cadre(page, "Envoi"), cadre(page, "Réception")];
  await expect(recu.locator("#p")).toHaveText("rien");
  const deposer = (bouton: string, vu: string) =>
    expect(async () => {
      await envoi.getByRole("button", { name: bouton }).click();
      await expect(recu.locator("#p")).toHaveText(vu, { timeout: 3000 });
    }).toPass();
  await deposer("Image", "carré.png true 40 30");
  await deposer("Gros", `gros.bin ${3 << 20} true 206 4`);
  await deposer("Page", "page.html text/plain; charset=utf-8 true");
});
