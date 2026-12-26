import { type Page, expect, test } from "@playwright/test";

import { MODELES, entetes, simuler } from "./projets-faux";
import { reglages, reglagesProjet } from "./rubriques";

// Les modèles de projet à cocher (docs/modeles-de-projet.md), l'interface seule :
// e2e/projets-faux.ts répond à la place du moteur, d'après le contrat du § 6.

const HARDWARE = { id: "hardware", nom: "Conception hardware", version: 1, options: ["electronique"] };

async function accueil(page: Page, nom = "") {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
}
async function nouveau(page: Page, nom = "") {
  await accueil(page, nom);
  await page.getByRole("button", { name: "Partir d'un modèle…" }).click();
  return page.getByRole("dialog", { name: "Nouveau projet" });
}
async function dansProjet(page: Page, nom: string) {
  await accueil(page, nom);
  await page.locator(".new-project input").press("Enter");
  await expect(page.locator(".status.online")).toBeVisible();
  return new URL(page.url()).searchParams.get("projet")!;
}
async function ajouter(page: Page) {
  await page.getByRole("button", { name: "Options du canevas" }).click();
  await page.getByRole("button", { name: "Ajouter au projet…" }).click();
  return page.getByRole("dialog", { name: "Ajouter au projet" });
}
const elements = (page: Page) => page.locator(".element");

test("un projet vierge : un nom, Entrée, depuis l'accueil ou la fenêtre", async ({ page }) => {
  const faux = await simuler(page);
  await dansProjet(page, "Vierge direct");
  expect(faux.dernier("/projects")).toEqual({ name: "Vierge direct" });
  const f = await nouveau(page, "Vierge");
  // Le nom déjà tapé suit, le champ a le focus, « Projet vierge » est choisi.
  await expect(f.getByLabel("Nom", { exact: true })).toHaveValue("Vierge");
  await expect(f.getByLabel("Nom", { exact: true })).toBeFocused();
  await expect(f.getByRole("radio", { name: "Projet vierge" })).toBeChecked();
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Nom du projet")).toHaveValue("Vierge");
  expect(faux.dernier("/projects")).toEqual({ name: "Vierge" });
  expect(faux.dernier("/apercu")).toBeUndefined();
});

