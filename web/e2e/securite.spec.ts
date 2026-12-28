import { type Page, expect, test } from "@playwright/test";

import { reglagesProjet, rubrique } from "./rubriques";

// Sécurité (docs/securite.md) : arrêt d'urgence et approbations, sur le vrai
// moteur avec le faux harness. Les réglages changés le sont au niveau du
// projet : les autres tests gardent ceux de l'application.

const agent = (p: Page) => p.locator("article.chat-message[data-author-kind='agent']");

async function ecrire(p: Page, texte: string) {
  await p.locator('textarea[aria-label="Message"]').fill(texte);
  await p.locator('button[aria-label="Envoyer"]').click();
}

async function projet(page: Page, nom: string) {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  // Écrire les réglages seulement s'il le faut : un autre test peut les changer en même temps.
  if (reglages.defaultHarness !== "opencode") {
    const res = await page.request.put("/api/settings", {
      headers: entetes,
      data: { ...reglages, defaultHarness: "opencode" },
    });
    expect(res.ok()).toBeTruthy();
  }
  await page.goto("/#token=e2e");
  // Toujours visible, même sur la liste des projets.
  await expect(page.getByRole("button", { name: "Arrêt d'urgence" })).toBeVisible();
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}

test("l'arrêt d'urgence arrête l'agent en plein tour, par le bouton puis par le raccourci", async ({ page }) => {
  await projet(page, "Urgence");
  await ecrire(page, "fais-le lent");
  await expect(agent(page)).toHaveAttribute("data-status", "streaming", { timeout: 15_000 });

  await page.getByRole("button", { name: "Arrêt d'urgence" }).click();
  await expect(agent(page)).toHaveAttribute("data-status", "cancelled");
  await expect(page.locator(".emergency-report")).toHaveText("Arrêté : 1 agent, 0 conteneur.");
  await expect(page.locator(".system-text").last()).toContainText("Rien ne repart seul");
  await expect(page.locator(".agent-pill")).toHaveAttribute("data-state", "idle");

  // L'humain relance en écrivant ; le raccourci arrête de nouveau.
  await ecrire(page, "encore lent");
  await expect(agent(page).nth(1)).toHaveAttribute("data-status", "streaming", { timeout: 15_000 });
  await page.locator("textarea[aria-label='Message']").focus();
  await page.keyboard.press("Control+Shift+Backspace");
  await expect(agent(page).nth(1)).toHaveAttribute("data-status", "cancelled");
});

test("une suppression attend l'accord, et « la première fois » retient l'accord", async ({ page }) => {
  await projet(page, "Approbation");

  // L'agent ajoute une note, puis demande à la supprimer : une carte s'affiche.
  await ecrire(page, 'outil:json ajouter_note {"texte":"à garder","x":40,"y":40}');
  await expect(agent(page).locator(".md")).toContainText("ajoutée", { timeout: 15_000 });
  const reponse = (await agent(page).locator(".md").textContent()) ?? "";
  const id = /Note (\S+) ajoutée/.exec(reponse)![1];
  await expect(page.locator(".element.note")).toHaveCount(1);
  await ecrire(page, `outil:json supprimer_element {"id":"${id}"}`);
  const carte = page.locator(".permission-card[data-kind='delete']");
  await expect(carte).toBeVisible({ timeout: 15_000 });
  await expect(carte.locator(".permission-kind")).toHaveText("Suppression");
  await expect(carte.locator(".permission-title")).toHaveText(`Supprimer la note « à garder » (${id})`);
  await expect(carte.locator(".permission-remember")).toHaveCount(0);
  await carte.getByRole("button", { name: "Refuser" }).click();
  await expect(carte).toHaveCount(0);
  await expect(agent(page).nth(1).locator(".md")).toContainText("L'humain a refusé", { timeout: 15_000 });
  await expect(page.locator(".element.note")).toHaveCount(1);

  // Le projet remplace le réglage de l'application : « la première fois ».
  const reglages = await reglagesProjet(page, "Comportement");
  const ligne = reglages.locator("[data-cle='approvals.permission']");
  await expect(ligne.locator(".etat-herite")).toHaveText("Hérité");
  await reglages.getByLabel("Approbation : demandes du harness (Projet)").selectOption("first");
  await expect(ligne.locator(".etat-herite")).toHaveText("Remplacé");
  await page.keyboard.press("Escape");

  await ecrire(page, "demande la permission");
  const demande = page.locator(".permission-card[data-kind='permission']");
  await expect(demande).toBeVisible({ timeout: 15_000 });
  await expect(demande.locator(".permission-remember")).toHaveText("Ton accord sera retenu pour cet agent.");
  await demande.getByRole("button", { name: "Autoriser" }).click();
  await expect(agent(page).nth(2).locator(".md")).toContainText("Autorisé", { timeout: 15_000 });
  // Retenu : la demande suivante passe seule.
  await ecrire(page, "demande encore la permission");
  await expect(agent(page).nth(3).locator(".md")).toContainText("Autorisé", { timeout: 15_000 });
  await expect(page.locator(".permission-card")).toHaveCount(0);

  // « Hériter » rend le réglage de l'application.
  await reglagesProjet(page, "Comportement");
  await reglages.getByRole("button", { name: "Hériter : Approbation : demandes du harness (Projet)" }).click();
  await expect(ligne.locator(".etat-herite")).toHaveText("Hérité");
  // Un agent remplace le projet, puis en hérite de nouveau.
  await reglages.getByLabel("Niveau des réglages").selectOption({ label: "Agent Assistant" });
  const memoire = reglages.locator("[data-cle='memory']");
  await expect(memoire.locator(".etat-herite")).toHaveText("Hérité");
  await reglages.getByLabel("Mémoire par conteneur (Mo) (Assistant)").selectOption("none");
  await expect(memoire.locator(".etat-herite")).toHaveText("Remplacé");
  await reglages.getByRole("button", { name: "Hériter : Mémoire par conteneur (Mo) (Assistant)" }).click();
  await expect(memoire.locator(".etat-herite")).toHaveText("Hérité");
  await expect
    .poll(async () => {
      const liste = await (await page.request.get("/api/projects", { headers: { "x-binome-token": "e2e" } })).json();
      const p = liste.find((p: { name: string }) => p.name === "Approbation");
      return "approvals" in p || "memory" in p.agents[0];
    })
    .toBe(false);
});

