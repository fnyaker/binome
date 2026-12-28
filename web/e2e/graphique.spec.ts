import { type Locator, type Page, devices, expect, test } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { reglages } from "./rubriques";

// Applications à fenêtre et services (docs/apercu.md § 4, docs/services.md) :
// leur écran et leurs conteneurs sont faux (e2e/harnais/faux-ecran.mjs et
// faux-compose.mjs), tout le reste est vrai.

test.use({ viewport: { width: 1440, height: 900 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;
/** Un port à soi, que les services ouvrent sur ce PC. */
const PORT_SERVICE = Number(process.env.BINOME_E2E_PORT || 7171) + 4;

async function photo(page: Page, nom: string) {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
}

/** Les projets du test : leurs services tourneraient encore au suivant, et
 * garderaient leur port, même si le test échoue. */
const ouverts: string[] = [];
test.afterEach(async ({ page }) => {
  for (const id of ouverts.splice(0)) await page.request.post(`/api/projects/${id}/recettes/montrer/arreter`, { headers: entetes, data: {} });
});

interface Projet {
  id: string;
  carte: Locator;
  chemin: (nom: string) => string;
  ecrire: (nom: string, contenu: string) => void;
  recettes: (r: Record<string, unknown>) => void;
}

/** Un projet neuf, avec ces recettes et une carte Aperçu. */
async function projet(page: Page, nom: string, recettes: Record<string, unknown>, fichiers: Record<string, string> = {}): Promise<Projet> {
  const actuels = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...actuels, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const id = projets.find((x: { name: string }) => x.name === nom).id;
  ouverts.push(id);
  const chemin = (f: string) => join(DATA, id, "espace-agents", f);
  const ecrire = (f: string, contenu: string) => {
    mkdirSync(dirname(chemin(f)), { recursive: true });
    writeFileSync(chemin(f), contenu);
  };
  const donner = (r: Record<string, unknown>) => ecrire(".binome/recettes.json", JSON.stringify({ version: 1, recettes: r }));
  for (const [f, contenu] of Object.entries(fichiers)) ecrire(f, contenu);
  donner(recettes);
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: "Poser Aperçu", exact: true }).click();
  return { id, carte: page.locator(".element.carte").first(), chemin, ecrire, recettes: donner };
}

const etat = (carte: Locator) => carte.locator(".carte-marques [role=status]");

test("une application à fenêtre se voit et se pilote dans la carte", async ({ page }) => {
  const p = await projet(page, "Fenêtre", { montrer: { commande: "echo ouverture; exec sleep 300", ecran: true, recharge: "main" } });
  await expect(p.carte).toContainText("Sa fenêtre s'affiche dans cette carte");
  await p.carte.getByRole("button", { name: "Lancer l'application" }).click();
  await expect(p.carte).toContainText("L'application démarre");
  p.ecrire("fenetre", "");
  await expect(etat(p.carte)).toHaveText("En marche");
  const toile = page.frameLocator(".apercu-page").locator("#ecran canvas");
  await expect(toile).toBeVisible();
  const recu = () => (existsSync(p.chemin("evenements")) ? readFileSync(p.chemin("evenements"), "utf8") : "");
  // L'écran prend la taille de la carte.
  await expect.poll(recu).toMatch(/taille \d+ \d+/);

  await toile.click({ position: { x: 90, y: 90 } });
  await expect.poll(recu).toMatch(/souris \d+ \d+/);
  // La touche « é » d'un clavier français.
  await toile.dispatchEvent("keydown", { key: "é", code: "Digit2", bubbles: true });
  await toile.dispatchEvent("keyup", { key: "é", code: "Digit2", bubbles: true });
  await page.keyboard.type("!");
  // XK_eacute et XK_exclam.
  await expect.poll(recu).toContain("touche e9");
  await expect.poll(recu).toContain("touche 21");
  await photo(page, "fenetre");

  const tailles = () => recu().split("\n").filter((l) => l.startsWith("taille")).length;
  const avant = tailles();
  await p.carte.getByRole("button", { name: "Téléphone" }).click();
  await expect.poll(tailles).toBeGreaterThan(avant);

  // Fermée, l'application tourne encore : l'écran le dit.
  rmSync(p.chemin("fenetre"));
  await expect(page.frameLocator(".apercu-page").locator("body")).toContainText("Aucune fenêtre ouverte : l'application tourne toujours.");
  await photo(page, "fenetre-fermee");
  await p.carte.getByRole("button", { name: "Arrêter", exact: true }).click();
  await expect(p.carte).toContainText("L'application ne tourne pas.");
});

test("sans fenêtre ou sans écran, la carte dit quoi faire", async ({ page }) => {
  const p = await projet(page, "Sans fenêtre", { montrer: { commande: "exec sleep 300", ecran: true, delai: 1 } });
  await p.carte.getByRole("button", { name: "Lancer l'application" }).click();
  await expect(p.carte).toContainText("Aucune fenêtre en 1 s : l'application en ouvre-t-elle une ?");

  p.recettes({ montrer: { commande: "echo adieu; exit 4", ecran: true, delai: 30 } });
  await p.carte.getByRole("button", { name: "Lancer l'application" }).click();
  await expect(p.carte).toContainText("adieu");
  await expect(p.carte).toContainText("code 4");

  p.ecrire("sans-ecran", "");
  await p.carte.getByRole("button", { name: "Lancer l'application" }).click();
  await expect(p.carte).toContainText("tigervnc-standalone-server");
  await photo(page, "paquets-manquants");
});

const COMPOSE = `services:
  base:
    image: postgres:17
    volumes: ["donnees:/var/lib/postgresql/data"]
  site:
    build: .
    ports: ["${PORT_SERVICE}:8000"]
volumes: { donnees: {} }
`;

test("les services se lancent, se lisent et s'arrêtent depuis la carte", async ({ page }) => {
  const p = await projet(
    page,
    "Services",
    { montrer: { compose: "compose.yaml" }, donnees: { commande: "echo rempli > rempli" } },
    { "compose.yaml": "services: { base: { image: x, privileged: true, network_mode: host, volumes: ['/etc:/a'] } }" },
  );
  // Un fichier dangereux est refusé, chaque raison dite.
  const refus = p.carte.locator(".apercu-refus");
  for (const raison of ["privileged", "network_mode", "/etc"]) await expect(refus).toContainText(raison);
  await photo(page, "services-refuses");

  p.ecrire("compose.yaml", COMPOSE);
  await p.carte.getByRole("button", { name: "Lancer les services" }).click();
  const site = page.frameLocator(".apercu-page");
  await expect(site.locator("h1")).toHaveText("Boutique d'essai");
  await p.carte.getByRole("button", { name: "Recettes", exact: true }).click();
  // Au clavier : ce qui s'ouvre ici prend la place de la page montrée, et sur une
  // machine lente la souris vise encore l'image d'avant, donc cette page.
  await p.carte.getByRole("button", { name: "Services de montrer" }).press("Enter");
  const services = p.carte.getByRole("region", { name: "Services du projet" });
  await expect(services.getByRole("listitem")).toHaveCount(2);
  await expect(services).toContainText(`127.0.0.1:${PORT_SERVICE}`);
  // Relus toutes les deux secondes, ils gardent leurs lignes : ni clic perdu, ni focus.
  const relus = () => page.waitForResponse((r) => r.url().includes("/services"));
  const duJournal = services.getByRole("button", { name: "Journal du service base" });
  await duJournal.focus();
  await relus();
  await relus();
  await expect(duJournal).toBeFocused();
  await duJournal.press("Enter");
  await expect(services.locator(".apercu-journal")).toContainText("journal de binome-");
  await photo(page, "services");

  // Effacer demande un oui, et rien ne s'efface sans lui.
  await services.getByRole("button", { name: "Effacer les données d'essai" }).press("Enter");
  const oui = page.getByRole("dialog", { name: "Effacer les données d'essai ?" });
  await expect(oui.getByRole("button", { name: "Annuler" })).toBeFocused();
  await photo(page, "effacer");
  await oui.getByRole("button", { name: "Annuler" }).press("Enter");
  expect(existsSync(p.chemin("rempli"))).toBe(false);
  await services.getByRole("button", { name: "Effacer les données d'essai" }).press("Enter");
  await oui.getByRole("button", { name: "Effacer", exact: true }).press("Enter");
  await expect(p.carte.locator(".apercu-remise")).toContainText("Volumes effacés : 1.");
  expect(existsSync(p.chemin("rempli"))).toBe(true);

  await p.carte.getByRole("button", { name: "Arrêter", exact: true }).click();
  await expect(p.carte).toContainText("Les services ne tournent pas.");
});

test("les données d'essai d'une application seule se remettent à zéro après un oui", async ({ page }) => {
  const p = await projet(page, "Données", { montrer: { commande: "exec sleep 300", ecran: true }, donnees: { commande: "echo x >> remis" } });
  await p.carte.getByRole("button", { name: "Recettes", exact: true }).click();
  await p.carte.getByRole("button", { name: "Remettre les données d'essai à zéro" }).click();
  const oui = page.getByRole("dialog", { name: "Effacer les données d'essai ?" });
  await expect(oui).toContainText("La recette « donnees » du projet s'exécute");
  expect(existsSync(p.chemin("remis"))).toBe(false);
  await oui.getByRole("button", { name: "Effacer", exact: true }).click();
  await expect(p.carte.locator(".apercu-remise")).toContainText("« donnees » a réussi");
  expect(existsSync(p.chemin("remis"))).toBe(true);
});

test("un flux fabrique, déploie, puis demande l'avis", async ({ page }) => {
  await projet(page, "Déploiement", { montrer: { compose: "compose.yaml" } }, { "compose.yaml": COMPOSE });
  await page.locator(".element.carte").first().getByRole("button", { name: "Supprimer", exact: true }).click();
  await page.getByRole("button", { name: "+ Flux", exact: true }).click();
  const carte = page.locator(".element.carte");
  await carte.getByRole("button", { name: /^Déployer puis demander l'avis/ }).click();
  await expect(carte.getByText("Prêt", { exact: true })).toBeVisible();

  // Les morceaux se posent aussi un par un, réglés selon ce qui précède.
  await carte.getByRole("button", { name: "Étape", exact: true }).click();
  const choix = carte.getByRole("complementary", { name: "Ajouter une étape" });
  await choix.getByRole("button", { name: /^Fabriquer les images/ }).scrollIntoViewIfNeeded();
  await photo(page, "flux-morceaux");
  await choix.getByRole("button", { name: /^Déployer sur ce PC/ }).click();
  await expect(carte.getByLabel("Langage")).toHaveValue("services");
  await carte.getByLabel("Relier « Ensuite »").selectOption("Demander l'avis");
  await expect(carte.getByLabel("Aperçu à regarder")).toHaveValue("{{ deployer-2.sortie.recette }}");
  await photo(page, "flux-avis");
  for (let i = 0; i < 2; i++) await page.getByRole("button", { name: "Annuler", exact: true }).click();

  await carte.getByRole("button", { name: "Lancer", exact: true }).click();
  const fil = page.locator("aside.chat-panel");
  const question = fil.getByRole("group", { name: "Question du flux Déployer puis demander l'avis" });
  await expect(question).toContainText("Lancer « montrer » ?");
  await expect(question).toContainText("base (postgres:17), site (fabriqué ici)");
  await photo(page, "flux-accord");
  await question.getByRole("button", { name: "Accepter" }).click();
  await expect(question).toContainText("Le résultat te va ?");
  await question.getByRole("button", { name: "Voir l'aperçu" }).click();
  await expect(page.frameLocator(".apercu-page").locator("h1")).toHaveText("Boutique d'essai");
  await photo(page, "flux-demande-avis");
  await question.getByRole("button", { name: "Accepter" }).click();
  await expect(question).toHaveCount(0);
});

test("au pouce, la fenêtre et les services tiennent dans l'écran", async ({ page, browser, colorScheme, baseURL }) => {
  const p = await projet(page, "Pouce graphique", { montrer: { commande: "exec sleep 300", ecran: true, recharge: "main" } }, { fenetre: "" });
  await p.carte.getByRole("button", { name: "Lancer l'application" }).click();
  await expect(etat(p.carte)).toHaveText("En marche");
  const { defaultBrowserType: _, ...telephone } = devices["iPhone 13"];
  // Densité 1 : l'émulation n'applique pas toujours les autres à un cadre d'une
  // autre origine, qui se dessine alors au tiers et fait viser à côté.
  const contexte = await browser.newContext({ ...telephone, viewport: { width: 390, height: 844 }, deviceScaleFactor: 1, colorScheme: colorScheme!, baseURL: baseURL! });
  const pouce = await contexte.newPage();
  await pouce.goto("/#token=e2e");
  await pouce.getByRole("button", { name: /Pouce graphique/ }).first().tap();
  await pouce.getByRole("tab", { name: "Cartes" }).tap();
  await pouce.locator(".liste-cartes").getByRole("button", { name: /Aperçu/ }).first().tap();
  const carte = pouce.locator(".carte-ouverte");
  await expect(pouce.frameLocator(".apercu-page").locator("#ecran canvas")).toBeVisible();
  const deborde = () => pouce.evaluate(() => document.documentElement.scrollWidth > innerWidth);
  expect(await deborde()).toBe(false);
  // Le clavier du téléphone n'envoie pas de touches : son texte en devient.
  // Playwright vise à côté dans un cadre réduit : le point se calcule d'ici.
  const cadre = (await pouce.locator(".apercu-page").boundingBox())!;
  const clavier = pouce.frameLocator(".apercu-page").getByRole("button", { name: "Clavier" });
  const [x, y] = await clavier.evaluate((b) => {
    const r = b.getBoundingClientRect();
    return [(r.x + r.width / 2) / innerWidth, (r.y + r.height / 2) / innerHeight];
  });
  await pouce.touchscreen.tap(cadre.x + x * cadre.width, cadre.y + y * cadre.height);
  const saisie = pouce.frameLocator(".apercu-page").getByLabel("Écrire dans l'application");
  await expect(saisie).toBeFocused();
  await saisie.fill("été");
  await expect.poll(() => readFileSync(p.chemin("evenements"), "utf8")).toMatch(/touche e9\ntouche 74\ntouche e9/);
  await photo(pouce, "telephone-fenetre");

  await carte.getByRole("button", { name: "Arrêter", exact: true }).click();
  p.ecrire("compose.yaml", COMPOSE.replace(`${PORT_SERVICE}:8000`, "5432"));
  p.recettes({ montrer: { compose: "compose.yaml" }, donnees: { commande: "true" } });
  await carte.getByRole("button", { name: "Lancer les services" }).click();
  await expect(etat(carte)).toHaveText("En marche");
  await carte.getByRole("button", { name: "Recettes", exact: true }).click();
  await carte.getByRole("button", { name: "Services de montrer" }).click();
  await expect(carte.getByRole("region", { name: "Services du projet" })).toContainText("postgres:17");
  expect(await deborde()).toBe(false);
  await photo(pouce, "telephone-services");
  await contexte.close();
});

test("les réglages se trouvent en cherchant", async ({ page }) => {
  await page.goto("/#token=e2e");
  const fenetre = await reglages(page, "Général");
  const recherche = fenetre.getByLabel("Chercher un réglage");
  for (const [mot, nom] of [["wayland", "Applications à fenêtre"], ["imbriqué", "Podman dans les conteneurs"]]) {
    await recherche.fill(mot);
    await recherche.press("Enter");
    await expect(fenetre.getByLabel(nom, { exact: true })).toBeFocused();
  }
  // Coupé d'office, l'un comme l'autre.
  await expect(fenetre.getByLabel("Podman dans les conteneurs", { exact: true })).not.toBeChecked();
  await expect(fenetre.getByLabel("Applications à fenêtre", { exact: true })).toHaveValue("card");
  await photo(page, "reglages");
});
