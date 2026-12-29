import { type Locator, type Page, expect, test } from "@playwright/test";

import { rubrique } from "./rubriques";

// Binome sur un téléphone (docs/telephone.md) : vue étroite, gestes au doigt,
// approbations et arrêt d'urgence au pouce, réglages de l'appareil, application
// installable. Un téléphone simulé : écran, doigts et absence de survol.

const entetes = { "x-binome-token": "e2e" };

async function ecrire(page: Page, texte: string) {
  await page.locator('textarea[aria-label="Message"]').fill(texte);
  await page.locator('button[aria-label="Envoyer"]').tap();
}
/** L'agent (faux harness) appelle un outil MCP, depuis le fil. */
const outil = (page: Page, nom: string, args: unknown) => ecrire(page, `outil:json ${nom} ${JSON.stringify(args)}`);

async function projet(page: Page, nom: string) {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").tap();
  await expect(page.locator(".agent-pill")).toContainText("Assistant");
}

const vue = (page: Page, nom: string) => page.locator(".barre-vues").getByRole("tab", { name: nom });

/** Deux notes et une carte, posées par l'agent. */
async function garnir(page: Page) {
  // Un appel par tour : des messages en attente partent ensemble à l'agent, et
  // le faux n'exécute que le dernier.
  const reponses = page.locator("article.chat-message[data-author-kind='agent'][data-status='done']");
  const appels: [string, unknown][] = [
    ["ajouter_note", { texte: "Première note\nsa suite", x: 0, y: 0 }],
    ["ajouter_note", { texte: "Seconde note", x: 0, y: 300 }],
    ["creer_carte", { titre: "Compteur", html: "<p id='n'>quarante-deux</p>", x: 0, y: 600 }],
  ];
  for (const [i, [nom, args]] of appels.entries()) {
    await outil(page, nom, args);
    await expect(reponses).toHaveCount(i + 1, { timeout: 15_000 });
  }
  await vue(page, "Cartes").tap();
  await expect(page.locator(".liste-cartes li")).toHaveCount(3, { timeout: 15_000 });
}

/** Des doigts pour de vrai (le navigateur en fait des évènements de pointeur). */
async function doigts(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  const envoyer = (type: "touchStart" | "touchMove" | "touchEnd", points: [number, number][]) =>
    cdp.send("Input.dispatchTouchEvent", { type, touchPoints: points.map(([x, y], id) => ({ x, y, id })) });
  return {
    poser: (...p: [number, number][]) => envoyer("touchStart", p),
    lever: () => envoyer("touchEnd", []),
    /** Se pose et part aussitôt : rien n'attend entre l'appui et le premier
     * mouvement, sinon une machine lente en ferait un appui long. */
    balayer: (de: [number, number], a: [number, number]) =>
      Promise.all([envoyer("touchStart", [de]), envoyer("touchMove", [[(de[0] + a[0]) / 2, (de[1] + a[1]) / 2]]), envoyer("touchMove", [a])]),
    /** Va de `de` à `a` en plusieurs pas. */
    glisser: async (de: [number, number][], a: [number, number][]) => {
      for (let i = 1; i <= 8; i++)
        await envoyer("touchMove", de.map(([x, y], n) => [x + ((a[n][0] - x) * i) / 8, y + ((a[n][1] - y) * i) / 8]));
    },
  };
}

const sansDebord = async (page: Page, ou: string) => {
  const l = await page.evaluate(() =>
    [document.documentElement, ...document.querySelectorAll(".project, .project > *")].map((e) => [e.scrollWidth, innerWidth]),
  );
  for (const [contenu, ecran] of l) expect(contenu, `défilement horizontal : ${ou}`).toBeLessThanOrEqual(ecran);
};

/** Les commandes visibles de moins de 44 px. Le contenu du canevas suit son
 * zoom, et une case cochée par son étiquette compte avec elle. */
