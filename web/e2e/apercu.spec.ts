import { type Page, expect, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

// Les recettes et la carte Aperçu (docs/apercu.md) : l'application du projet
// tourne dans le (faux) conteneur, sans réseau, et se montre dans une carte.

test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;
/** Un port à soi, pour une application qui écrit le sien en dur. */
const PORT_APPLI = Number(process.env.BINOME_E2E_PORT || 7171) + 3;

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
  mesurer(); setInterval(mesurer, 100);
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
  const etat = carte.locator(".carte-marques [role=status]");
  // Pas encore de recettes : Binome les propose d'après le projet.
  await expect(carte).toContainText("Binome a reconnu une application");
  await carte.getByRole("button", { name: "Recettes", exact: true }).click();
  await carte.getByRole("button", { name: "Utiliser ces recettes" }).click();
  await carte.getByRole("button", { name: "Recettes", exact: true }).click();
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
  await expect(etat).toHaveText("En marche");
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
  await carte.getByRole("button", { name: "Recettes", exact: true }).click();
  await carte.getByRole("button", { name: "Lancer verifier" }).click();
  const ligne = carte.getByRole("listitem").filter({ hasText: "Relire le code" });
  await expect(ligne).toContainText("Échouée");
  await carte.getByRole("button", { name: "Journal de verifier" }).click();
  await expect(carte.locator(".apercu-journal")).toContainText("tout va bien");
  await carte.getByRole("button", { name: "Recettes", exact: true }).click();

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
  await expect(etat).toHaveText("Arrêtée");
  await expect(carte.getByRole("button", { name: "Lancer l'application" })).toBeVisible();
});

/** Un projet neuf avec sa carte Aperçu, et de quoi écrire dans son dossier. */
async function apercuDans(page: Page, nom: string) {
  const id = await nouveauProjet(page, nom);
  const travail = join(DATA, id, "espace-agents");
  const ecrire = (fichier: string, contenu: string) => {
    mkdirSync(dirname(join(travail, fichier)), { recursive: true });
    writeFileSync(join(travail, fichier), contenu);
  };
  await page.getByRole("button", { name: "+ Modèle" }).click();
  await page.getByRole("button", { name: "Poser Aperçu", exact: true }).click();
  return { id, ecrire, carte: page.locator(".element.carte"), fil: page.locator(".chat-panel") };
}

test("un projet vide dit toujours quoi faire ensuite", async ({ page }) => {
  const { carte, ecrire, fil } = await apercuDans(page, "Aperçu vide");
  await expect(carte).toContainText("Rien à montrer pour l'instant");
  await carte.getByRole("button", { name: "Demander à Assistant" }).click();
  await expect(fil.locator('article[data-author-kind="human"]')).toContainText("Écris la recette « montrer »");
  await expect(carte).toContainText("Demandé à Assistant, dans le fil.");

  // Une commande donnée à la main, qui rate : l'erreur, et de quoi continuer.
  await carte.getByRole("button", { name: "Donner une commande" }).click();
  await carte.getByLabel("Commande qui lance l'application").fill("echo 'Error: raté' >&2; exit 2");
  await carte.getByRole("button", { name: "Enregistrer et lancer" }).click();
  await expect(carte).toContainText("L'application s'est arrêtée (code 2).");
  await carte.getByRole("button", { name: "Demander à Assistant de corriger" }).click();
  await expect(fil.locator('article[data-author-kind="human"]').last()).toContainText("Error: raté");

  // Une application qui n'écoute pas $PORT : Binome lit le port qu'elle annonce.
  ecrire("s.js", `require("http").createServer((q, r) => r.end("en dur")).listen(${PORT_APPLI}, "127.0.0.1", () => console.log("http://localhost:${PORT_APPLI}"));`);
  await carte.getByRole("button", { name: "Changer la commande" }).click();
  await carte.getByLabel("Commande qui lance l'application").fill("exec node s.js");
  await carte.getByRole("button", { name: "Enregistrer et lancer" }).click();
  await expect(carte.locator(".apercu-debut")).toContainText(`localhost:${PORT_APPLI}`);
  await carte.getByRole("button", { name: `Montrer le port ${PORT_APPLI}` }).click({ timeout: 15_000 });
  await expect(page.frameLocator(".apercu-page").locator("body")).toHaveText("en dur");
  await carte.getByRole("button", { name: "Arrêter", exact: true }).click();

  // Des recettes illisibles se disent, et se corrigent.
  ecrire(".binome/recettes.json", "{");
  await expect(carte).toContainText("Binome ne peut pas lire les recettes du projet.");
  await expect(carte.getByRole("button", { name: "Demander à Assistant de corriger" })).toBeVisible();
});

