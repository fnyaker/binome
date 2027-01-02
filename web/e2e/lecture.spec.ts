import { type Locator, type Page, expect, test } from "@playwright/test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { options, son } from "./navigateur";
import { projet } from "./reperes";
import { reglages, reglagesProjet } from "./rubriques";

// Lire les messages à voix haute (docs/lecture.md), avec une fausse voix (un
// la) et le faux harness. `dis:` fait dire une phrase à l'agent.

const MICRO = join(mkdtempSync(join(tmpdir(), "binome-e2e-lecture-")), "micro.wav");
// La parole vient tard : même sur une machine lente, la lecture a le temps de
// commencer. Coupée avant sa première phrase, le moteur n'en saurait rien.
writeFileSync(MICRO, son(48_000, [[5, false], [1.2, true], [12, false]]));
test.use({ viewport: { width: 1440, height: 900 }, launchOptions: { executablePath: process.env.PW_CHROMIUM || undefined, args: options(MICRO) } });

const entetes = { "x-binome-token": "e2e" };
const champ = (p: Page) => p.locator('textarea[aria-label="Message"]');
const barre = (p: Page) => p.getByRole("group", { name: "Lecture à voix haute" }).filter({ has: p.getByRole("button", { name: "Arrêter la lecture" }) });
const messageDe = (p: Page, qui: "human" | "agent") => p.locator(`article.chat-message[data-author-kind="${qui}"]`);
const capture = async (p: Page, nom: string) => {
  if (process.env.BINOME_CAPTURES) await p.screenshot({ path: join(process.env.BINOME_CAPTURES, `${nom}-${test.info().project.name}.png`) });
};

const lireReglages = async (page: Page) => (await page.request.get("/api/settings", { headers: entetes })).json();
async function regler(page: Page, patch: Record<string, unknown>) {
  const actuels = await lireReglages(page);
  const res = await page.request.put("/api/settings", { headers: entetes, data: { ...actuels, ...patch } });
  expect(res.ok()).toBeTruthy();
}
const DEPART = { speech: "button", speechVoice: "auto", speechSpeed: 100, speechLanguage: "auto", voiceReply: false };

test.beforeEach(({ page }) => regler(page, { ...DEPART, voiceEngine: "binome", modelsDir: mkdtempSync(join(tmpdir(), "binome-e2e-modeles-")) }));
test.afterEach(({ page }) => regler(page, { ...DEPART, voiceDelay: 800, modelsDir: null }));

async function installer(page: Page, id: string) {
  await page.request.post(`/api/voix/modeles/${id}`, { headers: entetes });
  await expect
    .poll(async () => (await (await page.request.get("/api/voix", { headers: entetes })).json()).models.find((m: { id: string }) => m.id === id).state)
    .toBe("installed");
}
/** Les phrases demandées au moteur. */
function demandes(page: Page) {
  const lues: { texte: string; agent: string | null }[] = [];
  page.on("request", (r) => r.url().endsWith("/api/voix/lire") && lues.push(r.postDataJSON()));
  return lues;
}
async function ecrire(page: Page, texte: string) {
  await champ(page).fill(texte);
  await champ(page).press("Enter");
}

const LONG = "Voici **le résumé**. Il tient en trois phrases bien assez longues pour être entendues. Et `voilà` la fin de cette histoire.";