test("un commit d'agent montre ses fichiers et son message avant de partir", async ({ page }) => {
  await projet(page, "Commit");
  const entetes = { "x-binome-token": "e2e" };
  const projets = await (await page.request.get("/api/projects", { headers: entetes })).json();
  const git = `/api/projects/${projets.find((p: { name: string }) => p.name === "Commit").id}/code/git`;
  const poster = async (suite: string, data: object) => {
    const res = await page.request.post(git + suite, { headers: entetes, data });
    expect(res.ok(), await res.text()).toBeTruthy();
    return res.json();
  };
  await page.request.post(git.replace("code/git", "recettes/proposer"), { headers: entetes, data: {} });
  await page.request.put(git.replace("code/git", "recettes/montrer"), {
    headers: entetes,
    data: { commande: "true", dossier: "", port: null },
  });
  await poster("/depot", {});
  const identite = { nom: "Ada", email: "ada@exemple.fr" };
  await poster("/commit", { message: "Recettes", chemins: [".binome/recettes.json"], identite });
  await page.request.put(git.replace("code/git", "recettes/montrer"), {
    headers: entetes,
    data: { commande: "false", dossier: "", port: null },
  });

  await ecrire(page, 'outil:json commiter {"message":"Change la recette\\n\\nElle échouait."}');
  const carte = page.locator(".permission-card[data-kind='commit']");
  await expect(carte.locator(".permission-kind")).toHaveText("Commit Git", { timeout: 15_000 });
  await expect(carte.locator(".permission-title")).toHaveText("Commiter 1 fichier sur « main »");
  await expect(carte.getByRole("region", { name: "Détail de la demande" })).toHaveText(
    "Change la recette\n\nElle échouait.\n\n.binome/recettes.json (modifié)",
  );
  await carte.getByRole("button", { name: "Autoriser" }).click();
  await expect(carte).toHaveCount(0);
  await expect(agent(page).locator(".md")).toContainText("sur « main » : 1 fichier.", { timeout: 15_000 });
  const etat = await (await page.request.get(git, { headers: entetes })).json();
  expect(etat.commits.map((c: { titre: string }) => c.titre)).toEqual(["Change la recette", "Recettes"]);
});

const enTetes = { "x-binome-token": "e2e" };

async function idDuProjet(page: Page, nom: string): Promise<string> {
  const projets = await (await page.request.get("/api/projects", { headers: enTetes })).json();
  return projets.find((p: { name: string }) => p.name === nom).id;
}