test("l'agent demande un avis, l'humain répond dans la carte avec une capture", async ({ page }) => {
  const { id, carte, ecrire, fil } = await apercuDans(page, "Avis");
  // La page apparaît dans un sous-dossier pendant que la carte est ouverte.
  ecrire("site/index.html", "<h1>Bonjour</h1>");
  await carte.getByRole("button", { name: "Montrer site" }).click();
  await expect(page.frameLocator(".apercu-page").locator("h1")).toHaveText("Bonjour");
  const avis = carte.getByRole("region", { name: "Ton avis" });

  await page.locator('textarea[aria-label="Message"]').fill('outil:json demander_avis {"question":"Le titre va ?"}');
  await page.getByRole("button", { name: "Envoyer", exact: true }).click();
  await expect(avis).toContainText("Assistant demande ton avis. Le titre va ?");

  // La carte est hors champ : la demande se voit quand même, et y ramène.
  const attendu = fil.getByRole("group", { name: "Avis demandé" });
  const vue = (await page.locator(".viewport").boundingBox())!;
  await page.mouse.move(vue.x + 8, vue.y + 8);
  await page.mouse.down();
  await page.mouse.move(vue.x + 8, vue.y + vue.height * 3);
  await page.mouse.up();
  await expect(carte).not.toBeInViewport();
  await page.getByRole("button", { name: "Replier la conversation" }).click();
  await expect(fil.locator(".chat-toggle .badge")).toHaveText("1");
  await fil.locator(".chat-toggle").click();
  await expect(attendu).toContainText("Assistant attend ton avis.");
  await attendu.getByRole("button", { name: "Voir l'aperçu" }).click();
  await expect(carte).toBeInViewport({ ratio: 1 });

  // Sur téléphone, elle est au pouce et ouvre la carte.
  const bureau = page.viewportSize()!;
  await page.setViewportSize({ width: 390, height: 844 });
  const auPouce = page.locator(".approbations").getByRole("group", { name: "Avis demandé" });
  await auPouce.getByRole("button", { name: "Voir l'aperçu" }).click();
  await expect(page.locator(".carte-ouverte")).toContainText("Assistant demande ton avis. Le titre va ?");
  await expect(auPouce).toHaveCount(0);
  await page.getByRole("button", { name: "Retour à la liste" }).click();
  await page.setViewportSize(bureau);

  await avis.getByRole("button", { name: "À changer" }).click();
  await expect(avis.getByRole("button", { name: "Envoyer à Assistant" })).toBeDisabled();
  await avis.getByLabel("Ton avis en détail").fill("Plus grand, raconte lentement.");
  // Effacer une lettre n'efface pas la carte.
  await page.keyboard.press("Backspace");
  await avis.getByRole("button", { name: "Joindre une capture" }).click();
  await expect(avis.getByRole("img", { name: "apercu.png" })).toBeVisible({ timeout: 20_000 });
  await expect(avis).toContainText("Assistant ne lit pas les images");
  await avis.getByRole("button", { name: "Envoyer à Assistant" }).click();
  const recu = fil.locator('article[data-author-kind="human"]').last();
  await expect(recu).toContainText("@Assistant Mon avis sur l'aperçu : à changer.");
  await expect(recu).toContainText("Plus grand");
  await expect(recu.getByRole("button", { name: "Agrandir apercu.png" })).toBeVisible();
  await expect(avis).toContainText("Avis transmis à Assistant, dans le fil.");
  await expect(avis).not.toContainText("demande ton avis");
  await expect(attendu).toHaveCount(0);
  // L'agent se met au travail : on le voit dans le fil et dans la carte.
  await expect(fil.locator(".agent-pill .pill-quoi")).toHaveText("Lit le canevas", { timeout: 15_000 });
  await expect(avis.locator(".apercu-suite")).toHaveText("Assistant : Lit le canevas");
  await expect(avis.locator(".apercu-suite")).toHaveCount(0, { timeout: 15_000 });
  await expect(avis).toContainText("Avis transmis à Assistant, dans le fil.");

  await avis.getByRole("button", { name: "Bon", exact: true }).click();
  await expect(fil.locator('article[data-author-kind="human"]').last()).toContainText("c'est bon");
  await avis.getByRole("button", { name: "Annuler ce changement" }).click();
  await avis.getByRole("button", { name: "Demander l'annulation" }).click();
  await expect(fil.locator('article[data-author-kind="human"]').last()).toContainText("annule ton dernier changement");
  await page.request.post(`/api/projects/${id}/recettes/montrer/arreter`, { headers: entetes, data: {} });
});

