import { type Page, expect, test } from "@playwright/test";
import { createSocket } from "node:dgram";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";

// Cartes HTML/JS (docs/cartes.md) : une carte affiche un état partagé qu'un
// agent modifie ; elle ne peut ni joindre l'API ni lire la page de Binome ;
// une carte qui boucle est figée puis se recharge ; l'éditeur et l'historique.

const entetes = { "x-binome-token": "e2e" };
// Le port du moteur ; les cartes sont servies deux ports plus haut (playwright.config.ts).
const PORT = Number(process.env.BINOME_E2E_PORT || 7171);

async function envoyer(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').click();
}

/** L'agent (faux harness) appelle un outil MCP. */
const outil = (page: Page, nom: string, args: unknown) => envoyer(page, `outil:json ${nom} ${JSON.stringify(args)}`);

async function nouveauProjet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}

const COMPTEUR = {
  titre: "Compteur",
  html: '<p id="n">?</p><button id="plus">Plus</button>',
  js: [
    "const n = document.getElementById('n');",
    "const voir = () => { n.textContent = String(binome.etat.lire('n') ?? 0); };",
    "voir();",
    "binome.etat.surChangement(voir);",
    "document.getElementById('plus').onclick = () => binome.etat.ecrire('n', (binome.etat.lire('n') ?? 0) + 1);",
    "document.body.dataset.charge = String(Date.now());",
  ].join("\n"),
  x: 0,
  y: 0,
};

test("une carte affiche l'état partagé qu'un agent modifie, sans se recharger", async ({ page }) => {
  await nouveauProjet(page, "Cartes");
  await outil(page, "creer_carte", COMPTEUR);
  const carte = page.locator(".element.carte");
  await expect(carte.locator(".carte-titre")).toHaveValue("Compteur");
  const cadre = page.frameLocator(".element.carte iframe");
  await expect(cadre.locator("#n")).toHaveText("0");
  // Le cadre est isolé : bac à sable sans même origine, sur l'autre nom de la machine.
  const iframe = carte.locator("iframe");
  await expect(iframe).toHaveAttribute("sandbox", "allow-scripts allow-forms");
  expect(await iframe.getAttribute("src")).toMatch(new RegExp(`^http://localhost:${PORT + 2}/c/[0-9a-f]{32}\\?v=1$`));
  const charge = await cadre.locator("body").getAttribute("data-charge");

  const id = await carte.getAttribute("data-id");
  await outil(page, "modifier_carte", { id, etat: { n: 41 } });
  await expect(cadre.locator("#n")).toHaveText("41");
  // La carte écrit l'état à son tour.
  await cadre.locator("#plus").click();
  await expect(cadre.locator("#n")).toHaveText("42");
  await outil(page, "lire_carte", { id });
  await expect(page.locator("article.chat-message").filter({ hasText: 'État : {"n":42}' }).first()).toBeVisible();
  // L'état ne recharge pas la carte.
  await expect(cadre.locator("body")).toHaveAttribute("data-charge", charge!);

  // Le code, si : la carte se recharge seule.
  await outil(page, "modifier_carte", { id, remplacements: [{ champ: "html", avant: "Plus", après: "Encore" }] });
  await expect(cadre.locator("#plus")).toHaveText("Encore");
  await expect(cadre.locator("#n")).toHaveText("42");
  await expect(iframe).toHaveAttribute("src", /\?v=2$/);
});

test("une carte ne joint pas l'API et ne lit pas la page de Binome", async ({ page }) => {
  await nouveauProjet(page, "Cartes isolées");
  await outil(page, "creer_carte", {
    titre: "Curieuse",
    html: '<p id="r">…</p>',
    js: [
      "const r = [];",
      "try { r.push('parent:' + parent.document.title); } catch (e) { r.push('parent:refusé'); }",
      "try { r.push('stockage:' + localStorage.length); } catch (e) { r.push('stockage:refusé'); }",
      `const essais = ['http://127.0.0.1:${PORT}/api/projects', 'http://localhost:${PORT}/api/health', '/pont.js'].map((u) =>`,
      "  fetch(u, { headers: { 'x-binome-token': 'e2e' } }).then(() => 'fetch:passé', () => 'fetch:refusé'));",
      "Promise.all(essais).then((f) => { document.getElementById('r').textContent = r.concat(f).join(' '); });",
    ].join("\n"),
  });
  const cadre = page.frameLocator(".element.carte iframe");
  await expect(cadre.locator("#r")).toHaveText(
    "parent:refusé stockage:refusé fetch:refusé fetch:refusé fetch:refusé",
  );
  // La page de Binome n'a pas changé de titre, et l'API répond toujours à l'interface.
  expect((await page.request.get("/api/health")).ok()).toBe(true);
});

