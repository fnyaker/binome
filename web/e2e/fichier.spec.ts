import { type Locator, type Page, expect, test } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// La carte Fichier (docs/fichier.md) sur le vrai moteur : montrer chaque sorte
// de fichier, suivre ses changements sans perdre sa place, relire ses versions.
// L'agent est le faux harness : `code:ecrit` change un fichier, `outil:json`
// appelle un outil.

test.use({ viewport: { width: 1600, height: 1000 } });

const entetes = { "x-binome-token": "e2e" };
const DATA = process.env.BINOME_E2E_DATA!;

async function envoyer(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
}

interface Projet {
  id: string;
  travail: string;
  ecrire: (chemin: string, contenu: string | Buffer) => void;
}

/** Crée le projet et ses fichiers. */
async function projet(page: Page, nom: string, fichiers: Record<string, string | Buffer> = {}): Promise<Projet> {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeAttached();
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const { id } = projets.find((x: { name: string }) => x.name === nom);
  const travail = join(DATA, id, "espace-agents");
  const ecrire = (chemin: string, contenu: string | Buffer) => {
    mkdirSync(join(travail, chemin, ".."), { recursive: true });
    writeFileSync(join(travail, chemin), contenu);
  };
  for (const [chemin, contenu] of Object.entries(fichiers)) ecrire(chemin, contenu);
  return { id, travail, ecrire };
}

/** Pose une carte Fichier ; `chemin` absent : vide. */
async function poser(page: Page, id: string, chemin?: string, x = 0) {
  const data = { canevas: "root", x, y: 0, titre: chemin?.split("/").pop(), parametres: chemin ? { chemin } : {} };
  const r = await page.request.post(`/api/projects/${id}/modeles/livre/fichier/poser`, { headers: entetes, data });
  expect(r.ok(), await r.text()).toBe(true);
  const el = (await r.json()).elements[0] as string;
  return page.locator(`[data-id="${el}"]`);
}

/** Un PDF d'une page par texte. */
function pdf(pages: string[]): Buffer {
  const objets = ["<</Type/Catalog/Pages 2 0 R>>", `<</Type/Pages/Kids[${pages.map((_, i) => `${4 + i * 2} 0 R`).join(" ")}]/Count ${pages.length}>>`];
  objets.push("<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>");
  pages.forEach((t, i) => {
    const flux = `BT /F1 24 Tf 60 700 Td (${t}) Tj ET`;
    objets.push(`<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F1 3 0 R>>>>/Contents ${5 + i * 2} 0 R>>`);
    objets.push(`<</Length ${flux.length}>>stream\n${flux}\nendstream`);
  });
  let corps = "%PDF-1.4\n";
  const places = objets.map((o, i) => {
    const place = corps.length;
    corps += `${i + 1} 0 obj${o}endobj\n`;
    return place;
  });
  const table = places.map((p) => `${String(p).padStart(10, "0")} 00000 n \n`).join("");
  const n = objets.length + 1;
  return Buffer.from(`${corps}xref\n0 ${n}\n0000000000 65535 f \n${table}trailer<</Size ${n}/Root 1 0 R>>\nstartxref\n${corps.length}\n%%EOF`, "latin1");
}