test("un agent perd des outils et des commandes ; la demande se répond aussi dans le canevas", async ({ page }) => {
  await projet(page, "Droits");
  const reglages = await reglagesProjet(page, "Comportement");
  await reglages.getByLabel("Niveau des réglages").selectOption({ label: "Agent Assistant" });
  await reglages.getByLabel("Outils de Binome (Assistant) : Git").uncheck();
  await expect(reglages.locator("[data-cle='toolsOff'] .etat-herite")).toHaveText("Remplacé");
  const interdites = reglages.getByLabel("Commandes interdites (Assistant)");
  await expect(reglages.locator("[data-cle='commandBlock']")).toContainText("Binome ne voit que les commandes que le harness lui demande");
  await interdites.fill("docker *");
  await interdites.blur();
  await expect(reglages.locator("[data-cle='commandBlock'] .etat-herite")).toHaveText("Remplacé");
  await page.keyboard.press("Escape");

  await ecrire(page, 'outil:json commiter {"message":"x"}');
  await expect(agent(page).locator(".md")).toContainText(/a retiré cet outil/, { timeout: 15_000 });
  await ecrire(page, "commande:docker rm base");
  await expect(agent(page).nth(1).locator(".md")).toContainText("Refusé", { timeout: 15_000 });
  await expect(page.locator(".system-text").last()).toContainText("commande interdite");

  // Toujours demandée, fil replié : l'avis du canevas suffit.
  await ecrire(page, "commande:sudo apt install x");
  const avis = page.locator(".avis-accord");
  await expect(avis).toContainText(/Assistant attend ton accord\s: Terminal/, { timeout: 15_000 });
  const dansLeFil = page.locator(".chat-message .permission-card");
  await expect(dansLeFil.locator(".permission-detail")).toContainText("sudo apt install x");
  await expect(dansLeFil.getByRole("button", { name: "Toujours autoriser" })).toHaveCount(0);
  await avis.getByRole("button", { name: "Répondre" }).click();
  await avis.getByRole("button", { name: "Autoriser" }).click();
  // Une seule demande : répondue ici, elle n'attend plus nulle part.
  await expect(page.locator(".permission-card")).toHaveCount(0);
  await expect(avis).toHaveCount(0);
  await expect(agent(page).nth(2).locator(".md")).toContainText("Autorisé", { timeout: 15_000 });
});

test("l'avis du canevas rouvre le fil sur la demande", async ({ page }) => {
  await projet(page, "Avis");
  await ecrire(page, "commande:sudo ls");
  const avis = page.locator(".avis-accord");
  await expect(avis).toBeVisible({ timeout: 15_000 });
  await page.getByRole("button", { name: "Replier la conversation" }).click();
  await expect(page.locator(".chat-message")).toHaveCount(0);
  await avis.getByRole("button", { name: "Voir dans le fil" }).click();
  await expect(page.locator(".chat-message .permission-card")).toBeInViewport();
});

test("un accord retenu se voit et s'oublie", async ({ page }) => {
  await projet(page, "Accords");
  const reglages = await reglagesProjet(page, "Comportement");
  const liste = reglages.locator("[data-groupe='Accords retenus']");
  await expect(liste).toContainText("Aucun accord retenu.");
  await reglages.getByLabel("Approbation : demandes du harness (Projet)").selectOption("first");
  await expect(reglages.locator("[data-cle='approvals.permission'] .etat-herite")).toHaveText("Remplacé");
  await page.keyboard.press("Escape");
  await ecrire(page, "demande la permission");
  await page.locator(".chat-message .permission-card").getByRole("button", { name: "Autoriser" }).click({ timeout: 15_000 });
  await expect(agent(page).locator(".md")).toContainText("Autorisé", { timeout: 15_000 });

  await reglagesProjet(page, "Comportement");
  await expect(liste).toContainText("Assistant");
  await liste.getByRole("button", { name: "Oublier : Autorisation du harness (Assistant)" }).click();
  await expect(liste).toContainText("Aucun accord retenu.");
  await page.keyboard.press("Escape");
  await ecrire(page, "demande encore la permission");
  await expect(page.locator(".chat-message .permission-card")).toBeVisible({ timeout: 15_000 });
});

test("la fiche d'un agent avertit quand il cumule les risques, et le projet dit ce que deviennent ses secrets", async ({ page }) => {
  // Un nom à lui : un passage d'avant sur le même moteur y laisse son projet.
  const nom = `Risques ${Date.now()}`;
  await projet(page, nom);
  const id = await idDuProjet(page, nom);
  const reglages = await reglagesProjet(page, "Agents");
  await expect(reglages.locator(".fiche")).toHaveCount(1);
  await expect(reglages.locator(".fiche-risque")).toHaveCount(0);
  await page.keyboard.press("Escape");
  const secret = { project: id, name: "JETON_RISQUE", value: "valeur-longue" };
  expect((await page.request.put("/api/secrets", { headers: enTetes, data: secret })).ok()).toBeTruthy();
  await reglagesProjet(page, "Agents");
  const risque = reglages.locator(".fiche-risque");
  // Conteneur filtré : rien à craindre.
  await expect(reglages.locator(".fiche")).toHaveCount(1);
  await expect(risque).toHaveCount(0);
  await rubrique(reglages, "Comportement");
  await reglages.getByLabel("Conteneurs (Projet)", { exact: true }).selectOption("off");
  await expect(reglages.locator("[data-cle='containers'] .etat-herite")).toHaveText("Remplacé");
  await rubrique(reglages, "Agents");
  await expect(risque).toContainText("secrets JETON_RISQUE");
  await expect(risque).toContainText("le faire tourner dans un conteneur");
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: "← Projets" }).click();
  await page.getByRole("button", { name: `Supprimer ${nom}`, exact: true }).click();
  await expect(page.getByRole("dialog")).toContainText("Les valeurs de ses secrets restent d'ici là dans le trousseau");
});
