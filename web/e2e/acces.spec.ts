import { type Locator, type Page, devices, expect, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Server, createServer } from "node:tls";

import { reglages } from "./rubriques";

// L'accès depuis un téléphone (docs/acces-distant.md) : ouvert sur le PC, par
// un relais HTTPS qui fait comme Tailscale Serve, il ne sert que l'appareil
// associé. Le nom du PC mène à 127.0.0.3 (playwright.config.ts).

const PORT = Number(process.env.BINOME_E2E_PORT || 7171);
const NOM = "pc.exemple.ts.net";
const ORIGINE = `https://${NOM}:${PORT}`;
const entetes = { "x-binome-token": "e2e" };
let relais: Server[] = [];

test.beforeAll(async () => {
  const d = mkdtempSync(join(tmpdir(), "binome-e2e-tls-"));
  const [cle, crt] = [join(d, "cle"), join(d, "crt")];
  execFileSync(
    "openssl",
    ["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-days", "2",
      "-subj", `/CN=${NOM}`, "-addext", `subjectAltName=DNS:${NOM}`, "-keyout", cle, "-out", crt],
    { stdio: "ignore" },
  );
  const tls = { key: readFileSync(cle), cert: readFileSync(crt) };
  // L'interface, les cartes, un aperçu.
  relais = await Promise.all(
    [PORT, PORT + 2, PORT + 3].map(
      (port) =>
        new Promise<Server>((pret) => {
          const s = createServer(tls, (loin) => {
            const pc = connect(port, "127.0.0.1");
            loin.pipe(pc).pipe(loin);
            loin.on("error", () => pc.destroy());
            pc.on("error", () => loin.destroy());
          });
          s.listen(port, "127.0.0.3", () => pret(s));
        }),
    ),
  );
});
test.afterAll(async ({ request }) => {
  relais.forEach((s) => s.close());
  await request.put("/api/acces", { headers: entetes, data: { actif: false } });
});

async function ouvrirReglages(page: Page) {
  await page.goto("/#token=e2e");
  await reglages(page, "Appareils");
  return page.locator("section.acces");
}

/** Le réseau local est proposé d'abord ; ces essais passent par Tailscale. */
async function parTailscale(section: Locator) {
  await section.getByLabel("Comment le téléphone joint Binome").selectOption("tailscale");
}