const tropPetites = (racine: Locator) =>
  racine.evaluate(async (r) => {
    // Un bouton touché reste un instant enfoncé, donc réduit ; une fenêtre qui
    // s'ouvre grandit encore : on attend leur taille finale.
    while (document.querySelector("button:active")) await new Promise(requestAnimationFrame);
    await Promise.all(document.getAnimations().map((a) => a.finished.catch(() => {})));
    return [...r.querySelectorAll<HTMLElement>("button, select, input, textarea, a[href], summary")]
      .filter((e) => !e.closest(".world") && e.checkVisibility({ visibilityProperty: true }) && !(e as HTMLInputElement).hidden)
      .map((e) => ({ e, b: e.getBoundingClientRect() }))
      .filter(({ e, b }) => b.width > 0 && !(e.tagName === "A" && e.closest("p")) && (b.width < 43.5 || b.height < 43.5))
      .map(({ e, b }) => `${e.outerHTML.slice(0, 90)} ${Math.round(b.width)}x${Math.round(b.height)}`);
  });

/** En bas de l'écran, là où tombe le pouce. */
async function auPouce(page: Page, l: Locator) {
  await expect(l).toBeInViewport({ ratio: 1 });
  const b = (await l.boundingBox())!;
  expect(b.y + b.height).toBeGreaterThan(page.viewportSize()!.height * 0.55);
}

