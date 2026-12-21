import { type Browser, type Page, expect, test } from "@playwright/test";

// Le bus d'événements des cartes (docs/cartes.md § 12) : une carte « Curseur »
// du sous-canevas Électronique pilote, par la portée projet, une carte
// « Graphique » du sous-canevas Firmware ouvert dans un autre onglet ; la
// dernière valeur arrive à une carte ouverte après coup.

const entetes = { "x-binome-token": "e2e" };

async function envoyer(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
}

/** L'agent (faux harness) appelle un outil MCP ; on attend sa réponse. */
async function outil(page: Page, nom: string, args: unknown) {
  const avant = await page.locator("article.chat-message").count();
  await envoyer(page, `outil:json ${nom} ${JSON.stringify(args)}`);
  await expect.poll(() => page.locator("article.chat-message").count()).toBeGreaterThan(avant + 1);
}

/** Un onglet indépendant (un autre acteur). */
async function onglet(browser: Browser, chemin: string) {
  const colorScheme = test.info().project.use.colorScheme;
  const ctx = await browser.newContext({ viewport: { width: 1400, height: 850 }, colorScheme });
  const page = await ctx.newPage();
  await page.goto("/#token=e2e");
  await page.goto(chemin);
  await expect(page.locator(".status.online")).toBeVisible();
  return page;
}

const SCHEMA = { type: "object", properties: { valeur: { type: "number" } }, required: ["valeur"] };

const CURSEUR = {
  titre: "Curseur",
  canevas: "Électronique",
  x: 0,
  y: 0,
  html: '<input id="c" type="range" min="0" max="10" value="0" aria-label="Valeur"><p id="v">0</p>',
  js: [
    "const c = document.getElementById('c');",
    "c.addEventListener('input', () => {",
    "  binome.emettre('projet/curseur', { valeur: Number(c.value) }, 'projet')",
    "    .then(() => { document.getElementById('v').textContent = 'publié ' + c.value; });",
    "});",
  ].join("\n"),
  manifeste: { publie: { "projet/curseur": SCHEMA } },
};

const graphique = (titre: string) => ({
  titre,
  canevas: "Firmware",
  x: titre === "Graphique" ? 0 : 400,
  y: 0,
  html: '<p id="g">rien</p><div id="barre" style="height: 8px; background: var(--accent-surface)"></div>',
  js: [
    "binome.ecouter('projet/curseur', (d, e) => {",
    "  document.getElementById('g').textContent = 'valeur ' + d.valeur + ' de ' + e.de.nom;",
    "  document.getElementById('barre').style.width = (d.valeur * 10) + '%';",
    "});",
  ].join("\n"),
  manifeste: { ecoute: ["projet/curseur"] },
});

test("une carte d'un sous-canevas en pilote une autre par la portée projet, et la dernière valeur reste", async ({
  page,
  browser,
}) => {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("Bus des cartes");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();

  await outil(page, "creer_sous_canevas", { nom: "Électronique" });
  await outil(page, "creer_sous_canevas", { nom: "Firmware" });
  await outil(page, "creer_carte", CURSEUR);
  await outil(page, "creer_carte", graphique("Graphique"));

  // L'onglet A ouvre Électronique, l'onglet B ouvre Firmware.
  await page.locator(".tree button", { hasText: "Électronique" }).click();
  const b = await onglet(browser, `/${new URL(page.url()).search}`);
  await b.locator(".tree button", { hasText: "Firmware" }).click();
  const cadre = (p: Page, titre: string) => p.frameLocator(`.element.carte iframe[title="${titre}"]`);
  const cadreA = cadre(page, "Curseur");
  const cadreB = cadre(b, "Graphique");
  await expect(cadreB.locator("#g")).toHaveText("rien");
  await expect(cadreA.locator("#v")).toHaveText("0");

  // A fait glisser le curseur : B le voit, sans rien recharger.
  await cadreA.locator("#c").fill("7");
  await expect(cadreA.locator("#v")).toHaveText("publié 7");
  await expect(cadreB.locator("#g")).toHaveText("valeur 7 de carte « Curseur »");
  await cadreA.locator("#c").fill("3");
  await expect(cadreB.locator("#g")).toHaveText("valeur 3 de carte « Curseur »");

  // Une carte créée après coup reçoit la dernière valeur dès son abonnement.
  await outil(page, "creer_carte", graphique("Configuration"));
  await expect(b.locator(".element.carte")).toHaveCount(2);
  await expect(cadre(b, "Configuration").locator("#g")).toHaveText("valeur 3 de carte « Curseur »");
  // Et après un rechargement de l'onglet aussi.
  await b.reload();
  await expect(b.locator(".status.online")).toBeVisible();
  await b.locator(".tree button", { hasText: "Firmware" }).click();
  await expect(cadre(b, "Graphique").locator("#g")).toHaveText(
    "valeur 3 de carte « Curseur »",
  );

  // L'agent voit l'événement.
  await outil(page, "lire_evenements", { sujet: "projet/curseur", nombre: 1 });
  await expect(
    page.locator("article.chat-message").filter({ hasText: "projet/curseur · projet · de carte « Curseur » : {\"valeur\":3}" }).first(),
  ).toBeVisible();
  await b.context().close();
});