test("un projet hardware avec une sous-option, tout au clavier", async ({ page }) => {
  const faux = await simuler(page);
  const f = await nouveau(page, "Sonde");
  await expect(f.getByRole("radio")).toHaveCount(6);
  await page.keyboard.press("Tab");
  await expect(f.getByRole("radio", { name: "Projet vierge" })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(f.getByRole("radio", { name: "Conception hardware" })).toBeChecked();
  const cochee = (nom: string) => f.getByRole("checkbox", { name: nom, exact: true });
  await expect(cochee("Électronique")).toBeChecked();
  await expect(cochee("Simulation RF")).not.toBeChecked();
  await expect(f.getByRole("status").filter({ hasText: "cartes" })).toHaveText("9 cartes, 4 notes et 3 sous-canevas");

  await page.keyboard.press("Tab");
  await expect(cochee("Électronique")).toBeFocused();
  await expect(cochee("Électronique")).toHaveAccessibleDescription(/^Schéma, circuit/);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  // Une sous-case s'annonce dans le groupe de son option.
  await expect(f.getByRole("group", { name: "Sous-options de Électronique" }).getByRole("checkbox", { name: "Simulation RF" })).toBeFocused();
  await page.keyboard.press("Space");
  await expect(f.getByRole("img", { name: /^Électronique › Simulation RF : note .*carte Paramètres S/ })).toBeVisible();

  // Décocher l'option emporte la sous-option, qui la ramène.
  await cochee("Électronique").uncheck();
  await expect(cochee("Simulation RF")).not.toBeChecked();
  await cochee("Simulation RF").check();
  await expect(cochee("Électronique")).toBeChecked();

  // Aller voir un autre modèle garde les cases.
  await f.getByRole("radio", { name: "Jeu vidéo" }).check();
  await expect(cochee("Conception")).toBeChecked();
  await f.getByRole("radio", { name: "Conception hardware" }).check();
  await expect(cochee("Simulation RF")).toBeChecked();
  await cochee("Simulation RF").press("Enter");
  await expect(page.getByLabel("Nom du projet")).toHaveValue("Sonde");
  expect(faux.dernier("/projects")).toEqual({
    name: "Sonde",
    modele: "hardware",
    options: ["electronique", "electronique/rf", "mecanique", "firmware"],
  });
});

test("l'aperçu ignore une réponse dépassée, dit son erreur et se redemande", async ({ page }) => {
  const faux = await simuler(page);
  const f = await nouveau(page);
  await f.getByRole("radio", { name: "Apprentissage" }).check();
  await expect(f.getByText("Canevas principal")).toBeVisible();
  // La première réponse (avec le firmware) arrive après la seconde.
  let lacher = () => {};
  const attente = new Promise<void>((ok) => (lacher = ok));
  let finie = false;
  faux.sur["/apercu"] = async (r) => {
    const { options } = r.request().postDataJSON() as { options: string[] };
    const avec = options.includes("firmware");
    if (avec) await attente;
    const boite = { x: 0, y: 0, w: 50, h: 50, genre: "carte", titre: avec ? "Dépassée" : "Actuelle", modele: null, plan: null };
    await r.fulfill({ json: { largeur: 100, hauteur: 100, boites: [boite] } });
    if (avec) finie = true;
  };
  await f.getByRole("radio", { name: "Conception hardware" }).check();
  const apercu = f.getByRole("region", { name: "Aperçu du canevas" });
  await expect(apercu).toHaveAttribute("aria-busy", "true");
  await f.getByRole("checkbox", { name: "Firmware" }).uncheck();
  await expect(apercu.locator(".plan-boite")).toHaveText(["Actuelle"]);
  lacher();
  await expect.poll(() => finie).toBe(true);
  await page.evaluate(() => new Promise((ok) => setTimeout(ok, 200)));
  await expect(apercu.locator(".plan-boite")).toHaveText(["Actuelle"]);
  await expect(apercu).toHaveAttribute("aria-busy", "false");

  faux.sur["/apercu"] = (r) => r.fulfill({ status: 400, body: "Option inconnue : « firmware »." });
  await f.getByRole("checkbox", { name: "Firmware" }).check();
  await expect(apercu.getByRole("alert")).toContainText("Option inconnue : « firmware ».");
  delete faux.sur["/apercu"];
  await apercu.getByRole("button", { name: "Réessayer" }).click();
  await expect(apercu.locator(".plan")).toHaveCount(4);
});

test("sans les modèles, un projet vierge se crée ; un refus se lit", async ({ page }) => {
  const faux = await simuler(page);
  faux.sur["/modeles-de-projet"] = (r) => r.fulfill({ status: 500, body: "Le dossier des modèles est illisible." });
  const f = await nouveau(page, "Malgré tout");
  await expect(f.getByRole("alert")).toContainText("Le dossier des modèles est illisible.");
  await expect(f.getByRole("radio")).toHaveCount(1);
  delete faux.sur["/modeles-de-projet"];
  await f.getByRole("button", { name: "Réessayer" }).click();
  await expect(f.getByRole("radio")).toHaveCount(6);
  await f.getByRole("radio", { name: "Conception logicielle" }).check();
  faux.sur["/api/projects"] = (r) => r.fulfill({ status: 400, body: "Le modèle a changé." });
  await f.getByRole("button", { name: "Créer le projet" }).click();
  await expect(f.getByRole("alert")).toHaveText("Création impossible : Le modèle a changé.");
  delete faux.sur["/api/projects"];
  await f.getByRole("button", { name: "Créer le projet" }).click();
  await expect(page.getByLabel("Nom du projet")).toHaveValue("Malgré tout");
});

test("une option s'ajoute, se montre et s'annule d'un geste", async ({ page }) => {
  const faux = await simuler(page, HARDWARE);
  const id = await dansProjet(page, "Ajout");
  const f = await ajouter(page);
  await expect(f.getByRole("radio", { name: "Conception hardware" })).toBeChecked();
  // Déjà là : pas de case, sauf pour la reposer.
  await expect(f.getByText("déjà dans le projet")).toHaveCount(1);
  await expect(f.getByRole("checkbox", { name: "Électronique", exact: true })).toHaveCount(0);
  await expect(f.getByRole("button", { name: "Ajouter" })).toBeDisabled();
  await f.getByRole("checkbox", { name: "Simulation RF" }).check();
  await f.getByRole("button", { name: "Ajouter" }).click();
  await expect(f).toBeHidden();
  expect(faux.dernier("/options")).toEqual({ modele: "hardware", options: ["electronique/rf"], encore: false });
  await expect(page.getByText("Ajouté : Électronique › Simulation RF.")).toBeVisible();
  await expect(elements(page)).toHaveCount(5);
  await expect(page.locator(".element.selected")).toHaveCount(5);
  await page.locator(".avis-canevas").getByRole("button", { name: "Annuler" }).click();
  await expect(elements(page)).toHaveCount(0);
  await page.keyboard.press("Control+Shift+z");
  await expect(elements(page)).toHaveCount(5);
  await page.keyboard.press("Control+z");
  await expect(elements(page)).toHaveCount(0);

  // La reposer se demande ; un refus laisse la fenêtre ouverte, et ses cases.
  await ajouter(page);
  await f.getByRole("checkbox", { name: "Poser de nouveau Électronique" }).check();
  faux.sur["/options"] = (r) => r.fulfill({ status: 409, body: "Le projet est archivé." });
  await f.getByRole("button", { name: "Ajouter" }).click();
  await expect(f.getByRole("alert")).toHaveText("Ajout impossible : Le projet est archivé.");
  await expect(f.getByRole("checkbox", { name: "Poser de nouveau Électronique" })).toBeChecked();
  expect(faux.dernier("/options")).toEqual({ modele: "hardware", options: ["electronique"], encore: true });

  // Un agent venu avec l'option part et revient avec elle.
  const agents = async () => {
    const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
    return projets.find((p: { id: string }) => p.id === id).agents.map((a: { name: string }) => a.name);
  };
  const avant = await agents();
  faux.sur["/options"] = async (r) => {
    const p = (await (await page.request.get("/api/projects", { headers: entetes })).json()).find((p: { id: string }) => p.id === id);
    const neuf = { id: "a-relecteur", name: "Relecteur", harness: "opencode", model: null, effort: null };
    const ecrit = await page.request.put(`/api/projects/${id}/settings`, { headers: entetes, data: { agents: [...p.agents, neuf], archived: false } });
    expect(await ecrit.text()).toContain("Relecteur");
    await r.fulfill({ json: { elements: [], agents: ["Relecteur"], flux: [], reglages: [] } });
  };
  await f.getByRole("radio", { name: "Conception logicielle" }).check();
  await f.getByRole("checkbox", { name: "Agent relecteur" }).check();
  await f.getByRole("button", { name: "Ajouter" }).click();
  await expect(page.getByText("Ajouté : Agent relecteur (1 agent).")).toBeVisible();
  await expect(page.locator(".project-agents")).toContainText("Relecteur");
  await page.getByRole("button", { name: "Annuler", exact: true }).last().click();
  await expect.poll(agents).toEqual(avant);
  await expect(page.locator(".project-agents")).not.toContainText("Relecteur");
  await page.keyboard.press("Control+Shift+z");
  await expect.poll(agents).toEqual([...avant, "Relecteur"]);
});

test("le clic droit sur le fond mène aussi à l'ajout", async ({ page }) => {
  await simuler(page);
  await dansProjet(page, "Clic droit");
  await page.locator(".viewport").click({ button: "right", position: { x: 20, y: 20 } });
  await page.getByRole("menuitem", { name: "Ajouter au projet…" }).click();
  await expect(page.getByRole("dialog", { name: "Ajouter au projet" }).getByRole("radio").first()).toBeChecked();
});

test("un projet se garde comme modèle, qui s'efface en deux clics", async ({ page }) => {
  const faux = await simuler(page);
  await dansProjet(page, "Station météo");
  const r = await reglagesProjet(page, "Export et modèle");
  await expect(r.getByLabel("Nom du modèle")).toHaveValue("Station météo");
  await expect(page.getByText("Enregistré automatiquement.")).toHaveCount(0);
  await r.getByLabel("Description").fill("  Capteurs et relevés. ");
  await r.getByRole("button", { name: "Garder ce projet" }).click();
  await expect(r.getByText("« Station météo » est gardé.")).toBeVisible();
  expect(faux.dernier("/modele-de-projet")).toEqual({ nom: "Station météo", description: "Capteurs et relevés.", etat: false });
  faux.sur["/modele-de-projet"] = (x) => x.fulfill({ status: 400, body: "Ce projet est vide." });
  await r.getByLabel("Avec le contenu des cartes").check();
  await r.getByLabel("Avec le contenu des cartes").press("Enter");
  await expect(r.getByRole("alert")).toHaveText("Ce projet est vide.");
  expect(faux.dernier("/modele-de-projet").etat).toBe(true);

  const f = await nouveau(page);
  await f.getByRole("radio", { name: "Conception logicielle" }).check();
  await expect(f.getByRole("button", { name: /Effacer/ })).toHaveCount(0);
  await f.getByRole("radio", { name: "Carte capteurs" }).check();
  await f.getByRole("button", { name: "Effacer ce modèle" }).click();
  expect(faux.appels.some((a) => a.route.startsWith("DELETE"))).toBe(false);
  await f.getByRole("button", { name: "Effacer pour de bon" }).click();
  await expect(f.getByRole("radio")).toHaveCount(5);
  await expect(f.getByRole("radio", { name: "Projet vierge" })).toBeChecked();
  expect(faux.appels.map((a) => a.route)).toContain("DELETE /api/modeles-de-projet/carte-capteurs");
});

test("les ajouts des agents se règlent pour l'application et le projet", async ({ page }) => {
  // Le réglage est celui du contrat ; le moteur le reçoit tel quel.
  const envois: any[] = [];
  const lire = async (route: string) => (await page.request.get(route, { headers: entetes })).json();
  await page.route(/\/api\/(settings|projects\/[^/]+\/settings)$/, async (r) => {
    if (r.request().method() === "GET") {
      const s = await lire("/api/settings");
      return r.fulfill({ json: { projectOptions: "demander", ...s } });
    }
    const corps = r.request().postDataJSON();
    envois.push(corps);
    if (r.request().url().includes("/projects/")) {
      const id = r.request().url().split("/").at(-2);
      const p = (await lire("/api/projects")).find((p: { id: string }) => p.id === id);
      return r.fulfill({ json: { ...p, ...corps } });
    }
    return r.fulfill({ json: corps });
  });
  await accueil(page);
  const app = await reglages(page, "Sécurité et conteneurs");
  await expect(app.getByLabel("Approbation : Option ajoutée au projet")).toHaveValue("demander");
  await app.getByLabel("Approbation : Option ajoutée au projet").selectOption("refuser");
  await expect.poll(() => envois.at(-1)?.projectOptions).toBe("refuser");
  await page.keyboard.press("Escape");
  await dansProjet(page, "Réglage");
  const projet = await reglagesProjet(page, "Comportement");
  const champ = projet.getByLabel("Approbation : options ajoutées au projet (Projet)", { exact: true });
  await expect(champ).toHaveValue("demander");
  await champ.selectOption("autoriser");
  await expect.poll(() => envois.at(-1)?.projectOptions).toBe("autoriser");
  await projet.getByRole("button", { name: "Hériter : Approbation : options ajoutées au projet (Projet)" }).click();
  await expect.poll(() => "projectOptions" in envois.at(-1)).toBe(false);
  // Les réponses en route finissent avant la page.
  await page.unrouteAll({ behavior: "wait" });
});

test("la demande d'un agent dit l'option et ce qu'elle pose", async ({ page }) => {
  let envoyer = (_: object) => {};
  const recus: string[] = [];
  await page.routeWebSocket(/\/ws\/projects\//, (ws) => {
    const moteur = ws.connectToServer();
    ws.onMessage((m) => (typeof m === "string" && recus.push(m), moteur.send(m)));
    envoyer = (m) => ws.send(JSON.stringify(m));
  });
  await dansProjet(page, "Demande");
  envoyer({
    type: "permission", requestId: "r1", agentId: "a", messageId: "m", kind: "projectOptions", remember: false,
    title: "Ajouter « Simulation RF » au projet (Conception hardware)",
    detail: "- sous-canevas « Électronique »\n  - sous-canevas « Simulation RF »\n    - note : Demande l'adaptation à l'agent\n    - carte « Paramètres S » (graphique)\n    - carte « Paramètres » (tableau)",
    options: [{ optionId: "oui", name: "Autoriser", kind: "allow_once" }, { optionId: "non", name: "Refuser", kind: "reject_once" }],
  });
  const carte = page.getByRole("group", { name: "Demande d'autorisation" });
  await expect(carte).toContainText("Option ajoutée au projet");
  await expect(carte).toContainText("Ajouter « Simulation RF » au projet (Conception hardware)");
  await expect(carte.getByRole("region", { name: "Détail de la demande" })).toContainText("carte « Paramètres S » (graphique)");
  await carte.getByRole("button", { name: "Autoriser" }).click();
  await expect.poll(() => recus.map((m) => JSON.parse(m)).find((m) => m.type === "permit")).toEqual({ type: "permit", requestId: "r1", optionId: "oui" });
});