test("le bouton d'un message le lit ; sans voix, il en propose une", async ({ page }) => {
  await projet(page, "Lecture");
  const lues = demandes(page);
  await ecrire(page, `dis:${LONG}`);
  const reponse = messageDe(page, "agent").last();
  await expect(reponse).toHaveAttribute("data-status", "done");
  // Éteint par défaut : rien ne se lit tout seul.
  await page.waitForTimeout(500);
  expect(lues).toEqual([]);

  await reponse.hover();
  await reponse.getByRole("button", { name: "Lire le message" }).click();
  const manque = page.getByRole("dialog", { name: "Installer une voix" });
  await expect(manque).toContainText("Pour lire à voix haute, il manque une voix");
  await expect(manque.getByRole("button", { name: "Fermer" })).toBeFocused();
  await expect(manque.locator(".modele")).toHaveCount(1);
  await capture(page, "voix-manquante");
  await manque.getByRole("button", { name: "Installer Fausse voix" }).click();
  // Installée, elle lit ce qui était demandé.
  await expect(manque).toBeHidden();
  await expect(barre(page)).toContainText("Voici le résumé.");
  await expect(barre(page)).toContainText("Il tient en trois phrases");
  await capture(page, "lecture");
  const arret = reponse.getByRole("button", { name: "Arrêter la lecture" });
  await expect(arret).toBeVisible();
  await arret.click();
  await expect(barre(page)).toBeHidden();
  expect(lues.at(-1)!.texte).toBe("Et voilà la fin de cette histoire.");

  // Jusqu'au bout, elle se tait seule ; mon message se lit aussi.
  const MOI = "Mon message, le temps de le voir.";
  await ecrire(page, MOI);
  // Pas « le dernier » : il peut ne pas être encore arrivé.
  const mien = messageDe(page, "human").filter({ hasText: MOI });
  await mien.hover();
  await mien.getByRole("button", { name: "Lire le message" }).click();
  await expect(barre(page)).toContainText(MOI);
  // Le son simulé avance moins vite que l'horloge quand la machine peine.
  await expect(barre(page)).toBeHidden({ timeout: 15_000 });
});

test("la réponse se lit pendant qu'elle s'écrit, et se tait dès que j'écris", async ({ page }) => {
  await installer(page, "lecture");
  await regler(page, { speech: "auto" });
  await projet(page, "Lecture continue");
  const lues = demandes(page);
  await ecrire(page, "raconte lentement");
  const reponse = messageDe(page, "agent").last();
  await expect(barre(page)).toContainText("Je regarde le canevas.");
  await expect(reponse).toHaveAttribute("data-status", "streaming");
  await expect(barre(page)).toContainText("Il est vide.");
  await expect(barre(page)).toContainText("Le plan est prêt.", { timeout: 10_000 });
  await expect(barre(page)).toBeHidden();
  // Les phrases, une fois chacune ; ni les outils ni la réflexion.
  expect(lues.map((l) => l.texte)).toEqual(["Je regarde le canevas.", "Il est vide.", "J'écris le plan.", "Le plan est prêt."]);
  expect(lues[0].agent).toBeTruthy();

  await ecrire(page, `dis:${LONG}`);
  await expect(barre(page)).toContainText("Il tient");
  await champ(page).pressSequentially("j");
  await expect(barre(page)).toBeHidden();
  await page.waitForTimeout(500);
  await expect(barre(page)).toBeHidden();
  await champ(page).fill("");

  // Panneau replié : elle continue, et s'arrête d'un clic.
  await ecrire(page, `dis:${LONG}`);
  await expect(barre(page)).toBeVisible();
  await page.getByRole("button", { name: "Replier la conversation" }).click();
  await expect(barre(page)).toContainText("Il tient");
  await capture(page, "lecture-repliee");
  await barre(page).getByRole("button", { name: "Arrêter la lecture" }).click();
  await expect(barre(page)).toBeHidden();

  // La page rechargée ne relit rien.
  const avant = lues.length;
  await page.reload();
  await page.getByRole("button", { name: "Ouvrir la conversation" }).or(champ(page)).first().waitFor();
  await page.waitForTimeout(700);
  expect(lues).toHaveLength(avant);
});

test("arrêter l'agent le fait taire", async ({ page }) => {
  await installer(page, "lecture");
  await regler(page, { speech: "auto" });
  await projet(page, "Lecture arrêtée");
  await ecrire(page, "raconte lentement");
  await expect(barre(page)).toBeVisible();
  await messageDe(page, "agent").last().getByRole("button", { name: "Arrêter Assistant" }).click();
  await expect(barre(page)).toBeHidden();
});

