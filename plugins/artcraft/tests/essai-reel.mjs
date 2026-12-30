// L'essai dans le vrai Binome : installe un paquet, pose sa carte sur un vrai
// fichier, l'ouvre, le modifie, l'enregistre, relit le disque. À lancer à la main :
//   node tests/essai-reel.mjs <appli> <paquet> <fichier> <dossier des captures>
// BINOME : le moteur (target/debug/binome) ; PW_CHROMIUM : le navigateur ;
// PORT : 7391 par défaut (le suivant sert les cartes).
// TELEPHONE=1 : ouvre seulement, en 390 px de large. SANS_WEBGL=1 : montre la
// carte sans fichier, puis l'échec d'un navigateur sans WebGL.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

const { chromium } = createRequire(new URL("../../../web/package.json", import.meta.url))("playwright-core");
const [, , appli, paquet, fichier, captures] = process.argv;
const PORT = Number(process.env.PORT || 7391);
const MOTEUR = process.env.BINOME || new URL("../../../target/debug/binome", import.meta.url).pathname;
const NOM = basename(fichier);
/** Par appli : son modèle, sa modification, sa copie refusée, et où la relire. */
const TEXTE = "AJOUT DEPUIS BINOME";
const { modele, changer, copie, piece } = {
  wordcraft: { modele: "document", changer: ["text.insert", { text: `${TEXTE} ` }], copie: ["file.exportPdf", {}], piece: "word/document.xml" },
  gridcraft: { modele: "classeur", changer: ["cell.set", { cell: "D1", value: TEXTE }], copie: ["file.exportPdf", {}], piece: "xl/*" },
  // Sans commandes ni texte à relire : un trait de pinceau, et l'image change.
  photocraft: { modele: "image" },
  deckcraft: { modele: "presentation", changer: ["insert.textBox", { text: TEXTE }], copie: ["file.export", { path: "d.pdf" }], piece: "ppt/slides/*.xml" },
}[appli];

const racine = mkdtempSync(join(tmpdir(), "artcraft-reel-"));
const [donnees, maison] = ["donnees", "maison"].map((n) => join(racine, n));
mkdirSync(donnees);
mkdirSync(maison);
mkdirSync(captures, { recursive: true });
const journal = [];
const moteur = spawn(MOTEUR, ["--port", PORT, "--no-open", "--no-agents", "--token", "essai", "--data", donnees], {
  env: { PATH: "/usr/bin:/bin", HOME: maison, BINOME_TROUSSEAU: "memoire" },
  stdio: ["ignore", "pipe", "pipe"],
});
for (const s of [moteur.stdout, moteur.stderr]) s.on("data", (d) => journal.push(String(d)));
const base = `http://127.0.0.1:${PORT}`;
const api = async (methode, chemin, corps) => {
  const brut = Buffer.isBuffer(corps);
  const r = await fetch(base + chemin, {
    method: methode,
    headers: { "x-binome-token": "essai", ...(corps && !brut ? { "content-type": "application/json" } : {}) },
    body: brut ? corps : corps && JSON.stringify(corps),
  });
  const texte = await r.text();
  if (!r.ok) throw new Error(`${methode} ${chemin} : ${r.status} ${texte}`);
  return texte ? JSON.parse(texte) : null;
};
const dire = (...m) => console.log(`[${appli}]`, ...m);
const attendre = async (quoi, f, delai = Number(process.env.DELAI || 120_000)) => {
  for (const fin = Date.now() + delai; ; ) {
    if (await f().catch(() => false)) return;
    if (Date.now() > fin) throw new Error(`Rien vu : ${quoi}`);
    await new Promise((ok) => setTimeout(ok, 200));
  }
};
/** Toute la mémoire de ce navigateur (interface, carte, dessin), en Mio, sans
 * compter deux fois ce que ses processus partagent. */