const svg = (couleur: string, w = 1200, h = 900) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><script>document.title = "pirate"</script><rect width="${w}" height="${h}" fill="${couleur}"/></svg>`;

test("une carte vide propose les récents et cherche ; un lien ouvre la carte de l'autre fichier", async ({ page }) => {
  const p = await projet(page, "Fichier vide", {
    "docs/notes.md": "# Banc d'essai\n\nVoir [le plan](plan.md), [sa fin](plan.md:3) et <img src=x onerror=alert(1)>.\n\n- [x] fait\n",
    "docs/plan.md": "# Le plan\n\nUn paragraphe.\n\nUn autre.\n",
    "autre.txt": "rien\n",
  });
  const c = await poser(page, p.id);
  await expect(c.getByRole("button", { name: /autre\.txt/ })).toBeVisible();
  await c.getByLabel("Chercher un fichier du projet").fill("notes");
  await expect(c.getByRole("button", { name: /autre\.txt/ })).toHaveCount(0);
  await expect(c.getByRole("button", { name: /notes\.md/ })).toBeVisible();
  await c.getByLabel("Chercher un fichier du projet").press("Enter");

  await expect(c.getByRole("heading", { name: "Banc d'essai" })).toBeVisible();
  await expect(c.getByLabel("Titre de la carte")).toHaveValue("notes.md");
  // Le HTML du document reste du texte.
  await expect(c.locator(".md-document")).toContainText("<img src=x onerror=alert(1)>");
  await expect(c.locator(".md-document img")).toHaveCount(0);

  // La carte arrive par la synchro avant la réponse à sa pose : un lien pressé
  // entre les deux attend son tour, il ne se perd pas.
  let repondre = () => {};
  const retenue = new Promise<void>((r) => (repondre = r));
  await page.route(/\/poser$/, async (r) => {
    const reponse = await r.fetch();
    await retenue;
    await r.fulfill({ response: reponse });
  });
  await c.getByRole("button", { name: "le plan" }).click();
  await expect(page.locator(".fichier")).toHaveCount(2);
  await expect(page.getByRole("heading", { name: "Le plan" })).toBeVisible();
  // Deux paragraphes ne se collent pas.
  const [un, autre] = [page.getByText("Un paragraphe."), page.getByText("Un autre.")];
  await expect(autre).toBeVisible();
  const [haut, bas] = [(await un.boundingBox())!, (await autre.boundingBox())!];
  expect(bas.y - haut.y - haut.height).toBeGreaterThan(4);
  // Un lien avec sa ligne ouvre le même fichier, et la montre.
  await c.getByRole("button", { name: "sa fin" }).press("Enter");
  repondre();
  await expect(page.locator(".fichier")).toHaveCount(2);
  await expect(page.locator(".md-document .montre")).toHaveText("Un paragraphe.");
});

test("un texte pas enregistré survit à ce qu'écrit l'agent ; le rendu suit la source", async ({ page }) => {
  const p = await projet(page, "Fichier texte", { "a.md": "# Un\n\ndeux\n\ntrois\n" });
  const c = await poser(page, p.id, "a.md");
  await c.getByRole("button", { name: "Les deux", exact: true }).click();
  await c.locator(".cm-line").first().click();
  await page.keyboard.press("End");
  await page.keyboard.type(" de moi");
  await expect(c.getByRole("heading", { name: "Un de moi" })).toBeVisible();
  await expect(c.locator(".code-etat")).toHaveText("Pas enregistré");

  p.ecrire("a.md", "# Un\n\ndeux\n\ntrois de l'agent\n");
  await expect(c.getByText("Le fichier a changé sur le disque")).toBeVisible();
  await expect(c.locator(".cm-content")).toContainText("Un de moi");
  await c.locator(".cm-line").first().click();
  await page.keyboard.press("Control+s");
  await expect.poll(() => readFileSync(join(p.travail, "a.md"), "utf8")).toBe("# Un de moi\n\ndeux\n\ntrois de l'agent\n");
  await expect(c.locator(".code-etat")).toHaveCount(0);

  // « Ouvrir en carte », depuis la carte Code, retrouve celle-ci.
  await c.getByRole("button", { name: "Autres gestes sur ce fichier" }).click();
  await c.getByRole("button", { name: "Ouvrir dans la carte Code" }).click();
  const code = page.locator(".element", { has: page.locator(".code-haut") });
  await code.getByRole("button", { name: "Autres gestes sur ce fichier" }).click();
  await code.getByRole("button", { name: "Ouvrir en carte" }).click();
  await expect(page.locator(".fichier")).toHaveCount(1);
});

test("un PDF se lit, se cherche, et se recharge à la même page", async ({ page }) => {
  const pages = (mot: string) => Array.from({ length: 5 }, (_, i) => `${mot} ${i + 1}`);
  const p = await projet(page, "Fichier PDF", { "rapport.pdf": pdf(pages("Essai")) });
  const c = await poser(page, p.id, "rapport.pdf");
  await expect(c.locator(".textLayer").first()).toContainText("Essai 1");
  await expect(c.locator(".fichier-pages")).toContainText("/ 5");
  await c.getByLabel("Page", { exact: true }).fill("4");
  await c.getByLabel("Page", { exact: true }).press("Enter");
  await expect(c.locator(".textLayer", { hasText: "Essai 4" })).toBeInViewport();
  await c.getByRole("button", { name: "Zoom avant" }).click();
  const taux = await c.locator(".fichier-taux").textContent();

  p.ecrire("rapport.pdf", pdf(pages("Second")));
  await expect(c.locator(".textLayer", { hasText: "Second 4" })).toBeInViewport();
  await expect(c.locator(".fichier-taux")).toHaveText(taux!);
  await page.reload();
  await expect(c.locator(".textLayer", { hasText: "Second 4" })).toBeInViewport();
  await expect(c.locator(".fichier-taux")).toHaveText(taux!);

  await c.locator(".fichier-pdf .fichier-scene").focus();
  await page.keyboard.press("Control+f");
  await c.getByLabel("Chercher dans le PDF").fill("second 2");
  await expect(c.getByText("1 sur 1")).toBeVisible();
  await expect(c.locator(".textLayer .highlight.selected")).toBeInViewport();
  await page.keyboard.press("Escape");
  await expect(c.getByLabel("Chercher dans le PDF")).toHaveCount(0);

  // Un agent montre une page : la carte y va.
  await envoyer(page, `outil:json montrer_fichier ${JSON.stringify({ chemin: "rapport.pdf", page: 5 })}`);
  await expect(c.locator(".textLayer", { hasText: "Second 5" })).toBeInViewport();
  await expect(page.locator(".fichier")).toHaveCount(1);

  p.ecrire("casse.pdf", "pas un PDF");
  const casse = await poser(page, p.id, "casse.pdf", 700);
  await expect(casse.getByText("Ce PDF ne se lit pas.")).toBeVisible();
});

test("une version se montre, se compare, et revient ; le retour s'annule", async ({ page }) => {
  const p = await projet(page, "Fichier versions");
  const lire = () => readFileSync(join(p.travail, "a.txt"), "utf8");
  await envoyer(page, "code:ecrit a.txt premier\\n");
  await expect.poll(() => existsSync(join(p.travail, "a.txt"))).toBe(true);
  await expect(page.getByText("prêt").first()).toBeVisible();
  const c = await poser(page, p.id, "a.txt");
  await expect(c.locator(".cm-content")).toContainText("premier");
  await envoyer(page, "code:ecrit a.txt second\\n");
  await expect(c.locator(".cm-content")).toContainText("second");

  await c.getByRole("button", { name: "Versions" }).click();
  await expect(c.locator(".fichier-versions .code-ligne")).toHaveCount(2);
  await c.locator(".fichier-versions .code-ligne").last().click();
  await expect(c.locator(".fichier-version")).toContainText(/Version de \d\d:\d\d, par Assistant/);
  await expect(c.locator(".cm-content")).toContainText("premier");
  await c.getByRole("button", { name: "Comparer" }).click();
  await expect(c.locator(".diff-ligne.moins")).toContainText("premier");
  await expect(c.locator(".diff-ligne.plus")).toContainText("second");
  await c.getByRole("button", { name: "Fermer", exact: true }).click();

  await c.getByRole("button", { name: "Revenir à cette version" }).click();
  await expect.poll(lire).toBe("premier\n");
  await expect(c.locator(".fichier-version")).toHaveCount(0);
  await c.locator(".code-avis").getByRole("button", { name: "Annuler" }).click();
  await expect.poll(lire).toBe("second\n");
  await expect(c.locator(".cm-content")).toContainText("second");
});

test("une page HTML vit isolée et suit ses fichiers voisins", async ({ page }) => {
  const p = await projet(page, "Fichier HTML", {
    "site/index.html": '<link rel="stylesheet" href="style.css"><h1>Bonjour</h1><p id="t"></p><script>try { parent.document.title = "pirate"; t.textContent = "dehors"; } catch { t.textContent = "isolée"; }</script>',
    "site/style.css": "h1 { font-size: 20px }",
  });
  const c = await poser(page, p.id, "site/index.html");
  const cadre = c.frameLocator("iframe.fichier-page");
  await expect(cadre.locator("#t")).toHaveText("isolée");
  await expect(cadre.locator("h1")).toHaveCSS("font-size", "20px");
  p.ecrire("site/style.css", "h1 { font-size: 40px }");
  await expect(cadre.locator("h1")).toHaveCSS("font-size", "40px");
  await c.getByRole("button", { name: "Source" }).click();
  await expect(c.locator(".cm-content")).toContainText("<h1>Bonjour</h1>");
});

test("une table se trie et se filtre, une image garde son zoom", async ({ page }) => {
  const lignes = Array.from({ length: 600 }, (_, i) => `Pièce ${i};${(i * 7) % 600}`);
  const p = await projet(page, "Fichier table", { "t.csv": `Nom;Prix\n${lignes.join("\n")}\n`, "i.svg": svg("green") });
  const t = await poser(page, p.id, "t.csv");
  await expect(t.locator("tbody tr")).toHaveCount(500);
  await t.getByRole("button", { name: "Montrer la suite" }).click();
  await expect(t.locator("tbody tr")).toHaveCount(600);
  await t.getByRole("button", { name: "Prix" }).click();
  await t.getByRole("button", { name: "Prix" }).click();
  await expect(t.locator("tbody tr").first()).toContainText("599");
  await t.getByLabel("Filtrer les lignes").fill("piece 599");
  await expect(t.locator(".fichier-detail")).toHaveText("2 sur 600");

  const i = await poser(page, p.id, "i.svg", 700);
  await expect(i.getByText("1200 × 900")).toBeVisible();
  await i.getByRole("button", { name: "Taille réelle" }).click();
  await expect(i.locator(".fichier-taux")).toHaveText("100 %");
  await i.locator(".fichier-image").evaluate((e) => e.scrollTo(200, 150));
  // La place se retient un instant après le geste.
  await expect
    .poll(() => page.evaluate(() => Object.keys(localStorage).some((k) => k.startsWith("binome.fichier.") && localStorage.getItem(k)!.includes('"x":200'))))
    .toBe(true);
  const avant = await i.locator("img").getAttribute("src");
  p.ecrire("i.svg", svg("blue"));
  await expect(i.locator("img")).not.toHaveAttribute("src", avant!);
  expect(await i.locator(".fichier-image").evaluate((e) => [e.scrollLeft, e.scrollTop])).toEqual([200, 150]);
  await expect(i.locator(".fichier-taux")).toHaveText("100 %");
  expect(await page.title()).not.toBe("pirate");
});

test("un fichier absent s'attend, un diagramme se dessine, le reste se télécharge", async ({ page }) => {
  const p = await projet(page, "Fichier absent", { "x.bin": Buffer.from([0, 1, 2, 3]) });
  const c = await poser(page, p.id, "schema.mmd");
  await expect(c.getByText("n'est pas là")).toBeVisible();
  p.ecrire("schema.mmd", "flowchart LR\n  A --> B\n");
  await expect(c.locator(".fichier-image img")).toBeVisible();
  // Une faute : elle se dit, le dernier bon dessin reste.
  p.ecrire("schema.mmd", "flowchart LR\n  A --> [\n");
  await expect(c.getByRole("alert")).toContainText("ligne 2");
  await expect(c.locator(".fichier-image img")).toBeVisible();

  const b = await poser(page, p.id, "x.bin", 700);
  await expect(b.getByText("4 o")).toBeVisible();
  const [recu] = await Promise.all([page.waitForEvent("download"), b.getByRole("button", { name: "Télécharger" }).click()]);
  expect(recu.suggestedFilename()).toBe("x.bin");
});

/** Tire une zone sur un élément, d'un coin à l'autre (de 0 à 1). */
async function tracer(page: Page, cible: Locator, [x1, y1]: number[], [x2, y2]: number[]) {
  const b = (await cible.boundingBox())!;
  await page.mouse.move(b.x + b.width * x1, b.y + b.height * y1);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width * x2, b.y + b.height * y2, { steps: 4 });
  await page.mouse.up();
}

test("une zone de PDF s'annote, s'envoie avec son image, reçoit une réponse, se résout et s'efface", async ({ page }) => {
  const p = await projet(page, "Fichier annoté", { "rapport.pdf": pdf(["Essai 1", "Essai 2", "Essai 3"]) });
  const c = await poser(page, p.id, "rapport.pdf");
  await expect(c.locator(".textLayer").first()).toContainText("Essai 1");
  await c.getByRole("button", { name: "Annoter une zone" }).click();
  await page.keyboard.press("Escape");
  await expect(c.getByText("Trace un cadre")).toHaveCount(0);
  await c.getByRole("button", { name: "Annoter une zone" }).click();
  await tracer(page, c.locator(".page").first(), [0.05, 0.1], [0.6, 0.2]);
  await expect(c.locator(".nouvelle blockquote")).toHaveText("Essai 1");
  await expect(c.getByRole("button", { name: "Garder" })).toBeDisabled();
  await c.getByLabel("Ta remarque").fill("Titre à revoir");
  await c.getByLabel("Ta remarque").press("Control+Enter");
  const zone = c.getByRole("button", { name: "Annotation : Titre à revoir" });
  await expect(zone).toBeVisible();
  await expect(c.getByRole("button", { name: "Annotations (1)" })).toBeVisible();

  // Elle reste après un rechargement, un zoom et une réécriture du fichier.
  await page.reload();
  await expect(zone).toBeVisible();
  await c.getByRole("button", { name: "Zoom avant" }).click();
  await expect(zone).toBeVisible();
  await zone.click();
  const une = c.locator("[data-id-annotation]");
  await une.getByRole("button", { name: "Modifier" }).click();
  await une.getByLabel("Ta remarque").fill("Titre à raccourcir");
  await une.getByRole("button", { name: "Garder" }).click();
  await expect(une.getByText("Titre à raccourcir")).toBeVisible();

  await une.getByRole("button", { name: /^Envoyer à/ }).click();
  const envoye = page.locator(".context-chip", { hasText: "rapport.pdf p.1" });
  await expect(envoye).toBeVisible();
  await expect(page.locator('[aria-label="Images jointes"] img').first()).toBeVisible();
  await expect(page.getByText("Contexte : 1 élément(s)")).toBeVisible();

  const id = await une.getAttribute("data-id-annotation");
  await envoyer(page, `outil:json repondre_annotation ${JSON.stringify({ id, message: "Raccourci.", resoudre: true })}`);
  await expect(c.getByRole("button", { name: "Annotations", exact: true })).toBeVisible();
  await expect(une.getByText("Raccourci.")).toBeVisible();
  await une.getByRole("button", { name: "Rouvrir" }).click();
  await une.getByRole("button", { name: "Effacer" }).click();
  await expect(une).toHaveCount(0);
  await expect(c.locator(".fichier-zone")).toHaveCount(0);
  await c.getByRole("button", { name: "Annuler" }).click();
  await expect(une.getByText("Raccourci.")).toBeVisible();

  // La pastille ramène à la page.
  await c.getByLabel("Page", { exact: true }).fill("3");
  await c.getByLabel("Page", { exact: true }).press("Enter");
  await expect(c.locator(".textLayer", { hasText: "Essai 3" })).toBeInViewport();
  await envoye.click();
  await expect(c.locator(".textLayer", { hasText: "Essai 1" })).toBeInViewport();
});

test("une page disparue rend son annotation ancienne", async ({ page }) => {
  const p = await projet(page, "Fichier raccourci", { "rapport.pdf": pdf(["Essai 1", "Essai 2"]) });
  const c = await poser(page, p.id, "rapport.pdf");
  await expect(c.locator(".textLayer").first()).toContainText("Essai 1");
  await c.getByLabel("Page", { exact: true }).fill("2");
  await c.getByLabel("Page", { exact: true }).press("Enter");
  await c.getByRole("button", { name: "Annoter une zone" }).click();
  await c.getByRole("button", { name: "Toute la page" }).click();
  await c.getByLabel("Ta remarque").fill("Une page de trop");
  await c.getByRole("button", { name: "Garder" }).click();
  await expect(c.getByText("ancienne version")).toHaveCount(0);
  p.ecrire("rapport.pdf", pdf(["Seule"]));
  await expect(c.getByText("ancienne version")).toBeVisible();
  await expect(c.getByText("Une page de trop")).toBeVisible();
});

test("une image et un passage de document se citent dans le fil ; les lignes s'annotent", async ({ page }) => {
  const p = await projet(page, "Fichier cité", { "plan.svg": svg("navy"), "a.md": "# Un\n\ndeux\n\ntrois\n" });
  const c = await poser(page, p.id, "plan.svg");
  await expect(c.locator(".fichier-papier img")).toBeVisible();
  await c.getByRole("button", { name: "Annoter une zone" }).click();
  await tracer(page, c.locator(".fichier-papier"), [0.2, 0.2], [0.6, 0.6]);
  await c.getByRole("button", { name: "Citer dans le fil" }).click();
  await expect(page.locator(".pending .context-chip")).toContainText("plan.svg (zone)");
  await expect(page.locator(".images-jointes img")).toBeVisible();
  // Cet agent ne lit pas les images : elle bloquerait la suite.
  await page.locator(".images-jointes").getByRole("button", { name: /^Retirer/ }).click();
  // Citer n'annote pas.
  await expect(c.getByText("Rien d'annoté.")).toBeVisible();

  const d = await poser(page, p.id, "a.md", 700);
  await d.locator(".md-document p", { hasText: "deux" }).selectText();
  await d.getByRole("button", { name: "Annoter", exact: true }).click();
  await d.getByLabel("Ta remarque").fill("Pourquoi deux ?");
  await d.getByRole("button", { name: "Garder" }).click();
  await expect(d.locator(".md-document .annotee")).toHaveText("deux");
  await d.getByRole("button", { name: "Source" }).click();
  await expect(d.locator(".cm-line.annotee")).toHaveText("deux");
  await envoyer(page, `outil:json annotations ${JSON.stringify({ chemin: "a.md" })}`);
  await expect(page.getByText(/Pourquoi deux \?/).last()).toBeVisible();
});

/** Un PDF d'une page avec un champ de texte et une case. */
function formulaire(): Buffer {
  const objets = [
    "<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[5 0 R 6 0 R]/DR<</Font<</F1 4 0 R>>>>/DA(/F1 12 Tf 0 g)>>>>",
    "<</Type/Pages/Kids[3 0 R]/Count 1>>",
    "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Annots[5 0 R 6 0 R]>>",
    "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
    "<</Type/Annot/Subtype/Widget/FT/Tx/T(nom)/TU(Nom)/Rect[60 700 300 724]/P 3 0 R/F 4/DA(/F1 12 Tf 0 g)>>",
    "<</Type/Annot/Subtype/Widget/FT/Tx/T(ville)/TU(Ville)/Rect[60 650 300 674]/P 3 0 R/F 4/DA(/F1 12 Tf 0 g)>>",
  ];
  let corps = "%PDF-1.4\n";
  const places = objets.map((o, i) => {
    const place = corps.length;
    corps += `${i + 1} 0 obj${o}endobj\n`;
    return place;
  });
  const table = places.map((p) => `${String(p).padStart(10, "0")} 00000 n \n`).join("");
  return Buffer.from(`${corps}xref\n0 7\n0000000000 65535 f \n${table}trailer<</Size 7/Root 1 0 R>>\nstartxref\n${corps.length}\n%%EOF`, "latin1");
}

test("un formulaire PDF se remplit, survit à un rechargement et à une réécriture, puis s'enregistre", async ({ page }) => {
  const p = await projet(page, "Fichier formulaire", { "f.pdf": formulaire() });
  const c = await poser(page, p.id, "f.pdf");
  const champ = (nom: string) => c.locator(`.annotationLayer input[name="${nom}"]`);
  await champ("nom").fill("Ada");
  await expect(c.getByText("Tes réponses ne sont pas enregistrées")).toBeVisible();
  await page.reload();
  await expect(champ("nom")).toHaveValue("Ada");
  // Un agent réécrit le PDF : rien ne se perd, et la carte le dit.
  p.ecrire("f.pdf", Buffer.concat([formulaire(), Buffer.from("\n% revu\n")]));
  await expect(c.getByText("tes réponses y sont reposées")).toBeVisible();
  await expect(champ("nom")).toHaveValue("Ada");
  await champ("ville").fill("Lyon");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Control+s");
  await expect(c.getByText("Formulaire enregistré.")).toBeVisible();
  await expect(c.getByText("Tes réponses ne sont pas enregistrées")).toHaveCount(0);
  expect(readFileSync(join(p.travail, "f.pdf"), "latin1")).toContain("(Ada)");
  await page.reload();
  await expect(champ("ville")).toHaveValue("Lyon");

  await champ("ville").fill("Paris");
  await c.getByRole("button", { name: "Effacer mes réponses" }).click();
  await expect(champ("ville")).toHaveValue("Lyon");
  await c.getByRole("button", { name: "Annuler" }).click();
  await expect(champ("ville")).toHaveValue("Paris");
});

test("un document de bureau se prépare, se convertit, s'annote et suit le fichier", async ({ page }) => {
  const p = await projet(page, "Fichier bureau", { "note.docx": "Premier jet", "casse.odt": "abime" });
  const c = await poser(page, p.id, "note.docx");
  // L'autre thème l'a peut-être déjà préparé : le moteur est le même.
  const preparer = c.getByRole("button", { name: "Préparer l'affichage des documents" });
  const texte = c.locator(".textLayer").first();
  await expect(preparer.or(texte).first()).toBeVisible();
  if (await preparer.isVisible()) {
    await expect(c.getByText("environ 1 Go")).toBeVisible();
    await preparer.click();
    await expect(c.getByText("Préparation de l'affichage")).toBeVisible();
  }
  await expect(texte).toContainText("Premier jet");
  await expect(c.getByRole("button", { name: "Annoter une zone" })).toBeVisible();
  p.ecrire("note.docx", "Second jet");
  await expect(c.getByText("sa nouvelle version arrive")).toBeVisible();
  await expect(texte).toContainText("Premier jet");
  await expect(texte).toContainText("Second jet");
  await expect(c.getByText("sa nouvelle version arrive")).toHaveCount(0);

  const casse = await poser(page, p.id, "casse.odt", 700);
  await expect(casse.getByText("Ce document ne s'affiche pas.")).toBeVisible();
  p.ecrire("casse.odt", "Repare");
  await expect(casse.locator(".textLayer").first()).toContainText("Repare");
});

test("une image et un PDF se comparent à leur version d'avant", async ({ page }) => {
  const p = await projet(page, "Fichier comparé", { "r.pdf": pdf(["Un", "Deux", "Trois"]) });
  await envoyer(page, `code:ecrit plan.svg ${svg("navy", 400, 300).replace(/<script.*?<\/script>/, "")}\\n`);
  await expect.poll(() => existsSync(join(p.travail, "plan.svg"))).toBe(true);
  await expect(page.locator(".status.online")).toBeAttached();
  const c = await poser(page, p.id, "plan.svg");
  await expect(c.locator(".fichier-papier img")).toBeVisible();
  await c.getByRole("button", { name: "Versions" }).click();
  await expect(c.locator(".fichier-versions .code-ligne").first()).toBeVisible();
  await page.keyboard.press("Escape");
  p.ecrire("plan.svg", `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"><rect width="400" height="300" fill="navy"/><rect width="200" height="300" fill="white"/></svg>`);
  await c.getByRole("button", { name: "Versions" }).click();
  await c.locator(".fichier-versions .code-ligne").last().click();
  await c.getByRole("button", { name: "Comparer" }).click();
  await expect(c.locator(".fichier-comparer canvas")).toHaveCount(2);
  await c.getByRole("button", { name: "Curseur" }).click();
  await c.getByLabel("Part montrée de l'ancienne version").press("ArrowRight");
  await expect(c.locator(".fichier-pile")).toHaveAttribute("style", /--coupe: 50\.5%/);
  await c.getByRole("button", { name: "Écarts" }).click();
  await expect(c.getByText("50 % a changé")).toBeVisible();
  await c.getByRole("button", { name: "Voir la version" }).click();
  await expect(c.locator(".fichier-papier img")).toBeVisible();

  // Un PDF : la page qui a changé se trouve d'un clic.
  const { empreinte } = await (await page.request.get(`/api/projects/${p.id}/code/infos?chemin=r.pdf`, { headers: entetes })).json();
  const neuf = await page.request.put(`/api/projects/${p.id}/code/octets?chemin=r.pdf&base=${empreinte}&nom=Ada`, {
    headers: { ...entetes, "content-type": "application/octet-stream" },
    data: pdf(["Un", "Deux", "Quatre"]),
  });
  expect(neuf.ok(), await neuf.text()).toBe(true);
  const d = await poser(page, p.id, "r.pdf", 700);
  await d.getByRole("button", { name: "Versions" }).click();
  await d.locator(".fichier-versions .code-ligne").last().click();
  await d.getByRole("button", { name: "Comparer" }).click();
  await d.getByRole("button", { name: "Écarts" }).click();
  await expect(d.getByText("Aucune différence visible")).toBeVisible();
  await d.getByRole("button", { name: "Page changée" }).click();
  await expect(d.locator(".fichier-pages")).toContainText("3 / 3");
  await expect(d.getByText(/% a changé/)).toBeVisible();
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 780 }, hasTouch: true, isMobile: true });
  test("la carte tient dans l'écran", async ({ page }) => {
    const p = await projet(page, "Fichier téléphone", { "notes.md": "# Bonjour\n", "r.pdf": pdf(["Essai 1", "Essai 2"]) });
    await poser(page, p.id, "notes.md");
    await poser(page, p.id, "r.pdf", 700);
    await page.getByRole("tab", { name: "Cartes" }).tap();
    await page.locator(".liste-cartes button", { hasText: "notes.md" }).tap();
    await expect(page.getByRole("heading", { name: "Bonjour" })).toBeVisible();
    // Trop étroite pour deux colonnes.
    await expect(page.getByRole("button", { name: "Les deux" })).toHaveCount(0);
    await page.getByRole("button", { name: "Carte suivante" }).tap();
    await expect(page.locator(".textLayer").first()).toContainText("Essai 1");
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  });
});