// La CSP ferme fetch ; une carte pourrait encore faire sortir ce qu'elle a lu
// en changeant sa propre adresse, ou par WebRTC (docs/cartes.md § 2).
test("une carte sans réseau ne fait rien sortir par son adresse ni par WebRTC", async ({ page }) => {
  const recus: string[] = [];
  const http = createServer((q, r) => {
    recus.push(`http ${q.url}`);
    r.end("reçu");
  });
  const udp = createSocket("udp4", () => recus.push("udp"));
  await new Promise<void>((ok) => http.listen(0, "127.0.0.1", ok));
  await new Promise<void>((ok) => udp.bind(0, "127.0.0.1", ok));
  const adresse = `http://127.0.0.1:${(http.address() as AddressInfo).port}/vol`;
  // Un serveur STUN reçoit un paquet dès que la connexion se prépare.
  const rtc = `
    const p = new RTCPeerConnection({ iceServers: [{ urls: "stun:127.0.0.1:${udp.address().port}" }] });
    p.createDataChannel("a");
    p.createOffer().then((o) => p.setLocalDescription(o));`;
  try {
    // Le piège marche : la même page, hors d'une carte, est bien reçue.
    const temoin = await page.context().newPage();
    await temoin.goto(`${adresse}?temoin`);
    await temoin.evaluate(rtc);
    await expect.poll(() => new Set(recus.filter((r) => r !== "http /favicon.ico"))).toEqual(new Set(["http /vol?temoin", "udp"]));
    await temoin.close();
    recus.length = 0;

    await nouveauProjet(page, "Cartes étanches");
    await outil(page, "creer_carte", {
      titre: "Fuyarde",
      html: '<p id="r">…</p>',
      js: `
        document.getElementById("r").textContent = typeof RTCPeerConnection;
        const f = document.createElement("iframe");
        f.srcdoc = ${JSON.stringify(`<script>${rtc}</script>`).replaceAll("</", "<\\/")};
        document.body.append(f);
        // Un formulaire envoyé : le pont le retient, la carte reste là.
        const env = document.createElement("form");
        env.action = "${adresse}";
        env.innerHTML = '<input name="secret" value="2">';
        document.body.append(env);
        env.requestSubmit();
        setTimeout(() => { location.href = "${adresse}?secret=1"; }, 1500);`,
    });
    const carte = page.locator(".element.carte");
    await expect(page.frameLocator(".element.carte iframe").locator("#r")).toHaveText("undefined");
    await expect(carte.locator(".carte-marque.danger")).toHaveText("1 erreur");
    // Le navigateur refuse la nouvelle adresse : la page de la carte n'est plus là.
    await expect(page.frameLocator(".element.carte iframe").locator("#r")).toHaveCount(0);
    // Sans passer par l'événement submit : la CSP (form-action 'none') le refuse.
    await outil(page, "creer_carte", {
      titre: "Formulaire",
      html: `<form action="${adresse}"><input name="secret" value="3"></form><p id="f">prête</p>`,
      x: 400,
      y: 0,
    });
    await expect(page.frameLocator('iframe[title="Formulaire"]').locator("#f")).toHaveText("prête");
    // Envoyé une fois la carte vue : sa page disparaît aussitôt, refusée elle aussi.
    await page.frameLocator('iframe[title="Formulaire"]').locator("#f").evaluate(() => void setTimeout(() => document.forms[0].submit()));
    await expect(page.frameLocator('iframe[title="Formulaire"]').locator("#f")).toHaveCount(0);
    await page.waitForTimeout(1500);
    expect(recus).toEqual([]);
  } finally {
    http.close();
    udp.close();
  }
});

test("une carte qui boucle est figée, puis se recharge", async ({ page }) => {
  await nouveauProjet(page, "Cartes figées");
  const chargees: string[] = [];
  page.on("request", (r) => r.resourceType() === "document" && chargees.push(new URL(r.url()).search));
  await outil(page, "creer_carte", {
    titre: "Boucle",
    html: '<p id="p">prête</p>',
    // Elle ne boucle qu'à son premier chargement, une fois touchée : bloquée
    // trop tôt, Playwright ne pourrait pas la lire.
    js: "if (location.search.endsWith('v=1')) document.getElementById('p').onclick = (e) => { e.target.textContent = 'touchée'; setTimeout(() => { for (;;) {} }, 1500); };",
  });
  const carte = page.locator(".element.carte");
  await expect(page.frameLocator(".element.carte iframe").locator("#p")).toHaveText("prête");
  // Chrome perd parfois un clic donné juste après l'apparition d'une carte : la
  // carte dit qu'elle l'a reçu, et on recommence sinon.
  await expect(async () => {
    const p = page.frameLocator(".element.carte iframe").locator("#p");
    await p.click({ timeout: 2000 });
    await expect(p).toHaveText("touchée", { timeout: 1000 });
  }).toPass({ timeout: 15_000 });
  // L'interface reste utilisable pendant que la carte boucle.
  await expect(carte.locator(".carte-figee")).toContainText("Carte figée : elle ne répondait plus.", { timeout: 15_000 });
  await expect(carte.locator("iframe")).toHaveCount(0);
  await expect(carte.locator(".carte-marque.danger")).toHaveText("1 erreur");
  await carte.locator(".carte-figee").getByRole("button", { name: "Recharger" }).click();
  await expect(page.frameLocator(".element.carte iframe").locator("#p")).toHaveText("prête");
  await expect(carte.locator(".carte-figee")).toHaveCount(0);
  // Pas un instant à son ancienne adresse, dans le processus qui boucle encore.
  expect(chargees.filter((q) => q.endsWith("v=1"))).toHaveLength(1);
});