const memoire = (marque) => {
  let total = 0;
  for (const pid of readdirSync("/proc").filter((n) => /^\d+$/.test(n)))
    try {
      if (!readFileSync(`/proc/${pid}/cmdline`, "utf8").includes(marque)) continue;
      total += parseInt(/^Pss:\s+(\d+)/m.exec(readFileSync(`/proc/${pid}/smaps_rollup`, "utf8"))[1], 10);
    } catch {
      // Le processus vient de finir.
    }
  return Math.round(total / 1024);
};

let navigateur;
try {
  await attendre("le moteur", async () => (await fetch(`${base}/api/health`)).ok, 60_000);
  const { id: projet } = await api("POST", "/api/projects", { name: `Essai ${appli}` });
  const travail = join(donnees, projet, "espace-agents");
  const surDisque = join(travail, NOM);
  mkdirSync(travail, { recursive: true });
  copyFileSync(fichier, surDisque);
  let t = Date.now();
  const examen = await api("POST", "/api/plugins/examiner", readFileSync(paquet));
  dire("examiné en", Date.now() - t, "ms ;", examen.plugin.poids, "octets ouverts ;", JSON.stringify(examen.plugin.droits), JSON.stringify(examen.plugin.remarques));
  await api("POST", "/api/plugins/installer", { empreinte: examen.plugin.empreinte, projet });
  const profil = join(racine, "profil");
  navigateur = await chromium.launchPersistentContext(profil, {
    // Le Chromium complet : sa version sans fenêtre dessine autrement.
    ...(process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : { channel: "chromium" }),
    // L'échelle par le navigateur : celle qu'émule Playwright n'atteint pas le
    // cadre des cartes, qui est dans un autre processus.
    args: [...(process.env.SANS_WEBGL ? ["--disable-3d-apis"] : []), "--force-device-scale-factor=2", `--window-size=${process.env.TELEPHONE ? "390,844" : "1440,1000"}`, "--site-per-process", "--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"],
    viewport: null,
    locale: "fr-FR",
    colorScheme: "dark",
  });
  const page = navigateur.pages()[0];
  const console_ = [];
  page.on("console", (m) => ["error", "warning"].includes(m.type()) && console_.push(m.text().slice(0, 300)));
  await page.goto(`${base}/#token=essai`);
  await page.getByText(`Essai ${appli}`, { exact: true }).first().click();
  await page.locator(".status.online").waitFor({ state: "attached" });
  await api("POST", `/api/projects/${projet}/modeles/plugin/${appli}:${modele}/poser`, { canevas: "root", x: 20, y: 20, parametres: { fichier: NOM } });
  // Au téléphone, les cartes sont en liste et s'ouvrent une par une.
  if (process.env.TELEPHONE) {
    await page.getByText("Cartes", { exact: true }).last().click();
    await page.locator(".liste-cartes li button").first().click();
  }
  const cadre = page.frameLocator(`${process.env.TELEPHONE ? ".carte-ouverte" : ".element.carte >> nth=0 >>"} iframe`);
  const image = (nom) => page.screenshot({ path: join(captures, `${appli}-${process.env.TELEPHONE ? "telephone-" : ""}${nom}.png`) });
  const texte = (id) => cadre.locator(id).textContent();

  await cadre.locator("#ouvrir").waitFor();
  await page.waitForTimeout(800);
  assert.equal(await texte("#nom"), NOM);
  await image("1-repos");
  const avant = memoire(profil);

  const ouvrir = async () => {
    const t = Date.now();
    await attendre("le logiciel ouvert", async () => (await cadre.locator("#panne").isVisible()) || (await cadre.locator("#voile").count()) === 0);
    assert.equal(await cadre.locator("#panne").isVisible(), false, await texte("#panne-cause"));
    return Date.now() - t;
  };
  if (!process.env.TELEPHONE) await page.getByRole("button", { name: "Agrandir" }).first().click();
  if (process.env.SANS_WEBGL) {
    await api("POST", `/api/projects/${projet}/modeles/plugin/${appli}:${modele}/poser`, { canevas: "root", x: 20, y: 700 });
    // Cachée derrière la carte agrandie : on lit ce qu'elle dit.
    const vide = page.frameLocator(".element.carte >> nth=1 >> iframe");
    await vide.locator("#choisir").waitFor({ state: "attached" });
    dire("sans fichier :", await vide.locator("#detail").textContent());
    await cadre.locator("#ouvrir").click();
    await cadre.locator("#panne").waitFor();
    dire("sans WebGL :", await texte("#panne"));
    await image("9-sans-webgl");
    throw null;
  }
  await cadre.locator("#ouvrir").click();
  dire("ouvert en", await ouvrir(), "ms");
  await page.waitForTimeout(5000);
  await image("3-ouvert");
  dire("mémoire du navigateur :", avant, "Mio au repos,", memoire(profil), "Mio ouvert");
  dire("état :", await texte("#statut"));
  const deborde = await cadre.locator("body").evaluate((b) => b.scrollWidth - innerWidth);
  assert.ok(deborde <= 0, `la carte déborde de ${deborde} px`);

  const executer = (nom, args) =>
    cadre.locator("body").evaluate((_, [a, n, q]) => window[a].execute(n, q).then((r) => JSON.stringify(r)?.slice(0, 200), (e) => `ERR ${e.message ?? e}`), [appli, nom, args]);
  const statut = (voulu) => attendre(`l'état « ${voulu} »`, async () => (await texte("#statut")) === voulu, 20_000);

  if (process.env.TELEPHONE) throw null;

  if (appli === "photocraft") {
    await essayerPhotoCraft();
    throw null;
  }

  // Modifier, enregistrer, relire.
  dire(changer[0], await executer(...changer));
  await statut("Modifié, pas enregistré");
  await page.waitForTimeout(1500);
  await image("4-modifie");
  const contient = (mot) => execFileSync("unzip", ["-p", surDisque, piece], { encoding: "utf8", maxBuffer: 1 << 28 }).includes(mot);
  assert.equal(contient(TEXTE), false);
  t = Date.now();
  await cadre.locator("#enregistrer").click();
  // Au réglage d'origine : Binome ne demande rien pour le fichier choisi en posant la carte.
  await statut("Enregistré");
  dire("enregistré en", Date.now() - t, "ms ;", statSync(surDisque).size, "octets ; le texte est dans le fichier :", contient(TEXTE));
  assert.ok(contient(TEXTE));
  await page.waitForTimeout(1500);
  assert.equal(await cadre.locator("#bandeau").isVisible(), false, "son propre enregistrement n'avertit pas");
  await image("6-enregistre");

  // Au clavier : le canvas a le focus, Ctrl+S enregistre.
  const boite = await cadre.locator(`#${appli}_canvas`).boundingBox();
  // Une diapositive n'a pas de texte en son milieu : on vise son sous-titre.
  if (appli === "deckcraft") await page.mouse.dblclick(boite.x + boite.width * 0.65, boite.y + boite.height * 0.6);
  // Le logiciel lit la souris image par image : un clic instantané peut lui échapper.
  else await page.mouse.click(boite.x + boite.width / 2, boite.y + boite.height * 0.55, { delay: 150 });
  await page.waitForTimeout(500);
  // La première touche ouvre la saisie d'une cellule : sans carte graphique,
  // GridCraft perd ce qui arrive avant qu'il l'ait dessinée (LISEZ-MOI.md).
  await page.keyboard.press("Z");
  await page.waitForTimeout(1000);
  await page.keyboard.type("oé", { delay: 150 });
  if (appli === "gridcraft") await page.keyboard.press("Enter");
  await page.waitForTimeout(1000);
  dire("au clavier :", await texte("#statut"));
  await page.keyboard.press("Control+s");
  await attendre("« Zoé » dans le fichier", async () => contient("Zoé"), 20_000);
  await statut("Enregistré");
  dire("Ctrl+S :", await texte("#statut"));

  await image("8-clavier");

  // Copier : le presse-papiers direct est fermé aux cartes.
  await navigateur.grantPermissions(["clipboard-read", "clipboard-write"], { origin: base });
  await page.keyboard.press("Control+a");
  await page.waitForTimeout(500);
  await page.keyboard.press("Control+c");
  await page.waitForTimeout(1000);
  dire("copié :", JSON.stringify(await page.evaluate(() => navigator.clipboard.readText()).catch((e) => e.message)).slice(0, 120));

  // Une copie (PDF) : refusée avec des mots.
  dire(copie[0], await executer(...copie));
  await page.waitForTimeout(3000);
  dire("bandeau :", (await cadre.locator("#bandeau").isVisible()) && (await texte("#bandeau-texte")));
  if (await cadre.locator("#bandeau").isVisible()) await cadre.getByRole("button", { name: "Compris" }).click();

  // Changé ailleurs pendant une modification : rien n'est perdu sans le dire.
  await executer(...changer);
  await page.waitForTimeout(800);
  writeFileSync(surDisque, readFileSync(fichier));
  await cadre.getByRole("button", { name: "Garder ma version" }).waitFor({ timeout: 10_000 });
  await image("7-conflit");
  dire("conflit :", await texte("#bandeau-texte"));
  await cadre.getByRole("button", { name: "Garder ma version" }).click();
  await cadre.locator("#enregistrer").click();
  await statut("Enregistré");
  assert.ok(contient(TEXTE), "gardé puis enregistré");
  writeFileSync(surDisque, readFileSync(fichier));
  await cadre.getByRole("button", { name: "Recharger" }).click();
  await cadre.locator("#voile").waitFor();
  dire("rechargé en", await ouvrir(), "ms ;", await texte("#statut"));

  // Étroit, puis fermé.
  await page.waitForTimeout(3000);
  await cadre.locator("#fermer").click();
  await cadre.locator("#ouvrir").waitFor();
  await page.waitForTimeout(8000);
  dire("mémoire une fois fermé :", memoire(profil), "Mio");
  dire("marques de la carte :", JSON.stringify(await page.locator(".carte-marque").allTextContents()));
  dire("console :", JSON.stringify([...new Set(console_)].slice(0, 12), null, 1));
} catch (e) {
  if (e) await echouer(e);
} finally {
  await navigateur?.close();
  moteur.kill();
  if (!process.env.GARDER) rmSync(racine, { recursive: true, force: true });
}