test("un téléphone associé travaille, voit les cartes et l'aperçu, puis est retiré", async ({ page, browser }) => {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  const nom = `Accès ${test.info().project.name}`;
  const projet = await (await page.request.post("/api/projects", { headers: entetes, data: { name: nom } })).json();
  const travail = join(process.env.BINOME_E2E_DATA!, projet.id, "espace-agents");
  mkdirSync(join(travail, ".binome"), { recursive: true });
  writeFileSync(
    join(travail, "appli.js"),
    `require("http").createServer((q, r) => { r.setHeader("content-type", "text/html; charset=utf-8");
      r.end("<h1>bonjour du PC</h1>"); }).listen(process.env.PORT);`,
  );
  writeFileSync(
    join(travail, ".binome/recettes.json"),
    JSON.stringify({ version: 1, recettes: { montrer: { commande: "exec node appli.js", serveur: true } } }),
  );

  await page.request.put("/api/acces", { headers: entetes, data: { actif: false } });
  const section = await ouvrirReglages(page);
  // Son adresse ne se montre que sur une machine qui a un réseau local.
  await expect(section.getByLabel("Comment le téléphone joint Binome")).toHaveValue("certificat");
  await parTailscale(section);
  await expect(section.getByLabel("Nom de cette machine dans Tailscale")).toHaveValue(NOM);
  await section.getByLabel("Aperçus d'applications à la fois").fill("1");
  await section.getByLabel("Aperçus d'applications à la fois").blur();
  await section.getByRole("button", { name: "Ouvrir l'accès" }).click();
  await expect(section.getByRole("status")).toContainText(ORIGINE);

  const contexte = await browser.newContext({ ...devices["Pixel 7"], ignoreHTTPSErrors: true, baseURL: ORIGINE });
  const tel = await contexte.newPage();
  // Sans code : l'écran d'association, et un mauvais code est refusé.
  await tel.goto("/");
  await expect(tel.getByRole("heading", { name: "Associer cet appareil" })).toBeVisible();
  await tel.getByLabel("Code").fill("mauvais");
  await tel.getByLabel("Ton nom").fill("Léa");
  await tel.getByRole("button", { name: "Associer" }).tap();
  await expect(tel.getByRole("alert")).toContainText("Demandes-en un autre");

  // Le QR porte l'adresse et le code : l'ouvrir suffit.
  await section.getByRole("button", { name: "Associer un appareil" }).click();
  await expect(section.getByRole("img")).toBeVisible();
  const code = (await section.locator(".acces-chiffres").innerText()).replace(/\s/g, "");
  await tel.goto(`/#associer=${code}`);
  await tel.reload();
  await expect(tel.getByLabel("Code")).toBeVisible();
  await tel.getByLabel("Code").fill(code.toLowerCase());
  await tel.getByLabel("Ton nom").fill("Léa");
  await tel.getByLabel("Nom de cet appareil").fill("Mon téléphone");
  await tel.getByRole("button", { name: "Associer" }).tap();
  // Le QR disparaît du PC, qui montre l'appareil.
  await expect(section.getByRole("img")).toHaveCount(0);
  await expect(section.locator("[data-appareil='Mon téléphone']")).toBeVisible();
  await expect(section.locator("[data-appareil='Mon téléphone']")).toContainText("Léa, ");
  await expect(section).toContainText("« Mon téléphone » est associé.");
  // Un terminal vaut plus que le reste : il se permet à part.
  const terminal = section.getByLabel("Mon téléphone peut ouvrir un terminal");
  await expect(terminal).not.toBeChecked();
  await terminal.check();
  await expect(terminal).toBeEnabled();
  await expect(terminal).toBeChecked();
  await terminal.uncheck();
  await expect(terminal).toBeEnabled();
  await expect(terminal).not.toBeChecked();

  // Retirer un droit coupe l'appareil : il entre dans le projet ensuite.
  await tel.getByText(nom).tap();
  await expect(tel.locator(".agent-pill")).toContainText("Assistant");

  // Le fil, une carte HTML et l'aperçu passent par le même accès.
  const dire = async (texte: string) => {
    // Le droit retiré vient de couper l'appareil : tant qu'il se relie, rien ne
    // part, et le texte reste dans le champ.
    const champ = tel.locator('textarea[aria-label="Message"]');
    await champ.fill(texte);
    await expect(async () => {
      await tel.locator('button[aria-label="Envoyer"]').tap();
      await expect(champ).toHaveValue("", { timeout: 500 });
    }).toPass({ timeout: 15_000 });
  };
  await dire(`outil:json creer_carte ${JSON.stringify({ titre: "Compteur", html: "<p id='n'>quarante-deux</p>", x: 0, y: 0 })}`);
  // Le fil le nomme : les autres, et l'agent, savent qui parle.
  await expect(tel.locator("article.chat-message[data-author-kind='human']").first()).toContainText("Léa");
  await tel.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
  await tel.locator(".liste-cartes li").filter({ hasText: "Compteur" }).getByRole("button").first().tap();
  await expect(tel.frameLocator("iframe").locator("#n")).toHaveText("quarante-deux", { timeout: 15_000 });

  // Les requêtes partent de la page : elle seule connaît le nom du PC.
  const requete = (methode: string, chemin: string, corps?: unknown) =>
    tel.evaluate(
      async ([methode, chemin, corps]) => {
        const r = await fetch(chemin, {
          method: methode,
          headers: { "content-type": "application/json", "x-binome-token": localStorage.getItem("binome.token") ?? "" },
          body: corps || undefined,
        });
        return { code: r.status, texte: await r.text() };
      },
      [methode, chemin, corps ? JSON.stringify(corps) : ""],
    );
  const route = `/api/projects/${projet.id}/recettes`;
  expect((await requete("POST", `${route}/montrer/lancer`)).code).toBe(202);
  const tableau = async () => JSON.parse((await requete("GET", route)).texte);
  await expect.poll(async () => (await tableau()).executions[0]?.etat).toBe("prete");
  const adresse = (await tableau()).adresses.montrer;
  expect(adresse).toContain(`https://${NOM}:${PORT + 3}/`);
  await tel.evaluate((src) => {
    document.body.append(Object.assign(document.createElement("iframe"), { id: "essai", src }));
  }, adresse);
  await expect(tel.frameLocator("#essai").locator("h1")).toHaveText("bonjour du PC");

  // Les réglages restent au PC tant qu'il ne les permet pas.
  const changer = async () => (await requete("PUT", "/api/settings", reglages)).code;
  expect(await changer()).toBe(403);
  await section.getByLabel("Mon téléphone peut changer les réglages").check();
  await expect.poll(changer).toBe(200);

  // Retiré, il ne voit plus rien.
  await section.getByRole("button", { name: "Retirer Mon téléphone" }).click();
  await section.getByRole("button", { name: "Retirer pour de bon" }).click();
  await expect(section).toContainText("« Mon téléphone » n'a plus accès à Binome.");
  await expect(section.locator("[data-appareil]")).toHaveCount(0);
  await tel.goto("/");
  await expect(tel.getByText("Cet appareil n'est plus associé à Binome.")).toBeVisible();
  await section.getByRole("button", { name: "Fermer l'accès" }).click();
  await expect(section.getByRole("button", { name: "Ouvrir l'accès" })).toBeVisible();
  expect((await requete("GET", "/api/health")).code).toBe(403);
  await contexte.close();
});

