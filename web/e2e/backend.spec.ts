import { type Page, expect, test } from "@playwright/test";
import { join } from "node:path";

import { envoyer, entetes } from "./carte-code";

// Le back-end d'une carte (docs/back-end.md) : un agent l'écrit, la page l'appelle,
// ses erreurs et son journal se lisent, l'humain accorde ses droits. Le conteneur
// est faux (e2e/harnais/podman), pas le programme, ni la prise, ni les messages.

const PYTHON = `import binome

@binome.repondre_a("moyenne")
def moyenne(valeurs):
    print("reçu", len(valeurs), "valeurs", flush=True)
    return sum(valeurs) / len(valeurs)
`;
// Le bouton s'allume une fois écouté : un clic plus tôt se perdrait.
const PAGE = {
  titre: "Mesures",
  html: '<button id="calculer" disabled>Calculer</button> <output id="r">…</output>',
  js: `calculer.disabled = false; calculer.onclick = () => { r.value = "en cours"; binome.backend.appeler("moyenne", [2, 4, 9]).then((v) => { r.value = "moyenne " + v; }, (e) => { r.value = e.message; }); };`,
  x: 0,
  y: 0,
};

async function nouveauProjet(page: Page, nom: string) {
  const r = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...r, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}
/** Clique jusqu'à ce que la page de la carte l'entende : juste après son
 * chargement, Chrome donne parfois encore le clic à la page autour. Une réponse
 * qui ne vient pas, elle, reste un échec. */
async function calculer(page: Page) {
  const cadre = page.frameLocator(".element.carte iframe");
  await expect(async () => {
    await cadre.locator("#calculer").click();
    await expect(cadre.locator("#r")).not.toHaveText("…", { timeout: 1000 });
  }).toPass({ timeout: 15_000 });
}
const creer = (page: Page, args: object) => envoyer(page, `outil:json creer_carte ${JSON.stringify({ ...PAGE, ...args })}`);
async function photo(page: Page, nom: string) {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
}
/** Rien ne dépasse de la largeur de la fenêtre. */
const tient = (page: Page) =>
  expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);

// Un échec dit ce que la carte a demandé et reçu, et où en est son back-end :
// la page seule ne montre pas pourquoi une réponse ne vient pas.
const faits: string[] = [];
test.beforeEach(({ page }) => {
  faits.length = 0;
  const debut = Date.now();
  const noter = (quoi: string) => faits.push(`${Date.now() - debut} ms ${quoi}`);
  page.on("request", (r) => /\/backend|\/adresse/.test(r.url()) && noter(`${r.method()} ${new URL(r.url()).pathname} ${r.postData() ?? ""}`));
  page.on("response", async (r) => /\/backend|\/adresse/.test(r.url()) && noter(`${r.status()} ${(await r.text().catch(String)).slice(0, 400)}`));
  page.on("framenavigated", (f) => noter(`page ${f.url().split("#")[0]}`));
  page.on("console", (m) => noter(`console ${m.text()}`));
});
test.afterEach(async ({ page }) => {
  if (test.info().status === test.info().expectedStatus) return;
  const adresse = faits.join("\n").match(/\/api\/\S+\/backend/)?.[0];
  const etat = adresse ? await (await page.request.get(adresse, { headers: entetes })).text() : "aucune demande";
  console.log(`${faits.join("\n")}\nback-end : ${etat}`);
});

