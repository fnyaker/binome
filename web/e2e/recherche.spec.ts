import { type Page, expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { entetes, la, outil, projet } from "./reperes";

// La carte Recherche (docs/recherche.md) sur le vrai moteur : poser la question,
// suivre les agents, lire le rapport. Le faux harness ne sait pas chercher : le
// flux du projet, le même que le livré, lui dit quoi répondre.

test.use({ viewport: { width: 1440, height: 900 } });

const capture = async (page: Page, nom: string) => {
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};

const QUESTION = "Une pompe à chaleur air-eau vaut-elle le coup pour une maison de 1975 non isolée, en Bretagne ?";
const PLAN = {
  comprise: "Rentabilité et confort d'une pompe à chaleur air-eau dans une maison peu isolée, sous un climat doux.",
  piste_1: "Rendement réel d'une pompe à chaleur air-eau selon l'isolation et la température des radiateurs.",
  piste_2: "Coût de l'installation, aides en vigueur et prix de l'énergie en Bretagne.",
  piste_3: "Ce qui la rendrait mauvaise : pannes, bruit, mesures décevantes en maison ancienne.",
};
const CONSTATS = { constats: [{ fait: "Un fait", url: "https://exemple.fr/a", titre: "Une page" }] };
const RAPPORT = {
  reponse: "Oui, si tu isoles d'abord le toit : sans cela, l'économie est faible et l'appareil surdimensionné [1][3].",
  rapport:
    "## Le rendement\n\nLe climat breton convient : il gèle peu, et le rendement mesuré reste autour de **3** [1]. Il tombe vers 2,3 quand les radiateurs doivent chauffer à 65 °C [2].\n\n| Travaux | Économie par an |\n| --- | --- |\n| Pompe seule | 300 à 500 euros [2] |\n| Toit isolé, puis pompe | 900 à 1 200 euros [1, 3] |\n\n## L'ordre des travaux\n\n1. Isoler le toit.\n2. Refaire le calcul des pertes.\n3. Choisir la puissance.",
  sources: [
    { titre: "Mesures de rendement en maison individuelle", url: "https://www.exemple.fr/etudes/rendement", date: "2026-02-11", verifiee: true },
    { titre: "Radiateurs haute température et pompes à chaleur", url: "https://thermique.exemple.org/radiateurs", date: "2025-09-30", verifiee: false },
    { titre: "Isoler avant de changer de chauffage", url: "https://logement.exemple.gouv/isoler", date: "", verifiee: true },
  ],
  limites: "Les aides changent chaque année : montants à vérifier avant de signer.",
  confiance: "moyenne",
};

/** Le flux livré, où chaque agent dit ce qu'on lui donne. */
function flux(dit: Record<string, unknown>) {
  const f = JSON.parse(readFileSync(join(import.meta.dirname, "../../crates/binome-flux/livres/recherche-approfondie.json"), "utf8"));
  for (const n of f.noeuds) {
    if (n.sorte !== "agent") continue;
    const d = dit[n.nom] ?? { Plan: PLAN, Recoupement: { verifies: [] }, Synthèse: RAPPORT, "Réponse rapide": RAPPORT }[n.nom as string] ?? CONSTATS;
    n.params = { ...n.params, agent: "Assistant", consigne: typeof d === "string" ? d : `dis:${JSON.stringify(d)}` };
  }
  return f;
}

/** Un projet, ce flux et une carte Recherche. */
async function ouvrir(page: Page, nom: string, dit: Record<string, unknown> = {}) {
  const agent = await projet(page, nom);
  // Validé d'avance, le temps de le créer : les essais suivants gardent leurs réglages.
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  const regler = (data: object) => page.request.put("/api/settings", { headers: entetes, data });
  await regler({ ...reglages, approvals: { ...reglages.approvals, flow: "auto" } });
  await outil(page, agent, "creer_flux", { flux: flux(dit) });
  await regler(reglages);
  const id = (await outil(page, agent, "creer_carte", { modele: "recherche", x: 40, y: 40 })).split(" ")[1];
  const c = la(page, id);
  await expect(c.getByLabel("Ce que tu veux savoir")).toBeVisible();
  return { agent, id, c };
}

const etatDe = async (page: Page, agent: string, id: string) => JSON.parse(/^État : (.*)$/m.exec(await outil(page, agent, "lire_carte", { id }))![1]);

test("une question se pose, se suit agent par agent, et revient avec ses sources", async ({ page }) => {
  // La synthèse attend un accord : le temps de regarder la recherche en route.
  const { agent, id, c } = await ouvrir(page, "Recherche", { Recoupement: "permission:WebSearch" });
  await expect(c.getByRole("button", { name: "Lancer la recherche" })).toBeDisabled();
  await expect(c.getByLabel("Lire le web sans me demander")).not.toBeChecked();
  await c.getByLabel("Ce que tu veux savoir").fill(QUESTION);
  await capture(page, "recherche-question");
  await c.getByRole("button", { name: "Lancer la recherche" }).click();

  const etapes = c.getByRole("listitem");
  await expect(etapes).toHaveText([/^Plan/, /^Piste 1/, /^Piste 2/, /^Piste 3/, /^Recoupement/, /^Synthèse/]);
  await expect(etapes.nth(1)).toContainText(PLAN.piste_1);
  await expect(etapes.nth(4)).toContainText("Attend ton accord");
  await expect(etapes.nth(5)).toContainText("À venir");
  await capture(page, "recherche-en-route");
  // L'accord se donne sur la carte. La réponse n'a pas la forme demandée : le
  // recoupement échoue, et la synthèse vient quand même.
  await etapes.nth(4).getByRole("button", { name: "Autoriser" }).click();
  await expect(c.getByRole("article", { name: "Rapport" })).toBeVisible({ timeout: 20_000 });

  await expect(c.getByRole("heading", { name: QUESTION })).toBeVisible();
  await expect(c.getByText("Confiance moyenne")).toBeVisible();
  await expect(c.getByRole("link", { name: "Source 2 : Radiateurs haute température" }).first()).toHaveAttribute("href", "https://thermique.exemple.org/radiateurs");
  await expect(c.getByText("Sources 2 sur 3 recoupées")).toBeVisible();
  await expect(c.getByRole("link", { name: "Isoler avant de changer de chauffage", exact: true })).toHaveAttribute("rel", "noopener noreferrer");
  await capture(page, "recherche-rapport");
  expect((await etatDe(page, agent, id))["recherche:rapport"].confiance).toBe("moyenne");

  // La suivante reprend la question ; sans la lancer, le rapport reste.
  await c.getByRole("button", { name: "Nouvelle recherche" }).click();
  await expect(c.getByLabel("Ce que tu veux savoir")).toHaveValue(QUESTION);
  await expect(c.getByLabel("Ce que tu veux savoir")).toBeFocused();
  await c.getByRole("button", { name: "Revenir au rapport" }).click();
  await expect(c.getByRole("article", { name: "Rapport" })).toBeVisible();
  await page.reload();
  await expect(c.getByRole("article", { name: "Rapport" })).toBeVisible();
});

test("une recherche rapide lit le web sans demander, si l'humain l'a coché", async ({ page }) => {
  const { c } = await ouvrir(page, "Recherche rapide", { "Réponse rapide": "permission:WebSearch" });
  const chercher = async (web: boolean) => {
    await c.getByLabel("Ce que tu veux savoir").fill("Quel temps fait-il ?");
    await c.getByRole("radio", { name: /^Rapide/ }).check();
    await c.getByLabel("Lire le web sans me demander").setChecked(web);
    await c.getByRole("button", { name: "Lancer la recherche" }).click();
  };
  await chercher(false);
  await expect(c.getByRole("listitem")).toHaveText([/^Réponse rapide\s*Attend ton accord/]);
  await c.getByRole("button", { name: "Arrêter" }).click();
  await expect(c.getByRole("alert")).toContainText("La recherche est arrêtée.");
  // La question reste, l'accord d'une fois non.
  await expect(c.getByLabel("Ce que tu veux savoir")).toHaveValue("Quel temps fait-il ?");
  await expect(c.getByRole("radio", { name: /^Rapide/ })).toBeChecked();
  await expect(c.getByLabel("Lire le web sans me demander")).not.toBeChecked();
  // Cochée, rien n'est demandé : l'agent répond, mal, et la carte le dit.
  await chercher(true);
  await expect(c.getByRole("alert")).toContainText("n'a pas la forme demandée");
  await capture(page, "recherche-echec");
});

test("un agent propose une recherche, l'humain la lance ; un refus se dit", async ({ page }) => {
  const agent = await projet(page, "Recherche proposée");
  const etat = { "recherche:demande": { question: "Quel capteur choisir ?", rapide: true } };
  const id = (await outil(page, agent, "creer_carte", { modele: "recherche", x: 40, y: 40 })).split(" ")[1];
  await outil(page, agent, "modifier_carte", { id, etat });
  const c = la(page, id);
  await expect(c.getByLabel("Ce que tu veux savoir")).toHaveValue("Quel capteur choisir ?");
  await expect(c.getByRole("radio", { name: /^Rapide/ })).toBeChecked();
  await page.route("**/cartes/*/flux", (r) => r.fulfill({ status: 409, body: "Le moteur est occupé." }));
  await c.getByLabel("Ce que tu veux savoir").press("Control+Enter");
  await expect(c.getByRole("alert")).toContainText("Le moteur est occupé.");
  await expect(c.getByLabel("Ce que tu veux savoir")).toHaveValue("Quel capteur choisir ?");
});

test("la palette pose une carte Recherche", async ({ page }) => {
  await projet(page, "Recherche palette");
  await page.keyboard.press("Control+K");
  await expect(page.getByRole("combobox", { name: "Chercher ou agir" })).toBeFocused();
  await page.keyboard.type("recherche sur le web");
  await expect(page.getByRole("option", { selected: true })).toHaveText(/Lancer une recherche sur le web/);
  await page.keyboard.press("Enter");
  await expect(page.locator(".carte-corps.recherche").getByLabel("Ce que tu veux savoir")).toBeVisible();
});

test.describe("au téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la question et le rapport tiennent dans l'écran", async ({ page }) => {
    const agent = await projet(page, "Recherche téléphone");
    const poser = async (titre: string) => (await outil(page, agent, "creer_carte", { modele: "recherche", titre })).split(" ")[1];
    await poser("Neuve");
    const id = await poser("Finie");
    await outil(page, agent, "modifier_carte", { id, etat: { "recherche:demande": { question: QUESTION }, "recherche:rapport": RAPPORT } });
    await page.locator(".barre-vues").getByRole("tab", { name: "Cartes" }).tap();
    await expect(page.locator(".liste-cartes li")).toHaveCount(2);
    for (const [titre, attendu] of [["Neuve", "Façon de chercher"], ["Finie", "Confiance moyenne"]]) {
      await page.locator(".liste-cartes li", { hasText: titre }).getByRole("button").tap();
      const ouverte = page.locator(".carte-ouverte");
      await expect(ouverte.getByText(attendu)).toBeVisible();
      expect(await ouverte.locator(".rech-page").evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
      await capture(page, `recherche-telephone-${titre.toLowerCase()}`);
      await page.goBack();
    }
  });
});