test("mon téléphone associe et retire comme la machine, sans pouvoir fermer l'accès", async ({ page, browser }) => {
  const section = await ouvrirReglages(page);
  await parTailscale(section);
  await section.getByLabel("Aperçus d'applications à la fois").fill("1");
  await section.getByLabel("Aperçus d'applications à la fois").blur();
  await section.getByRole("button", { name: "Ouvrir l'accès" }).click();
  await expect(section.getByRole("status")).toContainText(ORIGINE);
  const contexte = () => browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, ignoreHTTPSErrors: true, baseURL: ORIGINE });
  const associer = async (tel: Page, code: string, nom: string) => {
    await tel.goto(`/#associer=${code.replace(/\s/g, "")}`);
    await tel.getByLabel("Ton nom").fill("Léa");
    await tel.getByLabel("Nom de cet appareil").fill(nom);
    await tel.getByRole("button", { name: "Associer" }).tap();
    await expect(tel.locator(".new-project input")).toBeVisible();
  };
  const ouvrirSection = async (tel: Page) => {
    await reglages(tel, "Appareils");
    return tel.locator("section.acces");
  };

  // Rien n'est coché d'avance ; cocher change le code déjà montré.
  const aMoi = section.getByLabel("Le prochain appareil est à moi");
  await expect(aMoi).not.toBeChecked();
  await section.getByRole("button", { name: "Associer un appareil" }).click();
  const chiffres = section.locator(".acces-chiffres");
  const premier = await chiffres.innerText();
  await aMoi.check();
  await expect(chiffres).not.toHaveText(premier);
  await expect(section.locator(".acces-code")).toContainText("sera à toi");
  const [c1, c2] = [await contexte(), await contexte()];
  const mien = await c1.newPage();
  await associer(mien, await chiffres.innerText(), "Mon téléphone");
  await expect(section.getByLabel("Mon téléphone est à moi")).toBeChecked();
  await expect(section.getByLabel("Mon téléphone peut ouvrir un terminal")).toBeDisabled();
  await expect(aMoi).not.toBeChecked();
  await expect(section).not.toContainText("(cet appareil)");

  // Depuis lui : la rubrique, sans de quoi se couper.
  const sienne = await ouvrirSection(mien);
  await expect(sienne).toContainText("sur la machine où tourne Binome");
  await expect(sienne.getByRole("button", { name: "Fermer l'accès" })).toHaveCount(0);
  await expect(sienne.getByLabel("Comment le téléphone joint Binome")).toHaveCount(0);
  await expect(sienne.locator("[data-appareil='Mon téléphone']")).toContainText("(cet appareil)");
  await sienne.getByRole("button", { name: "Associer un appareil" }).tap();
  const invite = await c2.newPage();
  await associer(invite, await sienne.locator(".acces-chiffres").innerText(), "Tablette");
  await expect(sienne).toContainText("« Tablette » est associé.");
  await expect(sienne.getByLabel("Tablette est à moi")).not.toBeChecked();
  const largeur = () => mien.evaluate(() => document.documentElement.scrollWidth);
  expect(await largeur()).toBeLessThanOrEqual(390);

  // L'invité ne voit pas la rubrique, ni la palette ; le droit donné la montre.
  await reglages(invite, "Appareils");
  await expect(invite.locator("section.appareil")).toBeVisible();
  await expect(invite.locator("section.acces")).toHaveCount(0);
  await sienne.getByLabel("Tablette est à moi").check();
  await expect(sienne.getByLabel("Tablette peut changer les réglages")).toBeDisabled();
  await invite.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(invite.locator("section.acces")).toBeVisible();
  await sienne.getByLabel("Tablette est à moi").uncheck();
  await expect(sienne.getByLabel("Tablette peut changer les réglages")).toBeEnabled();
  await invite.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(invite.locator("section.acces")).toHaveCount(0);

  // Se retirer le droit, puis l'accès : dit ce que l'on perd, et se renonce.
  const case_ = sienne.getByLabel("Mon téléphone est à moi");
  await case_.click();
  const question = sienne.getByRole("alertdialog");
  await expect(question).toContainText("C'est le seul appareil à toi");
  await expect(case_).toBeChecked();
  await question.getByRole("button", { name: "Annuler" }).tap();
  await expect(question).toHaveCount(0);
  await case_.click();
  await question.getByRole("button", { name: "Il n'est plus à moi" }).tap();
  await expect(sienne).toHaveCount(0);
  await expect(mien.locator("section.appareil")).toBeVisible();
  // La machine le lui rend.
  await page.reload();
  const ici = await ouvrirReglages(page);
  await ici.getByLabel("Mon téléphone est à moi").check();
  await expect(ici.getByLabel("Mon téléphone peut changer les réglages")).toBeDisabled();
  await mien.reload();
  const encore = await ouvrirSection(mien);
  await encore.getByRole("button", { name: "Retirer cet appareil" }).tap();
  await encore.getByRole("alertdialog").getByRole("button", { name: "Me retirer" }).tap();
  await expect(mien.getByText("Cet appareil n'est plus associé à Binome.")).toBeVisible();

  await page.reload();
  await ouvrirReglages(page);
  await ici.getByRole("button", { name: "Retirer Tablette" }).click();
  await ici.getByRole("button", { name: "Retirer pour de bon" }).click();
  await expect(ici.locator("[data-appareil]")).toHaveCount(0);
  await ici.getByRole("button", { name: "Fermer l'accès" }).click();
  await expect(ici.getByRole("button", { name: "Ouvrir l'accès" })).toBeVisible();
  await Promise.all([c1.close(), c2.close()]);
});

test("sans Tailscale, les étapes s'affichent et « vérifier » débloque l'ouverture", async ({ page }) => {
  let installe = false;
  await page.route("**/api/acces", async (r) => {
    const etat = await (await r.fetch()).json();
    if (!installe) etat.tailscale = { installe: false, nom: null, commandes: [] };
    await r.fulfill({ json: etat });
  });
  const section = await ouvrirReglages(page);
  await parTailscale(section);
  await expect(section.getByRole("link", { name: "tailscale.com/download" })).toBeVisible();
  await expect(section.getByRole("button", { name: "Ouvrir l'accès" })).toBeDisabled();
  installe = true;
  await section.getByRole("button", { name: "C'est fait, vérifier" }).click();
  await expect(section.getByRole("button", { name: "Ouvrir l'accès" })).toBeEnabled();
  await expect(section.getByRole("link")).toHaveCount(0);
});
