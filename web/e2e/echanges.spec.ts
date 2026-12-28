import { type FrameLocator, type Page, expect, test } from "@playwright/test";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { reglages, reglagesProjet } from "./rubriques";

// Les échanges standard entre cartes (docs/echanges.md) et l'essai d'une carte
// par un agent, dans le vrai Binome (outil essayer_carte, docs/cartes.md § 5).

test.use({ viewport: { width: 1600, height: 1000 } });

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
  /** L'agent appelle un outil ; rend son texte et son image. */
  return async (name: string, args: object = {}) => {
    const r = await page.request.post(`/api/projects/${projet.id}/mcp?agent=${projet.agents[0].id}`, {
      headers: entetes,
      timeout: 100_000,
      data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } },
    });
    const { content } = (await r.json()).result as { content: { text: string; data?: string }[] };
    return { texte: content[0].text, image: content[1]?.data };
  };
}

const idDe = (texte: string) => texte.match(/Carte (\S+) créée/)?.[1] ?? texte;
const cadre = (page: Page, titre: string): FrameLocator => page.frameLocator(`.element.carte iframe[title="${titre}"]`);

const seuil = (titre: string, x: number) => ({
  titre,
  x,
  y: 0,
  html: '<label>Seuil <input id="c" type="range" min="0" max="100" value="0"></label><p id="v">rien</p>',
  js: `const seuil = binome.canal("projet/seuil");
const montrer = (v) => { document.getElementById("v").textContent = "seuil " + v; };
seuil.surChangement((d) => { document.getElementById("c").value = d.valeur; montrer(d.valeur); });
document.getElementById("c").oninput = (e) => { seuil.ecrire({ valeur: Number(e.target.value) }); montrer(e.target.value); };`,
  manifeste: { publie: { "projet/seuil": "valeur" }, ecoute: { "projet/seuil": "valeur" } },
});

test("deux cartes partagent une valeur, se posent une question et montrent la même ligne choisie", async ({ page }) => {
  const outil = await nouveauProjet(page, "Échanges");
  await outil("creer_carte", seuil("Gauche", 0));
  await outil("creer_carte", seuil("Droite", 400));
  const [gauche, droite] = [cadre(page, "Gauche"), cadre(page, "Droite")];
  await expect(droite.locator("#v")).toHaveText("rien");

  // Un vrai glissement : la dernière valeur arrive, dans les deux sens.
  const curseur = (await gauche.locator("#c").boundingBox())!;
  await page.mouse.move(curseur.x + 5, curseur.y + curseur.height / 2);
  await page.mouse.down();
  await page.mouse.move(curseur.x + curseur.width - 2, curseur.y + curseur.height / 2, { steps: 25 });
  await page.mouse.up();
  await expect(droite.locator("#v")).toHaveText("seuil 100");
  await expect(gauche.locator("#v")).toHaveText("seuil 100");
  await droite.locator("#c").fill("40");
  await expect(gauche.locator("#v")).toHaveText("seuil 40");
  await expect(gauche.locator("#c")).toHaveValue("40");

  // Question et réponse, entre cartes puis depuis l'agent.
  await outil("creer_carte", {
    titre: "Calcul", x: 0, y: 300, html: "<p>Je calcule.</p>",
    js: 'binome.repondre("projet/somme", (d) => { if (d.a === null) throw new Error("il manque a"); return { valeur: d.a + d.b }; });',
    manifeste: { ecoute: ["projet/somme"] },
  });
  await outil("creer_carte", {
    titre: "Demande", x: 400, y: 300, html: '<button id="b">Demander</button><p id="r"></p>',
    js: `document.getElementById("b").onclick = async () => {
  const r = await binome.appeler("projet/somme", { a: 2, b: 3 });
  const e = await binome.appeler("projet/somme", { a: null }).catch((x) => x.message);
  document.getElementById("r").textContent = r.valeur + " / " + e;
};`,
    manifeste: { publie: ["projet/somme"] },
  });
  await expect(cadre(page, "Calcul").locator("p")).toHaveText("Je calcule.");
  // Chromium donne encore à la page un clic trop proche de l'affichage du cadre.
  await expect(async () => {
    await cadre(page, "Demande").locator("#b").click();
    await expect(cadre(page, "Demande").locator("#r")).toHaveText("5 / il manque a", { timeout: 1000 });
  }).toPass();
  expect((await outil("appeler_carte", { sujet: "projet/somme", donnees: { a: 20, b: 22 } })).texte).toBe('Réponse : {"valeur":42}');

  // Deux tableaux montrent la même ligne choisie.
  const lignes = { "ligne:1": { ordre: 1, valeurs: { nom: "R1, R2", valeur: "10k" } }, "ligne:2": { ordre: 2, valeurs: { nom: "C3", valeur: "1µ" } } };
  const pose = await outil("creer_carte", { modele: "tableau", titre: "Pièces", x: 800, y: 0, parametres: { publie: "projet/pieces" } });
  await outil("modifier_carte", { id: idDe(pose.texte), etat: lignes });
  await outil("creer_carte", { modele: "tableau", titre: "Copie", x: 800, y: 400, parametres: { ecoute: "projet/pieces" } });
  const [pieces, copie] = [cadre(page, "Pièces"), cadre(page, "Copie")];
  await expect(copie.locator("tbody tr")).toHaveCount(2);
  await expect(async () => {
    await pieces.getByLabel("Nom, ligne 2").click();
    await expect(copie.locator("tr.choisie")).toHaveText(/C3/, { timeout: 1000 });
  }).toPass();
  await copie.getByText("R1, R2").click();
  await expect(pieces.locator("tr.choisie").getByLabel("Nom, ligne 1")).toHaveValue("R1, R2");

  // Les réglages d'une carte disent à qui elle est reliée, et proposent les sujets.
  const c = page.locator(".element.carte").filter({ has: page.locator('iframe[title="Copie"]') });
  await c.hover();
  await c.getByRole("button", { name: "Réglages" }).click();
  const d = page.getByRole("dialog");
  await expect(d.locator(".echanges-carte li").filter({ hasText: "projet/pieces" })).toHaveText(/table.*Reçoit de Pièces/s);
  await expect(d.locator(".echanges-carte li").filter({ hasText: "projet/selection" })).toHaveText(/Partage avec Pièces/);
  await expect(d.locator('datalist option[value="projet/pieces"]')).toHaveText("table · publié par Pièces");
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `echanges-${test.info().project.name}.png`) });
});