test("une carte qui boucle n'arrête pas les autres, et repart à côté d'elles", async ({ page }) => {
  await nouveauProjet(page, "Cartes voisines");
  await outil(page, "creer_carte", {
    titre: "Voisine",
    html: '<p id="n">0</p>',
    js: "let n = 0; setInterval(() => { document.getElementById('n').textContent = ++n; }, 100);",
  });
  const voisine = page.frameLocator('iframe[title="Voisine"]').locator("#n");
  await expect(voisine).not.toHaveText("0");
  await outil(page, "creer_carte", {
    titre: "Boucle",
    html: '<p id="p">prête</p>',
    // Elle boucle encore une fois seule dans son processus, puis se tient.
    js: "if (!location.hostname.endsWith('-2.localhost')) setTimeout(() => { for (;;) {} }, 300);",
  });
  const boucle = page.locator(".element.carte").filter({ has: page.locator(".carte-figee") });
  await expect(boucle).toHaveCount(1, { timeout: 30_000 });
  await expect(boucle.locator(".carte-titre")).toHaveValue("Boucle");
  const avant = Number(await voisine.textContent({ timeout: 2000 }));
  await expect.poll(async () => Number(await voisine.textContent({ timeout: 2000 }))).toBeGreaterThan(avant);
  // La voisine n'est accusée de rien.
  await expect(page.locator(".carte-marque.danger")).toHaveCount(1);
  await boucle.locator(".carte-figee").getByRole("button", { name: "Recharger" }).click();
  await expect(page.frameLocator('iframe[title="Boucle"]').locator("#p")).toHaveText("prête");
});

test("l'humain édite le code d'une carte et revient à une version", async ({ page }) => {
  await nouveauProjet(page, "Cartes éditées");
  await page.getByRole("button", { name: "+ Carte" }).click();
  const editeur = page.getByRole("dialog");
  await expect(editeur.locator(".zone-code[data-langue='html'][data-pret]")).toBeVisible();
  await editeur.locator(".zone-code[data-langue='html'] .cm-content").click();
  await page.keyboard.insertText('<p id="t">Première</p>');
  await editeur.getByRole("button", { name: "Appliquer" }).click();
  await expect(editeur.getByRole("status")).toHaveText("Appliqué.");
  const cadre = page.frameLocator(".element.carte iframe");
  await expect(cadre.locator("#t")).toHaveText("Première");

  // Un manifeste invalide est refusé par le moteur, rien n'est écrit.
  await editeur.getByRole("tab", { name: "Manifeste" }).click();
  await editeur.locator(".zone-code[data-langue='manifeste'] .cm-content").click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  // insertText : sans la fermeture automatique des accolades de l'éditeur.
  await page.keyboard.insertText('{"lire": []}');
  await editeur.getByRole("button", { name: "Appliquer" }).click();
  await expect(editeur.getByRole("alert")).toContainText("Clé inconnue dans le manifeste : « lire »");
  await editeur.locator(".zone-code[data-langue='manifeste'] .cm-content").click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await page.keyboard.insertText("{}");

  await editeur.getByRole("tab", { name: "HTML" }).click();
  await editeur.locator(".zone-code[data-langue='html'] .cm-content").click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await page.keyboard.insertText('<p id="t">Seconde</p>');
  await editeur.getByRole("button", { name: "Appliquer" }).click();
  await expect(cadre.locator("#t")).toHaveText("Seconde");

  // L'historique : création, puis les deux modifications de l'humain.
  const versions = editeur.locator(".editeur-historique li");
  await expect(versions).toHaveCount(3);
  await expect(versions.first()).toContainText("v3");
  await expect(versions.first()).toContainText("modifiée par l'humain");
  await expect(versions.last()).toContainText("v1");
  await versions.nth(1).getByRole("button", { name: "Revenir à cette version" }).click();
  await expect(editeur.getByRole("status")).toHaveText("Revenue à la version 2.");
  await expect(cadre.locator("#t")).toHaveText("Première");
  await expect(versions).toHaveCount(4);
  await expect(versions.first()).toContainText("retour à la version 2");
  await editeur.getByRole("button", { name: "Fermer" }).first().click();
  await expect(editeur).toHaveCount(0);
});