/** Peindre, enregistrer ; ajouter un calque, le retrouver après avoir fermé. */
async function essayerPhotoCraft() {
  const page = navigateur.pages()[0];
  const cadre = page.frameLocator(".element.carte >> nth=0 >> iframe");
  const statut = (voulu) => attendre(`l'état « ${voulu} »`, async () => (await cadre.locator("#statut").textContent()) === voulu, 60_000);
  const image = (nom) => page.screenshot({ path: join(captures, `${appli}-${nom}.png`) });
  const surDisque = () => readFileSync(join(donnees, readdirSync(donnees).find((n) => existsSync(join(donnees, n, "espace-agents", NOM))), "espace-agents", NOM));
  const calques = () => {
    const dossier = join(donnees, readdirSync(donnees).find((n) => existsSync(join(donnees, n, "espace-agents", NOM))), "espace-agents");
    const f = join(dossier, `${NOM}.psd`);
    return existsSync(f) ? readFileSync(f) : null;
  };
  const boite = await cadre.locator("#photocraft_canvas").boundingBox();
  const trait = async (haut) => {
    await page.mouse.move(boite.x + boite.width * 0.3, boite.y + boite.height * haut);
    await page.waitForTimeout(300);
    await page.mouse.down();
    await page.mouse.move(boite.x + boite.width * 0.5, boite.y + boite.height * (haut + 0.05), { steps: 15 });
    await page.waitForTimeout(150);
    await page.mouse.up();
  };
  // Il lit le clavier et la souris image par image : un geste peut lui échapper.
  const peindre = async (haut) => {
    for (let essai = 1; ; essai++) {
      // Un appui bref : tenue, la touche ne donne le pinceau que le temps de l'appui.
      await page.keyboard.press("b", { delay: 30 });
      await page.waitForTimeout(500);
      await trait(haut);
      const vu = attendre("le trait", async () => (await cadre.locator("#statut").textContent()) === "Modifié, pas enregistré", 8000);
      if (await vu.then(() => true, () => false)) return;
      dire("trait manqué, essai", essai);
      if (essai === 4) return statut("Modifié, pas enregistré");
    }
  };
  const avant = surDisque();
  dire("état :", await cadre.locator("#statut").textContent());
  await peindre(0.4);
  await image("4-modifie");
  let t = Date.now();
  await cadre.locator("#enregistrer").click();
  await statut("Enregistré");
  const plat = surDisque();
  dire("enregistré en", Date.now() - t, "ms ;", avant.length, "octets, puis", plat.length);
  assert.ok(!plat.equals(avant), "l'image a changé");
  assert.deepEqual([...plat.subarray(0, 4)], [...avant.subarray(0, 4)], "son format reste");
  assert.equal(calques(), null, "un seul calque : rien à côté");
  // Son propre enregistrement n'avertit pas, et l'état tient.
  await page.waitForTimeout(2500);
  assert.equal(await cadre.locator("#bandeau").isVisible(), false);
  assert.equal(await cadre.locator("#statut").textContent(), "Enregistré");

  // Un calque de plus, au clavier, puis Ctrl+S dans le logiciel.
  await page.mouse.move(boite.x + boite.width * 0.4, boite.y + boite.height * 0.5);
  await cadre.locator("#photocraft_canvas").focus();
  await page.keyboard.press("Control+Alt+Shift+n");
  await page.waitForTimeout(1000);
  await peindre(0.55);
  t = Date.now();
  await page.keyboard.press("Control+s");
  await attendre("les calques", async () => calques() !== null, 60_000);
  await statut("Enregistré");
  dire("avec un calque de plus, en", Date.now() - t, "ms ;", calques().length, "octets de calques");
  assert.ok(!surDisque().equals(plat));
  await image("6-enregistre");

  await cadre.locator("#fermer").click();
  await cadre.getByRole("button", { name: "Ouvrir avec ses calques" }).click();
  await attendre("la réouverture", async () => (await cadre.locator("#voile").count()) === 0);
  await page.waitForTimeout(6000);
  assert.equal(await cadre.locator("#panne").isVisible(), false);
  await image("8-rouvert");
  await peindre(0.45);
  const range = calques();
  await cadre.locator("#enregistrer").click();
  await statut("Enregistré");
  assert.ok(!calques().equals(range), "les calques suivent");
  dire("rouvert avec ses calques, modifié et enregistré");
  assert.equal(await page.getByRole("button", { name: "Autoriser" }).count(), 0);
}

async function echouer(e) {
  dire("ÉCHEC", e.stack);
  const cadre = navigateur?.pages()[0]?.frameLocator(".element.carte iframe").locator("body");
  dire("carte :", await cadre?.evaluate(async (b) => ({
    texte: b.innerText.slice(0, 400), taille: [innerWidth, innerHeight], visible: document.visibilityState,
    image: await Promise.race([new Promise((ok) => requestAnimationFrame(() => ok("oui"))), new Promise((ok) => setTimeout(() => ok("non"), 2000))]),
  }), null, { timeout: 5000 }).catch((x) => x.message));
  await navigateur?.pages()[0]?.screenshot({ path: join(captures, `${appli}-echec.png`) }).catch(() => {});
  dire(journal.join("").slice(-1500));
  process.exitCode = 1;
}