test.describe("sur un PC", () => {
  test.use({ viewport: { width: 1440, height: 1000 } });

  test("la page appelle le back-end ; l'éditeur le corrige, l'arrête et le relance", async ({ page }) => {
    await nouveauProjet(page, "Back-end");
    await creer(page, { backend: PYTHON, manifeste: { backend: { langage: "python" } } });
    const carte = page.locator(".element.carte");
    const cadre = page.frameLocator(".element.carte iframe");
    await calculer(page);
    // Son conteneur démarre : le premier de la suite prend son temps.
    await expect(cadre.locator("#r")).toHaveText("moyenne 5", { timeout: 20_000 });
    await expect(carte.getByRole("button", { name: /^Back-end/ })).toHaveCount(0);

    await page.getByRole("button", { name: "Code", exact: true }).click();
    const editeur = page.getByRole("dialog", { name: /Code de la carte/ });
    await editeur.getByRole("tab", { name: "Back-end" }).click();
    const etat = editeur.locator(".backend-etat");
    await expect(etat).toContainText("Back-end : en marche");
    await etat.getByRole("button", { name: "Relire le journal" }).click();
    await expect(etat.getByLabel("Journal du back-end")).toContainText("reçu 3 valeurs");
    await tient(page);
    await photo(page, "editeur-marche");

    await etat.getByRole("button", { name: "Arrêter" }).click();
    await expect(etat).toContainText("Back-end : arrêté");
    await etat.getByRole("button", { name: "Lancer" }).click();
    await expect(etat).toContainText("Back-end : en marche");

    const zone = editeur.locator(".zone-code[data-langue='backend'][data-pret] .cm-content");
    await zone.fill("import paquet_absent\n");
    await editeur.getByRole("button", { name: "Appliquer" }).click();
    const journal = etat.getByLabel("Journal du back-end");
    await expect(journal).toContainText("paquet_absent", { timeout: 15_000 });
    // Seulement le code de la carte, et la fin sous les yeux.
    await expect(journal).not.toContainText("lancer.py");
    await expect.poll(() => journal.evaluate((e) => e.scrollHeight - e.scrollTop - e.clientHeight)).toBeLessThan(2);
    await photo(page, "editeur-echec");
    await editeur.getByRole("button", { name: "Fermer", exact: true }).last().click();
    await carte.getByRole("button", { name: /^Back-end : (démarre|en échec)/ }).click();
    await expect(carte.locator(".backend-etat")).toContainText("ModuleNotFoundError");
    await photo(page, "carte-echec");
  });

  test("une carte sans back-end en commence un, dans la page de l'éditeur", async ({ page }) => {
    await nouveauProjet(page, "Départ");
    await creer(page, { js: 'binome.backend.appeler("calculer", { valeur: 21 }).then((v) => { r.value = v; }, (e) => { r.value = e.message; });' });
    const cadre = page.frameLocator(".element.carte iframe");
    await expect(cadre.locator("#r")).toContainText("n'a pas de back-end");
    await page.getByRole("button", { name: "Code", exact: true }).click();
    const editeur = page.getByRole("dialog", { name: /Code de la carte/ });
    await editeur.getByRole("tab", { name: "Back-end" }).click();
    await photo(page, "editeur-depart");
    await editeur.getByRole("button", { name: "En JavaScript" }).click();
    await expect(editeur.locator(".zone-code[data-langue='backend'][data-pret] .cm-content")).toContainText("repondreA");
    await editeur.getByRole("button", { name: "Appliquer" }).click();
    await expect(cadre.locator("#r")).toHaveText("42", { timeout: 15_000 });
    await expect(editeur.locator(".backend-etat")).toContainText("Back-end : en marche");
  });

  test("lire le projet demande l'accord de l'humain", async ({ page }) => {
    await nouveauProjet(page, "Droits");
    await creer(page, { backend: PYTHON, manifeste: { backend: { langage: "python", projet: "lire" } } });
    const carte = page.locator(".element.carte");
    await carte.getByRole("button", { name: "Back-end : attend ton accord" }).click();
    await expect(carte.locator(".backend-etat")).toContainText("La demande t'attend dans la conversation.");
    await photo(page, "carte-accord");
    await page.getByRole("button", { name: "Autoriser", exact: true }).first().click();
    await expect(carte.getByRole("button", { name: /^Back-end/ })).toHaveCount(0);
    await calculer(page);
    await expect(page.frameLocator(".element.carte iframe").locator("#r")).toHaveText("moyenne 5");
  });
});

test.describe("sur un téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la carte, son erreur et l'éditeur tiennent dans la largeur", async ({ page }) => {
    await nouveauProjet(page, "Poche");
    await creer(page, { backend: "import paquet_absent_au_nom_assez_long_pour_deborder", manifeste: { backend: { langage: "python" } } });
    await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
    await page.locator(".liste-cartes li").filter({ hasText: "Mesures" }).getByRole("button").first().tap();
    const carte = page.getByRole("main", { name: "Carte ouverte" });
    await carte.getByRole("button", { name: /^Back-end : (démarre|en échec)/ }).tap();
    await expect(carte.locator(".backend-etat")).toContainText("ModuleNotFoundError", { timeout: 15_000 });
    await tient(page);
    await photo(page, "telephone-echec");
    await carte.getByRole("button", { name: "Ouvrir le code" }).tap();
    const editeur = page.getByRole("dialog", { name: /Code de la carte/ });
    await editeur.getByRole("tab", { name: "Back-end" }).tap();
    await expect(editeur.locator(".backend-etat")).toContainText("ModuleNotFoundError");
    await tient(page);
    await photo(page, "telephone-editeur");
  });
});