test("une panne de la voix se dit et se ferme", async ({ page }) => {
  await installer(page, "lecture");
  await projet(page, "Lecture en panne");
  await ecrire(page, "dis:Bonjour.");
  await page.route("**/api/voix/lire", (r) => r.fulfill({ status: 503, body: "lecture : le modèle est abîmé" }));
  const reponse = messageDe(page, "agent").last();
  await expect(reponse).toHaveAttribute("data-status", "done");
  await reponse.hover();
  await reponse.getByRole("button", { name: "Lire le message" }).click();
  const avis = page.locator(".lecture-barre [role=alert]");
  await expect(avis).toContainText("le modèle est abîmé");
  await capture(page, "lecture-erreur");
  await page.getByRole("button", { name: "Fermer l'avis" }).click();
  await expect(avis).toBeHidden();
});

test("les réglages : essayer la voix, en donner une à un agent, tout couper", async ({ page }) => {
  await projet(page, "Réglages de lecture");
  let fenetre = await reglages(page, "Voix");
  const groupe = fenetre.getByRole("group", { name: "Lire à voix haute" });
  await expect(groupe).toContainText("Pas encore de voix");
  await expect(groupe.getByRole("button", { name: "Essayer" })).toBeDisabled();
  await groupe.getByRole("button", { name: "Installer Fausse voix" }).click();
  await expect(groupe).toContainText("Tout se passe sur ce PC.");
  await fenetre.getByLabel("Lecture : voix").selectOption({ label: "Homme 2, Fausse voix" });
  await expect.poll(async () => (await lireReglages(page)).speechVoice).toBe("lecture:m2");
  // Un robot tape pendant que le réglage d'avant s'enregistre encore.
  await expect(async () => {
    await fenetre.getByLabel("Lecture : vitesse").fill("150");
    await fenetre.getByLabel("Lecture : vitesse").press("Tab");
    await expect.poll(async () => (await lireReglages(page)).speechSpeed, { timeout: 1000 }).toBe(150);
  }).toPass();
  const lue = page.waitForResponse("**/api/voix/lire");
  await groupe.getByRole("button", { name: "Essayer" }).click();
  expect((await lue).ok()).toBe(true);
  await expect(groupe.getByRole("button", { name: "Arrêter" })).toBeVisible();
  await groupe.scrollIntoViewIfNeeded();
  await capture(page, "reglages-voix");
  await expect(groupe.getByRole("button", { name: "Essayer" })).toBeVisible();
  await page.keyboard.press("Escape");

  // Une voix pour cet agent.
  fenetre = await reglagesProjet(page, "Comportement");
  await expect(fenetre.getByText("Lire à voix haute").first()).toBeVisible();
  await fenetre.getByLabel("Chercher un réglage").fill("voix qui lit");
  await fenetre.getByLabel("Chercher un réglage").press("Enter");
  await capture(page, "reglages-projet");
  await fenetre.getByLabel("Niveau des réglages").selectOption({ label: "Agent Assistant" });
  await fenetre.locator('[data-reglage="Voix qui lit"]').getByRole("combobox").selectOption({ label: "Femme 3, Fausse voix" });
  await expect
    .poll(async () => {
      const l = await (await page.request.get("/api/projects", { headers: entetes })).json();
      return l.find((p: { name: string }) => p.name === "Réglages de lecture").agents[0].speechVoice;
    })
    .toBe("lecture:f3");
  await page.keyboard.press("Escape");

  // « Jamais » : plus aucun bouton.
  await ecrire(page, "dis:Bonjour.");
  await expect(messageDe(page, "agent").last()).toHaveAttribute("data-status", "done");
  await expect(page.locator(".lire")).toHaveCount(2);
  fenetre = await reglages(page, "Voix");
  await fenetre.getByLabel("Lecture : quand").selectOption("off");
  await page.keyboard.press("Escape");
  await expect(page.locator(".lire")).toHaveCount(0);
});

