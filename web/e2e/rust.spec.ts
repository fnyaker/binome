import { type Page, expect, test } from "@playwright/test";
import { join } from "node:path";

import { reglages, rubrique } from "./rubriques";

// Du Rust dans les cartes et les flux (docs/rust.md) : les modèles livrés
// tournent sans rien compiler ; une erreur se lit dans la carte, qui garde son
// dernier module ; une étape de flux passe par le compilateur. Le compilateur
// est faux (e2e/harnais/rust/cargo), pas le script qui le lance.

const entetes = { "x-binome-token": "e2e" };

async function nouveauProjet(page: Page, nom: string) {
  const r = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...r, defaultHarness: "opencode", rustCrates: [] } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}
async function poser(page: Page, nom: string) {
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: `Poser ${nom}`, exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
}
/** L'agent (faux harness) appelle un outil. */
async function outil(page: Page, nom: string, args: unknown) {
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json ${nom} ${JSON.stringify(args)}`);
  await page.locator('button[aria-label="Envoyer"]').click();
}
async function photo(page: Page, nom: string) {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
}
/** Rien ne dépasse de la largeur de la fenêtre. */
const tient = (page: Page) =>
  expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);

const RUST = (corps: string) => `use binome::Json;\n\nfn premiers(entree: Json) -> f64 {\n    ${corps}\n}\n\nbinome::exporter!(premiers);\n`;

test.describe("sur un PC", () => {
  test.use({ viewport: { width: 1440, height: 1000 } });

  test("le modèle thermique calcule tout de suite, sans rien compiler", async ({ page }) => {
    await nouveauProjet(page, "Thermique");
    await poser(page, "Thermique");
    const carte = page.locator(".element.carte");
    const cadre = page.frameLocator(".element.carte iframe");
    await expect(cadre.locator("#lecture")).toContainText("max 25,0 °C");
    await cadre.getByRole("button", { name: "Ajouter une source" }).click();
    await cadre.locator("#vitesse").selectOption("60");
    await cadre.getByRole("button", { name: "Lancer" }).click();
    await expect(cadre.locator("#lecture")).toContainText(/max [3-9]\d,\d °C/, { timeout: 15_000 });
    await expect(carte.locator(".carte-marque")).toHaveCount(0);
    await expect(cadre.locator("#erreur")).toBeHidden();
    await photo(page, "thermique");
  });

  test("une erreur se lit dans la carte, qui garde son module ; on corrige et on compile encore", async ({ page }) => {
    await nouveauProjet(page, "Rust vierge");
    await poser(page, "Rust (vierge)");
    const carte = page.locator(".element.carte");
    const cadre = page.frameLocator(".element.carte iframe");
    await expect(cadre.locator("#reponse")).toContainText("78 498 nombres premiers");

    await page.getByRole("button", { name: "Code", exact: true }).click();
    const editeur = page.getByRole("dialog", { name: /Code de la carte/ });
    await editeur.getByRole("tab", { name: "Rust" }).click();
    const zone = editeur.locator(".zone-code[data-langue='rust'][data-pret] .cm-content");
    await expect(zone).toContainText("exporter!");
    await zone.fill(RUST('let FAUTE = "3";'));
    await editeur.getByRole("button", { name: "Appliquer" }).click();
    const etat = editeur.locator(".rust-etat");
    await expect(etat).toContainText("lib.rs, ligne 4, colonne 5");
    await expect(etat).toContainText("mismatched types");
    await expect(etat).toContainText("la carte garde le dernier module qui marchait");
    // L'erreur mène à sa ligne.
    await etat.getByRole("button", { name: "lib.rs, ligne 4, colonne 5" }).click();
    await expect(editeur.locator(".zone-code[data-langue='rust'] .cm-activeLine")).toContainText("FAUTE");
    await tient(page);
    await photo(page, "editeur-erreur");
    await editeur.getByRole("button", { name: "Fermer", exact: true }).last().click();

    // Dans la carte aussi, et elle calcule encore.
    await expect(cadre.locator("#reponse")).toContainText("nombres premiers");
    await carte.getByRole("button", { name: "Rust : 1 erreur" }).click();
    await expect(carte.locator(".rust-etat")).toContainText("lib.rs, ligne 4, colonne 5");
    await photo(page, "carte-erreur");
    await carte.getByRole("button", { name: "Compiler encore" }).click();
    await expect(carte.getByRole("button", { name: "Rust : 1 erreur" })).toBeVisible();

    await carte.getByRole("button", { name: "Ouvrir le code" }).click();
    await editeur.getByRole("tab", { name: "Rust" }).click();
    await zone.fill(RUST("// LENT\n    3.0"));
    await editeur.getByRole("button", { name: "Appliquer" }).click();
    await expect(editeur.locator(".rust-etat")).toContainText("se compile");
    await expect(editeur.locator(".rust-etat")).toHaveCount(0);
    await editeur.getByRole("button", { name: "Fermer", exact: true }).last().click();
    await expect(carte.locator(".carte-marque")).toHaveText(["Modifiée"]);
    await expect(cadre.locator("#reponse")).toContainText("nombres premiers");
  });

  test("un agent écrit une carte en Rust ; une crate se permet dans les Réglages", async ({ page }) => {
    await nouveauProjet(page, "Crates");
    await outil(page, "creer_carte", {
      titre: "Calcul",
      html: '<p id="r">…</p>',
      js: "binome.rust().then((m) => { r.textContent = m.premiers({ limite: 10 }).combien + ' premiers'; }, (e) => { r.textContent = e.message; });",
      rust: RUST("4.0"),
      manifeste: { crates: ["glam"] },
      x: 0,
      y: 0,
    });
    const carte = page.locator(".element.carte");
    const cadre = page.frameLocator(".element.carte iframe");
    await carte.getByRole("button", { name: "Rust : pas compilé" }).click();
    await expect(carte.locator(".rust-etat")).toContainText("« glam » n'est pas permise");
    await photo(page, "crate-refusee");

    // La recherche des Réglages y mène.
    const fenetre = await reglages(page, "Cartes");
    await fenetre.getByLabel("Chercher un réglage").fill("crate");
    await expect(fenetre.getByText("Crates permises").first()).toBeVisible();
    await photo(page, "recherche");
    await fenetre.getByLabel("Chercher un réglage").fill("");
    await fenetre.getByRole("tab", { name: "Cartes", exact: true }).click();
    await fenetre.getByRole("checkbox", { name: /glam/ }).check();
    await expect
      .poll(async () => (await (await page.request.get("/api/settings", { headers: entetes })).json()).rustCrates.join())
      .toMatch(/^glam@/);
    await fenetre.getByText("Crates permises").first().scrollIntoViewIfNeeded();
    await photo(page, "reglages-crates");
    await page.keyboard.press("Escape");
    await carte.getByRole("button", { name: "Compiler encore" }).click();
    await expect(cadre.locator("#r")).toHaveText("4 premiers");
    await expect(carte.locator(".carte-marque")).toHaveCount(0);
  });

  test("une étape de flux en Rust se compile, et son erreur est celle de l'étape", async ({ page }) => {
    await nouveauProjet(page, "Flux Rust");
    await outil(page, "creer_flux", {
      flux: {
        nom: "Compter",
        noeuds: [
          { nom: "Départ", sorte: "depart", params: { declencheurs: [{ genre: "outil" }] } },
          { nom: "Calcul", sorte: "script", params: { langage: "shell", code: "echo 1" } },
        ],
        liens: [{ de: "Départ", vers: "Calcul" }],
      },
    });
    await page.getByRole("group", { name: "Flux à relire" }).getByRole("button", { name: "Relire" }).click();
    const carte = page.locator(".element.carte").first();
    await carte.getByRole("button", { name: "Valider" }).click();
    const calcul = carte.locator(".flux-etape").filter({ hasText: "Calcul" });
    await calcul.click();
    await carte.getByLabel("Langage").selectOption("rust");
    await expect(carte.getByRole("group", { name: "Crates du module" })).toContainText("aucune n'est permise");
    await expect(carte.getByLabel("Dossier")).toHaveCount(0);
    // Une erreur du compilateur est l'erreur de l'étape.
    await carte.getByLabel("Code").fill("fn main() {\n    FAUTE\n}\n");
    await expect(carte.getByText("Prêt", { exact: true })).toBeVisible();
    await photo(page, "flux-rust");
    await carte.getByRole("button", { name: "Lancer", exact: true }).click();
    await expect(calcul).toHaveAttribute("data-etat", "echouee", { timeout: 20_000 });
    await calcul.click();
    await expect(carte.getByRole("complementary", { name: "Détail" })).toContainText("mismatched types");
    await photo(page, "flux-rust-erreur");
  });
});

test.describe("sur un téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la carte, son erreur et les crates tiennent dans la largeur", async ({ page }) => {
    await nouveauProjet(page, "Rust au téléphone");
    await outil(page, "creer_carte", { titre: "Calcul", html: "<p>…</p>", rust: RUST('let FAUTE = "3";') });
    await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
    await page.locator(".liste-cartes li").filter({ hasText: "Calcul" }).getByRole("button").first().tap();
    const carte = page.getByRole("main", { name: "Carte ouverte" });
    await carte.getByRole("button", { name: "Rust : 1 erreur" }).tap();
    await expect(carte.locator(".rust-etat")).toContainText("lib.rs, ligne 4, colonne 5");
    await tient(page);
    await photo(page, "telephone-erreur");
    await carte.getByRole("button", { name: "Ouvrir le code" }).tap();
    const editeur = page.getByRole("dialog", { name: /Code de la carte/ });
    await editeur.getByRole("tab", { name: "Rust" }).tap();
    await expect(editeur.locator(".rust-etat")).toContainText("mismatched types");
    await tient(page);
    await photo(page, "telephone-editeur");
    await editeur.getByRole("button", { name: "Fermer", exact: true }).last().tap();
    await page.getByRole("button", { name: "Retour à la liste" }).tap();
    await page.getByRole("button", { name: "Ouvrir le panneau du projet" }).tap();
    await page.locator(".sidebar").getByRole("button", { name: "Réglages", exact: true }).tap();
    const fenetre = page.getByRole("dialog", { name: "Réglages", exact: true });
    await rubrique(fenetre, "Cartes");
    await fenetre.getByText("Crates permises").first().scrollIntoViewIfNeeded();
    await expect(fenetre.getByRole("checkbox", { name: /glam/ })).toBeVisible();
    await tient(page);
    await photo(page, "telephone-crates");
  });
});