test("un agent essaie une carte pour de vrai : gestes, image, erreurs et événements", async ({ page }) => {
  test.setTimeout(120_000);
  const outil = await nouveauProjet(page, "Essais");
  const essai = idDe(
    (
      await outil("creer_carte", {
        titre: "Compteur", x: 0, y: 0,
        html: `<button id="plus">Ajouter</button> <button id="casse">Casser</button>
<label>Nom <input id="nom"></label><label>Sorte <select id="sorte"><option>bleu</option><option>vert</option></select></label>
<div id="bloc" style="width:80px;height:40px;background:var(--accent-surface);touch-action:none"></div><p id="t">0</p>`,
        js: `const t = document.getElementById("t");
let n = binome.etat.lire("n") ?? 0;
const dire = () => { t.textContent = [n, document.getElementById("nom").value, document.getElementById("sorte").value].join(" | "); };
document.getElementById("plus").onclick = () => { n += 1; binome.etat.ecrire("n", n); binome.emettre("projet/compte", { valeur: n }); dire(); console.log("compte", n); };
document.getElementById("casse").onclick = () => { throw new Error("cassé exprès"); };
document.getElementById("nom").onkeydown = (e) => { if (e.key === "Enter") { t.textContent = "validé " + e.target.value; } };
const b = document.getElementById("bloc"); let x = null;
b.onpointerdown = (e) => { x = e.clientX; b.setPointerCapture(e.pointerId); };
b.onpointerup = (e) => { console.log("glissé de", e.clientX - x); };`,
        manifeste: { publie: { "projet/compte": "valeur" } },
      })
    ).texte,
  );
  const suiveur = idDe(
    (
      await outil("creer_carte", {
        titre: "Suiveur", x: 0, y: 400, html: '<p id="s">rien</p>',
        js: 'binome.ecouter("projet/compte", (d) => { document.getElementById("s").textContent = "vu " + d.valeur; });',
        manifeste: { ecoute: { "projet/compte": "valeur" } },
      })
    ).texte,
  );
  const { texte, image } = await outil("essayer_carte", {
    id: essai,
    avec: [suiveur],
    gestes: [
      { action: "cliquer", cible: "Ajouter" },
      { action: "double_cliquer", cible: "#plus" },
      { action: "ecrire", cible: "Nom", texte: "Zoé" },
      { action: "ecrire", cible: "Sorte", texte: "vert" },
      { action: "glisser", cible: "#bloc", dx: 60 },
      { action: "cliquer", cible: "Ajouter" },
      { action: "cliquer", cible: "Casser" },
      { action: "cliquer", cible: "Introuvable" },
      { action: "attendre", secondes: 5 },
    ],
  });
  expect(texte).toContain("Essai de la carte « Compteur »");
  expect(texte).toContain("7. cliquer : fait");
  expect(texte).toMatch(/8\. cliquer : raté, rien ne répond à « Introuvable »\. Dans la carte : button « Ajouter », button « Casser »/);
  expect(texte).toContain("Les gestes suivants n'ont pas été faits.");
  expect(texte).toMatch(/« Compteur » : .*cassé exprès/);
  expect(texte).toContain("compte 4");
  expect(texte).toContain("glissé de 60");
  expect(texte.match(/projet\/compte · projet · de carte « Compteur »/g)).toHaveLength(4);
  expect(texte).toContain("4 | Zoé | vert");
  const png = Buffer.from(image!, "base64");
  expect(png.subarray(1, 4).toString()).toBe("PNG");
  // Deux cartes de 360 × 240 l'une sous l'autre, avec leurs marges.
  expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([392, 528]);
  if (process.env.CAPTURES) writeFileSync(join(process.env.CAPTURES, `essai-${test.info().project.name}.png`), png);

  // L'essai a vraiment changé la carte : l'humain le voit, au nom de l'agent.
  await expect(cadre(page, "Suiveur").locator("#s")).toHaveText("vu 4");
  const nouveau = await outil("lire_carte", { id: essai });
  expect(nouveau.texte).toContain('"n":4');
  // L'erreur est dans la réponse de l'outil, pas dans un message de plus.
  await expect(page.getByText("a une erreur : ")).toHaveCount(0);
  // Une page d'essai n'est personne : aucun autre participant n'apparaît.
  await expect(page.locator(".cursor")).toHaveCount(0);

  const tel = await outil("essayer_carte", { id: essai, taille: "telephone", theme: "papier", gestes: [{ action: "ecrire", cible: "Nom", texte: "Léa" }, { action: "touche", texte: "Enter" }] });
  expect(tel.texte).toContain("validé Léa");
  const petit = Buffer.from(tel.image!, "base64");
  expect([petit.readUInt32BE(16), petit.readUInt32BE(20)]).toEqual([390, 844]);
  if (process.env.CAPTURES) writeFileSync(join(process.env.CAPTURES, `essai-tel-${test.info().project.name}.png`), petit);

  expect((await outil("essayer_carte", { id: "absente" })).texte).toContain("absente");
});