test("une version montrée est testée derrière, et un rejet arrête ses tests", async ({ page }) => {
  const { id, carte, ecrire } = await apercuDans(page, "Montrer");
  const copie = join(DATA, ".epreuves", id);
  ecrire("index.html", "<h1>Un</h1>");
  ecrire(
    ".binome/recettes.json",
    JSON.stringify({
      version: 1,
      recettes: {
        montrer: { commande: "exec python3 -m http.server $PORT --bind 127.0.0.1", serveur: true },
        tester: { commande: "touch pret; echo parti; while [ ! -e feu ]; do sleep 0.1; done; echo 'error: le total est faux' >&2; exit $(cat feu)" },
      },
    }),
  );
  const montrer = async (question: string) => {
    await page.locator('textarea[aria-label="Message"]').fill(`outil:json demander_avis ${JSON.stringify({ question })}`);
    await page.getByRole("button", { name: "Envoyer", exact: true }).click();
    await expect(avis).toContainText(question, { timeout: 15_000 });
  };
  // La copie est refaite à chaque départ, et ce qu'on y écrit avant s'efface :
  // les tests disent quand ils tournent vraiment.
  const pret = join(copie, "pret");
  const finir = async (code: number) => {
    await expect.poll(() => existsSync(pret), { timeout: 20_000 }).toBe(true);
    rmSync(pret);
    writeFileSync(join(copie, "feu"), String(code));
  };
  const avis = carte.getByRole("region", { name: "Ton avis" });
  const tests = carte.getByRole("region", { name: "Tests complets" });
  await carte.getByRole("button", { name: "Lancer l'application" }).click();
  await expect(page.frameLocator(".apercu-page").locator("h1")).toHaveText("Un");
  // Rien montré encore : l'historique dit à quoi il sert.
  await carte.getByRole("button", { name: "Versions", exact: true }).click();
  await expect(carte.getByRole("list", { name: "Versions montrées" })).toContainText("se range ici");

  await montrer("Le titre un va ?");
  await expect(tests).toContainText("tournent sur une copie du code");
  const vignettes = carte.locator(".apercu-vignette img");
  await expect(vignettes).toHaveCount(1, { timeout: 20_000 });
  await tests.getByRole("button", { name: "Journal des tests" }).click();
  await expect(tests.getByLabel("Journal des tests").last()).toContainText("parti");
  await tests.getByRole("button", { name: "Journal des tests" }).click();

  // Rejetée : ses tests s'arrêtent.
  await avis.getByRole("button", { name: "À changer" }).click();
  await avis.getByLabel("Ton avis en détail").fill("Écris deux.");
  await avis.getByRole("button", { name: "Envoyer à Assistant" }).click();
  await expect(tests).toContainText("Tests arrêtés.");
  await expect(tests.getByRole("button", { name: "Relancer les tests" })).toHaveCount(0);
  rmSync(pret);

  // La suivante est bonne, mais ses tests échouent : on lit pourquoi.
  ecrire("index.html", "<h1>Deux</h1>");
  await montrer("Et maintenant ?");
  await expect(vignettes).toHaveCount(2, { timeout: 20_000 });
  await avis.getByRole("button", { name: "Bon", exact: true }).click();
  await expect(tests).toContainText("tournent sur une copie du code");
  await finir(1);
  await expect(tests).toContainText("ont échoué");
  await expect(tests).toContainText("le total est faux");
  // Dans le fil, ce que Binome explique à l'agent se déplie.
  const consigne = page.locator(".system-text details", { hasText: "ont échoué" });
  await expect(consigne.getByText(/relance-les avec tester_version/)).toBeHidden();
  await consigne.locator("summary").click();
  await expect(consigne.getByText(/relance-les avec tester_version/)).toBeVisible();
  await tests.getByRole("button", { name: "Relancer les tests" }).click();
  await expect(tests).toContainText("tournent sur une copie du code");
  await finir(0);
  await expect(tests).toContainText("Prête à commiter");

  const liste = carte.getByRole("list", { name: "Versions montrées" });
  await expect(liste.getByRole("listitem").nth(0)).toContainText("Bonne, tests réussis");
  await expect(liste.getByRole("listitem").nth(1)).toContainText("Toi : Écris deux.");
  await liste.getByRole("button").first().click();
  const comparaison = page.getByRole("dialog", { name: "Version montrée" });
  await expect(comparaison.getByRole("img", { name: "L'application avant" })).toBeVisible();
  await expect(comparaison.getByRole("img", { name: "L'application dans cette version" })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.request.post(`/api/projects/${id}/recettes/montrer/arreter`, { headers: entetes, data: {} });
});

test("l'humain essaie deux variantes et en garde une", async ({ page }) => {
  const { id, carte, ecrire, fil } = await apercuDans(page, "Variantes");
  ecrire("index.html", "<h1>Accueil</h1>");
  ecrire("claire.html", "<body style='background:#ffd'><h1>Claire</h1>");
  ecrire("sombre.html", "<body style='background:#223;color:#fff'><h1>Sombre</h1>");
  ecrire(
    ".binome/recettes.json",
    JSON.stringify({ version: 1, recettes: { montrer: { commande: "exec python3 -m http.server $PORT --bind 127.0.0.1", serveur: true } } }),
  );
  await carte.getByRole("button", { name: "Lancer l'application" }).click();
  const titre = page.frameLocator(".apercu-page").locator("h1");
  await expect(titre).toHaveText("Accueil");
  const demande = {
    question: "Laquelle ?",
    variantes: [
      { nom: "Fond clair", chemin: "/claire.html" },
      { nom: "Fond sombre", chemin: "/sombre.html" },
    ],
  };
  await page.locator('textarea[aria-label="Message"]').fill(`outil:json demander_avis ${JSON.stringify(demande)}`);
  await page.getByRole("button", { name: "Envoyer", exact: true }).click();
  const variantes = carte.getByRole("list", { name: "Variantes" });
  await expect(titre).toHaveText("Claire", { timeout: 15_000 });
  await expect(variantes.locator("img")).toHaveCount(2, { timeout: 30_000 });
  // « Bon » ne dirait pas laquelle.
  await expect(carte.getByRole("button", { name: "Bon", exact: true })).toHaveCount(0);
  await variantes.getByRole("button", { name: "Essayer Fond sombre" }).click();
  await expect(titre).toHaveText("Sombre");
  await variantes.getByRole("button", { name: "Garder Fond sombre" }).click();
  await expect(fil.locator('article[data-author-kind="human"]').last()).toContainText("Je garde la variante « Fond sombre »");
  await expect(variantes).toHaveCount(0);
  await expect(titre).toHaveText("Sombre");
  await carte.getByRole("button", { name: "Versions", exact: true }).click();
  const liste = carte.getByRole("list", { name: "Versions montrées" });
  await expect(liste).toContainText("Gardée : Fond sombre");
  await expect(liste.locator("img")).toHaveCount(1);
  await page.request.post(`/api/projects/${id}/recettes/montrer/arreter`, { headers: entetes, data: {} });
});

test("un test changé attend l'accord de l'humain, et la carte Qualité garde l'histoire", async ({ page }) => {
  const { id, carte: toutes, ecrire, fil } = await apercuDans(page, "Qualité");
  const carte = toutes.filter({ has: page.locator(".apercu") });
  ecrire("index.html", "<h1>Total : 12</h1>");
  ecrire("test_total.py", "def test_total():\n    assert total() == 12\n\ndef test_vide():\n    total()\n");
  ecrire(
    ".binome/recettes.json",
    JSON.stringify({
      version: 1,
      recettes: {
        montrer: { commande: "exec python3 -m http.server $PORT --bind 127.0.0.1", serveur: true },
        tester: { commande: "sleep 1.2; grep -q casse index.html && exit 1; grep -q 'age >= 18' calcul.py" },
      },
    }),
  );
  ecrire("calcul.py", "majeur = age >= 18\nremise = prix * 2\n");
  execFileSync("git", ["init", "-q"], { cwd: join(DATA, id, "espace-agents") });
  const avis = carte.getByRole("region", { name: "Ton avis" });
  const tests = carte.getByRole("region", { name: "Tests complets" });
  const montrer = async (question: string) => {
    await page.locator('textarea[aria-label="Message"]').fill(`outil:json demander_avis ${JSON.stringify({ question })}`);
    await page.getByRole("button", { name: "Envoyer", exact: true }).click();
    await expect(avis).toContainText(question, { timeout: 15_000 });
  };
  await carte.getByRole("button", { name: "Lancer l'application" }).click();
  await expect(page.frameLocator(".apercu-page").locator("h1")).toHaveText("Total : 12");
  await montrer("Première ?");
  await avis.getByRole("button", { name: "Bon", exact: true }).click();
  await expect(tests).toContainText("Prête à commiter", { timeout: 15_000 });

  // Bonne : Binome glisse de petits défauts, et dit celui qu'aucun test ne voit.
  const epreuve = tests.getByRole("group", { name: "Tests mis à l'épreuve" });
  await expect(epreuve).toContainText("laissent passer 1 petit défaut sur 2", { timeout: 20_000 });
  await expect(epreuve).toContainText("remise = prix / 2");

  // La valeur attendue a changé : l'humain le voit avant que ce soit prêt.
  ecrire("test_total.py", "def test_total():\n    assert total() == 13\n\ndef test_vide():\n    total()\n");
  await montrer("Et là ?");
  const reculs = tests.getByRole("group", { name: "Tests retirés ou changés" });
  await expect(reculs).toContainText("assert total() == 12");
  await avis.getByRole("button", { name: "Bon", exact: true }).click();
  await expect(tests).toContainText("Les tests complets ont réussi", { timeout: 15_000 });
  await expect(tests).not.toContainText("Prête à commiter");
  await reculs.getByRole("button", { name: "C'est voulu" }).click();
  await expect(tests).toContainText("Prête à commiter");
  await expect(reculs).toHaveCount(0);

  // Un bug : l'agent doit d'abord écrire le test qui l'attrape.
  ecrire("index.html", "<h1>casse</h1>");
  await montrer("Mieux ?");
  await expect(tests).toContainText("ont échoué", { timeout: 15_000 });
  await avis.getByRole("button", { name: "À changer" }).click();
  await avis.getByLabel("Ton avis en détail").fill("Le total a disparu.");
  await avis.getByLabel("C'est un bug").check();
  await avis.getByRole("button", { name: "Envoyer à Assistant" }).click();
  await expect(fil.locator('article[data-author-kind="human"]').last()).toContainText("écris d'abord un test qui échoue");

  await page.getByRole("button", { name: "+ Modèle" }).click();
  // Au clavier : sitôt la fenêtre ouverte, Chromium donne encore un clic à la
  // page de l'aperçu qu'elle couvre.
  const cherche = page.getByRole("searchbox", { name: "Chercher un modèle" });
  await cherche.fill("Qualité");
  await cherche.press("Enter");
  const qualite = page.locator(".qualite");
  await expect(qualite.getByRole("list").first().getByRole("listitem")).toHaveCount(3);
  await expect(qualite.getByRole("img", { name: "Échoués" })).toHaveCount(1);
  await expect(qualite).toContainText("test_total.py : def test_vide()");
  await expect(qualite).toContainText("1 sur 2");
  await expect(qualite).toContainText("Le total a disparu.");
  await expect(qualite).toContainText("pas encore de test");
  // L'agent note le test : la carte le dit sans qu'on y touche.
  await page
    .locator('textarea[aria-label="Message"]')
    .fill('outil:json noter_bug {"test":"test_total.py, test_total","genre":"parcours"}');
  await page.getByRole("button", { name: "Envoyer", exact: true }).click();
  await expect(qualite).toContainText("attrapé par test_total.py, test_total", { timeout: 15_000 });
  await page.request.post(`/api/projects/${id}/recettes/montrer/arreter`, { headers: entetes, data: {} });
});