test("la conversation vocale lit la réponse, et parler la coupe", async ({ page }) => {
  await installer(page, "faux");
  await installer(page, "lecture");
  await projet(page, "Conversation lue");
  await ecrire(page, `dis:${"Une longue phrase de plus pour que la lecture dure. ".repeat(12)}`);
  await expect(messageDe(page, "agent").last()).toHaveAttribute("data-status", "done");
  const envois: string[] = [];
  page.on("websocket", (ws) => ws.url().includes("/ws/voix/") && ws.on("framesent", (f) => typeof f.payload === "string" && envois.push(f.payload)));
  await regler(page, { voiceReply: true, voiceDelay: 3000 });
  await page.locator("button.converser").click();
  const conversation = page.getByRole("region", { name: "Conversation vocale" });
  const lire = conversation.getByRole("button", { name: "Lire les réponses" });
  await expect(lire).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".conversation-etat")).toContainText("J'écoute.");
  const longue = messageDe(page, "agent").first();
  await longue.hover();
  await longue.getByRole("button", { name: "Lire le message" }).click();
  await expect(barre(page)).toBeVisible();
  await capture(page, "conversation-lue");
  await expect(barre(page)).toBeHidden({ timeout: 20_000 });
  await expect(page.locator(".conversation-etat, .conversation-texte").first()).toBeVisible();
  // Le moteur a su ce qui se lisait, puis que ça s'est tu.
  await expect.poll(() => envois.filter((e) => e.includes('"lecture"')).at(-1)).toBe('{"type":"lecture","texte":null}');
  expect(envois.some((e) => e.includes("Une longue phrase de plus"))).toBe(true);
  // La demande partie, la réponse se lit d'elle-même.
  await expect(messageDe(page, "human")).toHaveCount(2, { timeout: 15_000 });
  await expect(barre(page)).toContainText("Reçu", { timeout: 10_000 });
  await lire.click();
  await expect(lire).toHaveAttribute("aria-pressed", "false");
  await expect(barre(page)).toBeHidden();
});

const SANS_ONNX = "ONNX Runtime introuvable : installe le paquet onnxruntime (1.24 ou plus) ou donne son chemin dans ORT_DYLIB_PATH";

/** Ce que Binome dit de ses modèles, changé par `patch`. */
async function modelesVus(page: Page, patch: Record<string, unknown>) {
  const st = await (await page.request.get("/api/voix", { headers: entetes })).json();
  st.models = st.models.map((m: object) => ({ ...m, ...patch }));
  await page.route(/\/api\/voix(\?projet=.*)?$/, (r) => r.fulfill({ json: st }));
}
/** Rien ne dépasse du panneau, ni lui de l'écran. */
async function tient(panneau: Locator) {
  const depasse = await panneau.evaluate((p) => {
    const bord = p.getBoundingClientRect();
    return [p, ...p.querySelectorAll("*")]
      .filter((e) => e.getBoundingClientRect().right > Math.min(bord.right, innerWidth) + 1 || e.getBoundingClientRect().left < bord.left - 1)
      .map((e) => `${e.tagName}.${e.className}`);
  });
  expect(depasse).toEqual([]);
  const b = (await panneau.boundingBox())!;
  expect(b.y).toBeGreaterThanOrEqual(0);
}
async function demanderLecture(page: Page) {
  await ecrire(page, "dis:Bonjour.");
  const reponse = messageDe(page, "agent").last();
  await expect(reponse).toHaveAttribute("data-status", "done");
  await reponse.hover();
  await reponse.getByRole("button", { name: "Lire le message" }).click();
}