for (const [largeur, hauteur] of [
  [390, 844],
  [360, 740],
]) {
  test.describe(`téléphone ${largeur}x${hauteur}`, () => {
    test.use({ viewport: { width: largeur, height: hauteur }, hasTouch: true, isMobile: true });

    test("le fil d'abord, une vue à la fois, rien ne déborde et tout se touche", async ({ page }) => {
      await page.goto("/#token=e2e");
      await expect(page.locator(".new-project input")).toBeVisible();
      await sansDebord(page, "accueil");
      expect(await tropPetites(page.locator("body"))).toEqual([]);
      // Au toucher, la teinte de l'accent, pas le bleu du navigateur.
      const teinte = await page.getByRole("button", { name: "Créer" }).evaluate((b) => {
        const temoin = document.body.appendChild(document.createElement("div"));
        temoin.style.background = "var(--accent-wash)";
        const voulue = getComputedStyle(temoin).backgroundColor;
        temoin.remove();
        return { voulue, lue: getComputedStyle(b).getPropertyValue("-webkit-tap-highlight-color") };
      });
      expect(teinte.lue).toBe(teinte.voulue);

      await projet(page, "Poche");
      await expect(vue(page, "Fil")).toHaveAttribute("aria-selected", "true");
      await expect(page.locator(".chat-panel")).toBeVisible();
      await expect(page.locator(".canvas-area")).toHaveCount(0);
      await expect(page.locator(".sidebar")).toBeHidden();
      await auPouce(page, page.getByLabel("Message", { exact: true }));
      await auPouce(page, page.getByRole("button", { name: "Envoyer" }));
      await auPouce(page, page.getByRole("button", { name: "Dicter" }));
      await auPouce(page, page.getByRole("button", { name: "Arrêt d'urgence" }));
      await sansDebord(page, "fil");
      expect(await tropPetites(page.locator("body"))).toEqual([]);

      // Un brouillon survit au passage par une autre vue.
      await page.getByLabel("Message", { exact: true }).fill("à finir");
      await vue(page, "Cartes").tap();
      await expect(page.locator(".chat-panel")).toBeHidden();
      await sansDebord(page, "cartes");
      expect(await tropPetites(page.locator("body"))).toEqual([]);
      await vue(page, "Canevas").tap();
      await expect(page.locator(".viewport")).toBeVisible();
      await expect(page.locator(".empty-hint")).toContainText("Écrire une note");
      await sansDebord(page, "canevas");
      expect(await tropPetites(page.locator("body"))).toEqual([]);
      await vue(page, "Fil").tap();
      await expect(page.getByLabel("Message", { exact: true })).toHaveValue("à finir");
    });

    test("le clavier virtuel laisse le compositeur visible", async ({ page }) => {
      await projet(page, "Clavier");
      await page.getByLabel("Message", { exact: true }).tap();
      await page.setViewportSize({ width: largeur, height: 400 });
      await expect(page.getByLabel("Message", { exact: true })).toBeInViewport({ ratio: 1 });
      await expect(page.getByRole("button", { name: "Envoyer" })).toBeInViewport({ ratio: 1 });
      await expect(page.getByRole("button", { name: "Arrêt d'urgence" })).toBeInViewport({ ratio: 1 });
    });

    test("les cartes en liste, puis une par une en plein écran", async ({ page }) => {
      await projet(page, "Liste");
      await garnir(page);
      const liste = page.locator(".liste-cartes li");
      await expect(liste.nth(0)).toContainText("Première note");
      await expect(liste.nth(0)).toContainText("Note");
      await expect(liste.nth(2)).toContainText("Compteur");
      await expect(liste.nth(2)).toContainText("Carte");
      await sansDebord(page, "liste");

      await liste.nth(0).getByRole("button").tap();
      const ouverte = page.locator(".carte-ouverte");
      await expect(ouverte.getByRole("textbox", { name: "Texte de la note" })).toHaveValue("Première note\nsa suite");
      await expect(ouverte.locator(".carte-rang")).toHaveText("1 / 3");
      await expect(ouverte.getByRole("button", { name: "Carte précédente" })).toBeDisabled();
      await expect(page.locator(".barre-vues")).toBeHidden();
      await auPouce(page, page.getByRole("button", { name: "Arrêt d'urgence" }));

      await ouverte.getByRole("button", { name: "Carte suivante" }).tap();
      await ouverte.getByRole("button", { name: "Carte suivante" }).tap();
      await expect(ouverte.locator(".carte-rang")).toHaveText("3 / 3");
      await expect(page.frameLocator(".carte-ouverte iframe").locator("#n")).toHaveText("quarante-deux");
      expect((await ouverte.locator("iframe").boundingBox())!.width).toBeGreaterThan(largeur - 10);
      await sansDebord(page, "carte ouverte");
      expect(await tropPetites(page.locator("body"))).toEqual([]);

      // Le bouton retour du navigateur ferme la carte, il ne quitte pas le projet.
      await page.goBack();
      await expect(ouverte).toHaveCount(0);
      await expect(liste).toHaveCount(3);
      await liste.nth(1).getByRole("button").tap();
      await ouverte.getByRole("button", { name: "Retour à la liste" }).tap();
      await expect(liste).toHaveCount(3);
      expect(page.url()).toContain("projet=");
    });

    test("« Retour » aussitôt après avoir fermé le code revient quand même à la liste", async ({ page }) => {
      await projet(page, "Retours pressés");
      await garnir(page);
      await page.locator(".liste-cartes li").filter({ hasText: "Compteur" }).getByRole("button").first().tap();
      const carte = page.getByRole("main", { name: "Carte ouverte" });
      await carte.getByRole("button", { name: "Code", exact: true }).tap();
      await expect(page.getByRole("dialog", { name: /Code de la carte/ })).toBeVisible();
      // Une page occupée : la fenêtre n'a pas encore rendu son entrée
      // d'historique quand le second appui arrive.
      await page.evaluate(() => {
        const fermer = [...document.querySelectorAll<HTMLElement>(".modal button")].findLast((b) => b.textContent === "Fermer")!;
        const retour = document.querySelector<HTMLElement>('[aria-label="Retour à la liste"]')!;
        const vrai = window.setTimeout;
        window.setTimeout = ((f: () => void, ms = 0) => vrai(f, ms + 300)) as typeof setTimeout;
        fermer.click();
        window.setTimeout = vrai;
        retour.click();
      });
      await expect(page.locator(".liste-cartes")).toBeVisible();
      await expect(page.getByRole("dialog")).toHaveCount(0);
      // Et l'on n'a pas quitté le projet : un panneau s'ouvre et se ferme.
      await page.getByRole("button", { name: "Ouvrir le panneau du projet" }).tap();
      await page.goBack();
      await expect(page.locator(".liste-cartes")).toBeVisible();
    });

    test("« Retour » ferme une carte même rechargée", async ({ page }) => {
      await projet(page, "Carte rechargée");
      await outil(page, "creer_carte", { titre: "Compteur", html: "<p id='n'>quarante-deux</p>", x: 0, y: 0 });
      await vue(page, "Cartes").tap();
      await page.locator(".liste-cartes li").filter({ hasText: "Compteur" }).getByRole("button").first().tap();
      const carte = page.getByRole("main", { name: "Carte ouverte" });
      const chargee = (n: number) => expect(carte.locator("iframe")).toHaveAttribute("src", new RegExp(`v=${n}$`));
      const lue = () => expect(carte.frameLocator("iframe").locator("#n")).toHaveText("quarante-deux");
      await chargee(1);
      await lue();
      // Une page rechargée dans son cadre serait une étape de plus à défaire.
      const etapes = await page.evaluate(() => history.length);
      await carte.getByRole("button", { name: "Recharger" }).tap();
      await chargee(2);
      await lue();
      expect(await page.evaluate(() => history.length)).toBe(etapes);
      await page.getByRole("button", { name: "Retour à la liste" }).tap();
      await expect(page.locator(".liste-cartes")).toBeVisible();
    });

    test("un sous-canevas s'ouvre depuis la liste, et on en revient", async ({ page }) => {
      await projet(page, "Sous");
      await vue(page, "Canevas").tap();
      await page.getByRole("button", { name: "+ Sous-canevas" }).tap();
      await expect(page.locator(".element.portal")).toHaveCount(1);
      await vue(page, "Cartes").tap();
      await page.locator(".liste-cartes li").getByRole("button", { name: /Sous-canevas/ }).tap();
      await expect(page.locator(".crumbs .active")).toHaveText("Sous-canevas");
      await expect(page.locator(".liste-cartes")).toContainText("Rien sur ce canevas");
      await page.locator(".crumbs button").first().tap();
      await expect(page.locator(".liste-cartes li")).toHaveCount(1);
    });

    test("le canevas au doigt : la vue se déplace et se pince, les éléments ne bougent pas", async ({ page }) => {
      await projet(page, "Doigts");
      await garnir(page);
      await vue(page, "Canevas").tap();
      const note = page.locator(".element.note").first();
      // La vue d'ensemble montre tout.
      for (const e of await page.locator(".element").all()) await expect(e).toBeInViewport({ ratio: 0.99 });
      const place = () => note.evaluate((e) => e.style.transform);
      const echelle = () => page.locator(".world").evaluate((e) => new DOMMatrix(getComputedStyle(e).transform).a);
      const depart = await place();
      const d = await doigts(page);

      // Un doigt posé sur une note : c'est la vue qui bouge.
      let b = (await note.boundingBox())!;
      let [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
      await d.balayer([x, y], [x + 60, y + 90]);
      await d.lever();
      await expect.poll(async () => Math.round((await note.boundingBox())!.x - b.x)).toBe(60);
      expect(Math.round((await note.boundingBox())!.y - b.y)).toBe(90);
      expect(await place()).toBe(depart);
      await expect(page.locator(".element.selected")).toHaveCount(0);

      // Deux doigts s'écartent : le zoom double, sans rien déplacer.
      const avant = await echelle();
      const [cx, cy] = [largeur / 2, 330];
      await d.poser([cx - 40, cy], [cx + 40, cy]);
      await d.glisser([[cx - 40, cy], [cx + 40, cy]], [[cx - 80, cy], [cx + 80, cy]]);
      await d.lever();
      await expect.poll(async () => (await echelle()) / avant).toBeCloseTo(2, 1);
      expect(await place()).toBe(depart);

      // « Tout voir », puis un appui long : là, la note suit le doigt.
      await page.getByRole("button", { name: "Tout voir" }).tap();
      await expect.poll(echelle).toBeCloseTo(avant, 2);
      b = (await note.boundingBox())!;
      [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
      await d.poser([x, y]);
      await expect(page.locator(".element.saisi")).toHaveCount(1);
      await d.glisser([[x, y]], [[x + 40, y + 20]]);
      await d.lever();
      await expect.poll(place).not.toBe(depart);
      await expect(page.locator(".element.saisi")).toHaveCount(0);
      await page.getByRole("button", { name: "Annuler", exact: true }).tap();
      await expect.poll(place).toBe(depart);
    });

    test("choisir un élément, le déplacer sans appui long, l'ouvrir", async ({ page }) => {
      await projet(page, "Choix");
      await garnir(page);
      await vue(page, "Canevas").tap();
      const note = page.locator(".element.note").first();
      const place = () => note.evaluate((e) => e.style.transform);
      const depart = await place();
      await expect(page.getByRole("button", { name: "Déplacer" })).toHaveCount(0);
      await note.tap();
      await expect(note).toHaveClass(/selected/);
      // Le premier appui choisit : il n'ouvre pas le clavier.
      await expect(note.locator("textarea")).not.toBeFocused();
      const deplacer = page.getByRole("button", { name: "Déplacer" });
      await auPouce(page, deplacer);
      await deplacer.tap();
      await expect(deplacer).toHaveAttribute("aria-pressed", "true");
      expect(await tropPetites(page.locator("body"))).toEqual([]);
      const b = (await note.boundingBox())!;
      const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
      const d = await doigts(page);
      await d.poser([x, y]);
      await d.glisser([[x, y]], [[x + 40, y]]);
      await d.lever();
      await expect.poll(place).not.toBe(depart);

      await page.getByRole("button", { name: "Ouvrir", exact: true }).tap();
      await expect(page.locator(".carte-ouverte").getByRole("textbox", { name: "Texte de la note" })).toBeVisible();
      await page.goBack();
      await expect(page.locator(".carte-ouverte")).toHaveCount(0);

      // « Demander à l'agent » ramène au fil, la note jointe.
      await vue(page, "Canevas").tap();
      await note.tap();
      await page.getByRole("button", { name: "Demander à l'agent" }).tap();
      await expect(page.locator(".context-chips.pending")).toContainText("Première note");
    });

    test("le panneau des projets et des agents s'ouvre par un bouton", async ({ page }) => {
      await projet(page, "Panneau");
      const panneau = page.locator(".sidebar");
      const ouvrir = page.getByRole("button", { name: "Ouvrir le panneau du projet" });
      await ouvrir.tap();
      await expect(panneau).toBeVisible();
      await expect(panneau.locator(".project-agents")).toContainText("Assistant");
      await sansDebord(page, "panneau");
      expect(await tropPetites(panneau)).toEqual([]);
      await page.goBack();
      await expect(panneau).toBeHidden();
      await ouvrir.tap();
      await panneau.getByRole("button", { name: "Fermer le panneau" }).tap();
      await expect(panneau).toBeHidden();

      // Un document s'ouvre en plein écran, et le retour le ferme.
      await ouvrir.tap();
      await panneau.getByTitle("Nouvelle section").tap();
      await panneau.getByTitle("Nouveau document").tap();
      await expect(panneau).toBeHidden();
      await expect(page.locator(".doc-panel")).toBeVisible();
      expect((await page.locator(".doc-panel").boundingBox())!.width).toBe(largeur);
      expect(await tropPetites(page.locator(".doc-panel"))).toEqual([]);
      await page.goBack();
      await expect(page.locator(".doc-panel")).toHaveCount(0);
      await expect(page.locator(".chat-panel")).toBeVisible();

      // Supprimé, il ne laisse pas un retour de trop.
      await ouvrir.tap();
      await panneau.getByText("Sans titre").tap();
      await page.locator(".doc-panel").getByRole("button", { name: "Supprimer le document" }).tap();
      await page.getByRole("dialog").getByRole("button", { name: "Supprimer" }).tap();
      await expect(page.locator(".doc-panel")).toHaveCount(0);
      await expect.poll(() => page.evaluate(() => [history.state?.couche ?? null, history.state?.retours ?? 0])).toEqual([null, 0]);
      await page.waitForTimeout(300);
      await expect(page.locator(".chat-panel")).toBeVisible();
    });

    test("les fenêtres de réglages tiennent en largeur", async ({ page }) => {
      await projet(page, "Fenêtres étroites");
      const ouvrir = page.getByRole("button", { name: "Ouvrir le panneau du projet" });
      for (const [bouton, titre] of [
        ["Réglages", "Réglages"],
        ["Réglages du projet", "Réglages du projet"],
        ["Journal d'audit", "Journal d'audit"],
      ]) {
        await ouvrir.tap();
        const b = page.locator(".sidebar").getByRole("button", { name: bouton, exact: true });
        await (titre === "Réglages du projet" ? page.locator(".sidebar").getByTitle(bouton) : b).tap();
        const fenetre = page.getByRole("dialog", { name: titre, exact: true });
        await expect(fenetre).toBeVisible();
        expect(await tropPetites(fenetre), titre).toEqual([]);
        // Chaque rubrique ; le journal n'en a pas.
        const noms = await fenetre.getByRole("tab").allInnerTexts();
        for (const nom of noms.length > 0 ? noms : [titre]) {
          if (noms.length > 0) await rubrique(fenetre, nom);
          // Le chemin d'un outil peut être bien plus long que sur cette machine.
          if (nom === "Sécurité et conteneurs")
            await fenetre.locator(".container-status").evaluate((e) => e.append(` /home/${"dossier".repeat(12)}/podman`));
          await sansDebord(page, nom);
          const zones = await fenetre.evaluate((e) =>
            [e, ...e.querySelectorAll(".modal-corps, .rubrique-panneau, .audit-entrees")].map((z) => z.scrollWidth - z.clientWidth),
          );
          expect(Math.max(...zones), `${titre}, ${nom} : déborde`).toBeLessThanOrEqual(0);
          expect(await tropPetites(fenetre), `${titre}, ${nom}`).toEqual([]);
          // Tout en bas, la fermeture reste sous la main.
          await fenetre.locator(".rubrique-panneau, .audit-entrees").evaluate((e) => e.scrollTo(0, e.scrollHeight));
        }
        await expect(fenetre.getByTitle("Fermer")).toBeInViewport({ ratio: 1 });
        await fenetre.getByTitle("Fermer").tap();
        await expect(fenetre).toHaveCount(0);
      }
    });

    test("approuver et arrêter au pouce, depuis n'importe quelle vue", async ({ page }) => {
      await projet(page, "Pouce");
      await ecrire(page, "demande la permission");
      await vue(page, "Cartes").tap();
      const demande = page.locator(".approbations .permission-card");
      await expect(demande).toBeVisible({ timeout: 15_000 });
      await auPouce(page, demande.getByRole("button", { name: "Autoriser" }));
      await auPouce(page, demande.getByRole("button", { name: "Refuser" }));
      expect(await tropPetites(page.locator("body"))).toEqual([]);
      await demande.getByRole("button", { name: "Autoriser" }).tap();
      await expect(demande).toHaveCount(0);
      await vue(page, "Fil").tap();
      const reponse = page.locator("article.chat-message[data-author-kind='agent']");
      await expect(reponse).toHaveAttribute("data-status", "done", { timeout: 15_000 });

      await ecrire(page, "fais-le lent");
      await expect(reponse.nth(1)).toHaveAttribute("data-status", "streaming", { timeout: 15_000 });
      await page.getByRole("button", { name: "Arrêt d'urgence" }).tap();
      await expect(reponse.nth(1)).toHaveAttribute("data-status", "cancelled");
      const rapport = page.locator(".emergency-report");
      await expect(rapport).toContainText("Arrêté : 1 agent");
      await expect(page.getByRole("button", { name: "Toute l'application" })).toBeVisible();
      await page.getByRole("button", { name: "Fermer le compte rendu" }).tap();
      await expect(rapport).toHaveCount(0);
    });

    test("les modèles de cartes livrés tiennent dans l'écran", async ({ page }) => {
      await projet(page, "Modèles étroits");
      for (const nom of ["Kanban", "Tableau"]) {
        await vue(page, "Canevas").tap();
        await page.getByRole("button", { name: "+ Modèle" }).tap();
        await page.getByRole("button", { name: `Poser ${nom}`, exact: true }).tap();
        await expect(page.getByRole("dialog")).toHaveCount(0);
        await page.getByRole("button", { name: "Ouvrir", exact: true }).tap();
        const cadre = page.frameLocator(".carte-ouverte iframe");
        await expect(cadre.locator(nom === "Kanban" ? ".colonne" : "th").first()).toBeVisible();
        const debord = await cadre.locator("body").evaluate(() => {
          const zone = document.querySelector(".colonnes, .zone")!;
          return [zone.scrollWidth - zone.clientWidth, document.documentElement.scrollWidth - innerWidth];
        });
        expect(debord, nom).toEqual([0, 0]);
        await page.goBack();
        await expect(page.locator(".carte-ouverte")).toHaveCount(0);
      }
    });
  });
}

test.describe("réglages de cet appareil", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("la taille du texte et la vue de départ restent sur l'appareil", async ({ page }) => {
    await page.goto("/#token=e2e");
    const envois: string[] = [];
    page.on("request", (r) => r.method() !== "GET" && envois.push(r.url()));
    await page.getByTitle("Réglages", { exact: true }).tap();
    const fenetre = page.getByRole("dialog", { name: "Réglages" });
    await rubrique(fenetre, "Appareils");
    const section = fenetre.locator("section.appareil");
    const taille = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize));
    expect(await taille()).toBe(14);
    await section.getByLabel("Taille du texte").selectOption("tres-grande");
    expect(await taille()).toBeCloseTo(18.2);
    await section.getByLabel("Vue ouverte au départ, sur téléphone").selectOption("cartes");
    await sansDebord(page, "texte très grand");
    expect(envois).toEqual([]);

    await page.reload();
    await expect.poll(taille).toBeCloseTo(18.2);
    await page.locator(".new-project input").fill("Départ");
    await page.locator(".new-project button").tap();
    await expect(vue(page, "Cartes")).toHaveAttribute("aria-selected", "true");
    await sansDebord(page, "projet, texte très grand");
  });
});