test("la consigne se récrit dans l'application ; un projet y ajoute la sienne", async ({ page }) => {
  await nouveauProjet(page, "Consigne");
  // Au projet : rien au départ, et le champ dit qu'il s'ajoute.
  await reglagesProjet(page, "Comportement");
  const projet = page.getByRole("dialog", { name: "Réglages du projet" });
  const ajout = page.getByRole("textbox", { name: "Consigne des agents (Projet)" });
  const ligne = projet.locator('[data-cle="agentGuidance"]');
  await expect(ajout).toHaveValue("");
  await expect(ligne).toContainText("S'ajoute à la consigne de l'application");
  await ajout.scrollIntoViewIfNeeded();
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `consigne-${test.info().project.name}.png`) });
  await ajout.fill("Réponds en une phrase.");
  await ajout.blur();
  await expect(ligne).toHaveAttribute("data-remplace", "true");
  await expect(ajout).toHaveValue("Réponds en une phrase.");
  // Vidé, le projet n'ajoute plus rien ; le texte de Binome n'y revient pas.
  await ajout.fill("");
  await ajout.blur();
  await expect(ligne).toHaveAttribute("data-remplace", "false");
  await expect(ajout).toHaveValue("");
  await projet.getByTitle("Fermer", { exact: true }).click();

  // À l'application, rien ne change : le texte de Binome, qu'on récrit et qu'on retrouve.
  await reglages(page, "Agents et modèles");
  const champ = page.getByRole("textbox", { name: "Consigne des agents" });
  await expect(champ).toHaveValue(/Travaille dans le vrai canevas de Binome/);
  await champ.fill("Réponds en une phrase.");
  await champ.blur();
  await expect(page.getByText("Texte modifié")).toBeVisible();
  await page.getByRole("button", { name: "Revenir au texte de Binome" }).click();
  await expect(champ).toHaveValue(/Travaille dans le vrai canevas de Binome/);
  await expect(page.getByText("Texte fourni par Binome")).toBeVisible();
});