test.describe("sur téléphone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("tout tient en une colonne, avec des cibles de 44 px", async ({ page }) => {
    const faux = await simuler(page, HARDWARE);
    // Des noms longs, que rien ne coupe.
    const long = "Électroniquedepuissanceetdecommandeàhautefréquence";
    faux.modeles = MODELES.map((m) => (m.id === "hardware" ? { ...m, nom: long, options: m.options.map((o) => ({ ...o, nom: `${o.nom}${long}` })) } : m));
    const tient = async () => {
      const trop = await page.evaluate(() =>
        [...document.querySelectorAll('[role="dialog"], [role="dialog"] :not(.plan *):not(select *)')]
          .filter((e) => e.getClientRects().length > 0 && (e.getBoundingClientRect().right > innerWidth + 1 || e.getBoundingClientRect().left < -1))
          .map((e) => e.className || e.tagName),
      );
      expect(trop).toEqual([]);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    };
    const f = await nouveau(page, "Poche");
    await f.getByRole("radio", { name: long }).tap();
    await expect(f.locator(".plan").first()).toBeVisible();
    await tient();
    for (const cible of [f.getByRole("radio").first(), f.getByRole("checkbox").first(), f.getByRole("button", { name: "Créer le projet" })])
      expect((await cible.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await f.getByRole("button", { name: "Créer le projet" }).tap();
    await page.getByRole("tab", { name: "Canevas" }).tap();
    const a = await ajouter(page);
    await expect(a.getByText("déjà dans le projet")).toBeVisible();
    await tient();
    // Le bouton retour ferme la fenêtre, pas le projet.
    await page.goBack();
    await expect(a).toBeHidden();
    await expect(page.locator(".barre-nom")).toHaveText("Poche");
  });
});