for (const [ou, largeur] of [["ordinateur", 1440], ["téléphone", 390]] as const) {
  test.describe(`panneau de la voix, ${ou}`, () => {
    test.use({ viewport: { width: largeur, height: 844 } });

    test("sans de quoi lire, il dit ce qui manque et ne propose rien d'inutile", async ({ page }) => {
      await projet(page, `Sans ONNX ${ou}`);
      await modelesVus(page, { usable: false, reason: SANS_ONNX });
      await demanderLecture(page);
      const manque = page.getByRole("dialog", { name: "Lecture à voix haute impossible" });
      await expect(manque.getByRole("heading")).toHaveText("Ce PC ne peut pas encore lire à voix haute");
      await expect(manque.getByRole("alert")).toHaveText(`${SANS_ONNX}.`);
      await expect(manque).toContainText("relance Binome");
      await expect(manque.locator(".modele")).toHaveCount(0);
      await expect(manque.getByRole("button", { name: /Installer/ })).toHaveCount(0);
      await tient(manque);
      await capture(page, `voix-impossible-${largeur}`);
      await manque.getByRole("button", { name: "Fermer" }).click();

      // La dictée dit la même chose.
      await page.getByRole("button", { name: "Dicter" }).click();
      const dictee = page.getByRole("dialog", { name: "Dictée impossible" });
      await expect(dictee.getByRole("alert")).toHaveText(`${SANS_ONNX}.`);
      await expect(dictee.locator(".modele")).toHaveCount(0);
      await tient(dictee);
      await capture(page, `dictee-impossible-${largeur}`);
    });

    test("un état long passe à la ligne", async ({ page }) => {
      await projet(page, `État long ${ou}`);
      await modelesVus(page, { state: "error", message: `écriture refusée dans /home/${"dossier-sans-espace".repeat(5)} : le disque est plein` });
      await demanderLecture(page);
      const manque = page.getByRole("dialog", { name: "Installer une voix" });
      await expect(manque).toContainText("le disque est plein");
      await tient(manque);
      await capture(page, `voix-erreur-${largeur}`);
    });
  });
}

test.describe("clavier du téléphone ouvert", () => {
  test.use({ viewport: { width: 390, height: 340 } });

  test("les panneaux du fil défilent au lieu de sortir de l'écran", async ({ page }) => {
    await projet(page, "Petit écran");
    // Le dernier choix du menu, au clavier.
    await champ(page).pressSequentially("/");
    const menu = page.getByRole("listbox", { name: "Commandes" });
    await tient(menu);
    await champ(page).press("ArrowUp");
    const dernier = menu.getByRole("option").last();
    await expect(dernier).toHaveAttribute("aria-selected", "true");
    await expect(dernier).toBeInViewport({ ratio: 0.9 });
    await champ(page).press("Home");
    await champ(page).fill("");

    const st = await (await page.request.get("/api/voix", { headers: entetes })).json();
    st.models = Array.from({ length: 6 }, (_, i) => ({ ...st.models.find((m: { usage: string }) => m.usage === "transcription"), id: `m${i}`, name: `Modèle ${i}` }));
    await page.route(/\/api\/voix(\?projet=.*)?$/, (r) => r.fulfill({ json: st }));
    await page.getByRole("button", { name: "Dicter" }).click();
    const panneau = page.getByRole("dialog", { name: "Installer un modèle de transcription" });
    await expect(panneau.locator(".modele")).toHaveCount(6);
    await tient(panneau);
    await panneau.getByRole("button", { name: "Installer Modèle 5" }).scrollIntoViewIfNeeded();
    await expect(panneau.getByRole("button", { name: "Installer Modèle 5" })).toBeInViewport();
  });
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("lire, changer de vue, se taire", async ({ page }) => {
    await installer(page, "lecture");
    await projet(page, "Lecture au doigt");
    await champ(page).fill(`dis:${LONG}`);
    await page.getByRole("button", { name: "Envoyer", exact: true }).tap();
    const reponse = messageDe(page, "agent").last();
    await expect(reponse).toHaveAttribute("data-status", "done");
    const lire = reponse.getByRole("button", { name: "Lire le message" });
    const taille = (await lire.boundingBox())!;
    expect(Math.min(taille.width, taille.height)).toBeGreaterThanOrEqual(44);
    await lire.tap();
    await expect(barre(page)).toContainText("Il tient");
    await capture(page, "telephone-lecture");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.locator(".barre-vues").getByRole("tab", { name: "Canevas" }).tap();
    await expect(barre(page)).toBeInViewport();
    await capture(page, "telephone-ailleurs");
    await barre(page).getByRole("button", { name: "Arrêter la lecture" }).tap();
    await expect(barre(page)).toBeHidden();

    await page.getByRole("button", { name: "Ouvrir le panneau du projet" }).tap();
    const fenetre = await reglages(page, "Voix");
    await fenetre.getByRole("group", { name: "Lire à voix haute" }).scrollIntoViewIfNeeded();
    await capture(page, "telephone-reglages");
  });
});