test.describe("application installable", () => {
  test.use({ serviceWorkers: "allow" });
  test("le manifeste, ses icônes et le service worker sont servis avec leur type", async ({ page }) => {
    const type = async (f: string) => {
      const r = await page.request.get(f);
      expect(r.ok(), f).toBe(true);
      return r.headers()["content-type"];
    };
    expect(await type("/manifest.webmanifest")).toContain("application/manifest+json");
    expect(await type("/sw.js")).toContain("javascript");
    expect(await type("/injoignable.html")).toContain("text/html");
    const m = await (await page.request.get("/manifest.webmanifest")).json();
    for (const i of [...m.icons.map((i: { src: string }) => i.src), "/apple-touch-icon.png"])
      expect(await type(i)).toContain("image/png");
  });

  test("sans réseau, la page « injoignable » ; dès qu'il revient, Binome", async ({ page, context }) => {
    await page.goto("/#token=e2e");
    await page.evaluate(() => navigator.serviceWorker.ready);
    await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
    // Rien d'autre que cette page et sa feuille de style n'est gardé.
    const gardes = await page.evaluate(async () => {
      const noms = await caches.keys();
      const l = await Promise.all(noms.map(async (n) => (await (await caches.open(n)).keys()).map((r) => new URL(r.url).pathname)));
      return l.flat().sort();
    });
    expect(gardes).toEqual(["/binome.css", "/injoignable.html"]);

    await context.setOffline(true);
    await page.reload();
    await expect(page.getByRole("heading", { name: "Le PC est injoignable" })).toBeVisible();
    await context.setOffline(false);
    await expect(page.locator(".new-project input")).toBeVisible();
  });

  test("le PC répond enfin, sans que le réseau du téléphone ait changé : Binome revient seul", async ({ page, context }) => {
    // Le téléphone n'annonce rien : c'était le PC, ou le réseau privé, qui manquait.
    await page.addInitScript(() => addEventListener("online", (e) => e.stopImmediatePropagation(), true));
    await page.goto("/#token=e2e");
    await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
    await context.setOffline(true);
    await page.reload();
    await expect(page.getByRole("heading", { name: "Le PC est injoignable" })).toBeVisible();
    await context.setOffline(false);
    await expect(page.locator(".new-project input")).toBeVisible({ timeout: 10_000 });
  });
});

test("sur PC, rien ne change : trois colonnes, pas de barre d'onglets", async ({ page }) => {
  await projetPc(page);
  await expect(page.locator(".sidebar")).toBeVisible();
  await expect(page.locator(".canvas-area")).toBeVisible();
  await expect(page.locator(".chat-panel")).toBeVisible();
  for (const c of [".barre-vues", ".barre-haut", ".approbations", ".gestes-element"]) await expect(page.locator(c)).toHaveCount(0);
  await expect(page.locator(".emergency-stop")).toHaveText("Arrêt d'urgence");
  await expect(page.locator("html")).not.toHaveAttribute("data-vue", /./);
});

async function projetPc(page: Page) {
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill("PC");
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}
