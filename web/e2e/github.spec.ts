// Les demandes de fusion de GitHub dans la carte Code (docs/code.md § 7), sur le
// vrai moteur et un faux GitHub (faux-github.mjs) dont les dépôts sont de vrais
// dépôts Git de ce PC.

import { type Page, expect, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { carte, entetes, projetAvecCode } from "./carte-code";

test.use({ viewport: { width: 1600, height: 1000 } });

const PORT = Number(process.env.BINOME_E2E_PORT || 7171);
const FAUX = `http://127.0.0.1:${PORT + 1}/github-api`;
const DEPOTS = join(process.env.BINOME_E2E_HOME!, ".depots", "ada");

const capture = async (page: Page, nom: string) => {
  if (!process.env.CAPTURES) return;
  // Une fenêtre qui s'ouvre est encore transparente.
  await page.evaluate(() => Promise.all(document.getAnimations().map((a) => (a.effect?.getTiming().iterations === Infinity ? null : a.finished.catch(() => {})))));
  await page.screenshot({ path: join(process.env.CAPTURES, `${nom}-${test.info().project.name}.png`) });
};
const git = (dossier: string, ...args: string[]) =>
  execFileSync("git", ["-c", "user.name=Ada", "-c", "user.email=ada@exemple.fr", ...args], { cwd: dossier, encoding: "utf8" }).trim();

const AVANT = "/// Compte les mots d'un texte.\npub fn compter(texte: &str) -> usize {\n    texte.split(' ').count()\n}\n";
const APRES =
  "/// Compte les mots d'un texte, sans les espaces en trop.\npub fn compter(texte: &str) -> usize {\n    texte.split_whitespace().count()\n}\n\npub fn vide(texte: &str) -> bool {\n    compter(texte) == 0\n}\n";

/** Un projet dont `main` est sur GitHub, et du travail commité sur une branche. */
async function projetGithub(page: Page, nom: string) {
  const depot = nom.replaceAll(" ", "-");
  const travail = await projetAvecCode(page, nom, { "src/mots.rs": AVANT, "LISEZMOI.md": "# Mots\n" });
  const nu = join(DEPOTS, `${depot}.git`);
  mkdirSync(DEPOTS, { recursive: true });
  git(travail, "init", "-q", "-b", "main");
  git(travail, "init", "-q", "--bare", "-b", "main", nu);
  git(travail, "add", ".");
  git(travail, "commit", "-qm", "Premier");
  git(travail, "push", "-q", nu, "main");
  git(travail, "remote", "add", "origin", `git@github.com:ada/${depot}.git`);
  git(travail, "switch", "-qc", "feat/espaces");
  writeFileSync(join(travail, "src/mots.rs"), APRES);
  writeFileSync(join(travail, "notes.md"), "Deux espaces de suite comptaient pour un mot.\n");
  git(travail, "add", ".");
  git(travail, "commit", "-qm", "Ne compte plus les espaces en trop");
  /** Ce que les autres font sur GitHub. */
  const ailleurs = async (n: number, data: object) => expect((await page.request.post(`${FAUX}/_/${depot}/${n}`, { data })).ok()).toBe(true);
  return { travail, nu, ailleurs };
}
const onglet = (page: Page, nom: string) => carte(page).getByRole("tab", { name: nom, exact: true });
const delier = (page: Page) => page.request.delete("/api/github/connexion", { headers: entetes });
const test1 = (id: number, name: string, conclusion: string | null) => ({
  id,
  name,
  conclusion,
  status: conclusion ? "completed" : "in_progress",
  app: { slug: "github-actions" },
  html_url: "https://github.com/ada/x/actions",
});
const remarque = {
  id: "FL",
  path: "src/mots.rs",
  line: 6,
  startLine: null,
  diffSide: "RIGHT",
  isResolved: false,
  comments: { nodes: [{ author: { login: "lou" }, body: "Il manque un **test** ici.", createdAt: "2026-12-28T10:00:00Z" }] },
};

test("une demande s'ouvre, se relit, se fait corriger et se fusionne", async ({ page }, info) => {
  await delier(page);
  const { travail, nu, ailleurs } = await projetGithub(page, `demande ${info.project.name}`);
  const c = carte(page);
  await onglet(page, "GitHub").click();

  // Un jeton refusé se dit ; l'accès du PC suffit.
  await c.getByRole("button", { name: "Coller un jeton à la place" }).click();
  await expect(c.getByRole("link", { name: "Crée un jeton sur GitHub" })).toHaveAttribute("href", /contents=write.*target_name=ada/);
  await c.getByLabel("Jeton de GitHub").fill("github_pat_mauvais");
  await c.getByRole("button", { name: "Relier", exact: true }).click();
  await expect(c.getByRole("alert")).toHaveText("GitHub ne reconnaît pas cet accès.");
  await capture(page, "github-relier");
  await c.getByRole("button", { name: "Relier avec l'accès de ce PC" }).click();
  await expect(c.getByText("Aucune demande ouverte.")).toBeVisible();
  await capture(page, "github-vide");

  // La branche part avec la demande.
  await c.getByRole("button", { name: "Ouvrir une demande" }).click();
  await expect(c.getByLabel("Titre", { exact: true })).toHaveValue("Ne compte plus les espaces en trop");
  await c.getByLabel(/Ce qu'elle change/).fill("Deux espaces de suite comptaient pour un mot.\n\n- `compter` les ignore ;\n- `vide` est nouvelle.");
  await capture(page, "github-ouvrir");
  await c.getByRole("button", { name: "Pousser et ouvrir la demande" }).click();
  await expect(c.locator(".gh-fusion")).toContainText("Prête à rejoindre « main ».");
  expect(git(nu, "rev-parse", "feat/espaces")).toBe(git(travail, "rev-parse", "HEAD"));

  // Les tests tournent, quelqu'un commente.
  await ailleurs(1, { tests: [test1(1, "Style", "success"), test1(2, "Essais", "failure"), test1(3, "Construction", null)], fils: [remarque] });
  await page.reload();
  await expect(c.locator(".gh-fusion")).toContainText("1 test en échec, 1 en cours");
  await expect(c.locator(".gh-correction")).toContainText("1 remarque, 1 test en échec.");
  await c.getByRole("button", { name: /Essais/ }).click();
  await expect(c.locator(".code-journal")).toContainText("test compter ... FAILED");
  await capture(page, "github-journal");

  // Relire : la remarque de Lou est sous sa ligne, la sienne attend.
  await c.getByRole("button", { name: /mots\.rs/ }).first().click();
  await expect(c.locator(".gh-sous")).toContainText("Il manque un test ici.");
  await c.locator('.diff-num[data-ligne="3"]').click();
  await c.locator(".code-pied").getByRole("button", { name: "Commenter" }).click();
  await c.getByLabel("Ta remarque").fill("Et les tabulations ?");
  await c.getByRole("button", { name: "Ajouter à ta relecture" }).click();
  await expect(c.locator(".gh-sous .attente")).toContainText("Et les tabulations ?");
  await capture(page, "github-relire");
  await page.reload();
  await expect(c.locator(".gh-relecture")).toContainText("Et les tabulations ?");
  await c.getByRole("button", { name: "Envoyer 1 remarque" }).click();
  await expect(c.locator(".gh-relecture .attente")).toHaveCount(0);
  await expect(c.locator(".gh-correction")).toContainText("2 remarques, 1 test en échec.");

  // Répondre, puis dire que c'est réglé.
  const fil = c.locator(".gh-section .gh-fil").first();
  await fil.getByRole("button", { name: "Répondre" }).click();
  await fil.getByLabel("Ta réponse").fill("Je l'ajoute.");
  await fil.getByRole("button", { name: "Répondre" }).click();
  await expect(fil).toContainText("Je l'ajoute.");
  await fil.getByRole("button", { name: "C'est réglé" }).click();
  await expect(c.locator(".gh-section")).toContainText([/1 à traiter/]);
  await capture(page, "github-demande");

  // Le reste se confie, journal compris.
  await c.getByRole("button", { name: /Faire corriger par/ }).click();
  const demande = page.locator("article.chat-message").filter({ hasText: "Corrige la demande de fusion 1" }).first();
  await expect(demande).toContainText("src/mots.rs:L3 : ada : Et les tabulations ?");
  await expect(demande).toContainText("Journal : Essais");
  await capture(page, "github-corriger");

  // Tout est vert : fusionner, puis revenir sur `main`.
  await ailleurs(1, { tests: [test1(1, "Style", "success"), test1(2, "Essais", "success")] });
  await page.reload();
  await expect(c.locator(".gh-fusion")).toContainText("Prête à rejoindre « main ».");
  await c.getByRole("button", { name: "Fusionner", exact: true }).click();
  const modal = page.getByRole("dialog");
  await modal.getByLabel(/Effacer « feat\/espaces »/).check();
  await capture(page, "github-fusionner");
  await modal.getByRole("button", { name: "Fusionner", exact: true }).click();
  await expect(c.locator(".gh-etat")).toHaveText("Fusionnée");
  expect(git(nu, "for-each-ref", "--format=%(refname:short)", "refs/heads")).toBe("main");
  await capture(page, "github-fusionnee");
  await c.getByRole("button", { name: "Passer sur « main »" }).click();
  await expect.poll(() => git(travail, "branch", "--show-current")).toBe("main");
  await expect.poll(() => readFileSync(join(travail, "src/mots.rs"), "utf8")).toBe(APRES);
});

test("la demande d'un autre s'approuve depuis le téléphone", async ({ page }, info) => {
  const { travail, nu, ailleurs } = await projetGithub(page, `telephone ${info.project.name}`);
  await page.request.post("/api/github/connexion", { headers: entetes, data: { jeton: "jeton-e2e" } });
  git(travail, "push", "-q", nu, "feat/espaces");
  const projet = (await (await page.request.get("/api/projects", { headers: entetes })).json()).find((p: { name: string }) => p.name.startsWith("telephone") && p.name.endsWith(info.project.name));
  const base = `/api/projects/${projet.id}/code/github/ada/${projet.name.replaceAll(" ", "-")}/demandes`;
  const data = { titre: "Ne compte plus les espaces en trop", corps: "", de: "feat/espaces", vers: "main", brouillon: false };
  expect((await page.request.post(base, { headers: entetes, data })).ok()).toBe(true);
  await ailleurs(1, { auteur: "lou", tests: [test1(1, "Essais", "success")] });

  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole("tab", { name: "Cartes" }).click();
  await page.locator(".liste-cartes button").first().click();
  for (const name of ["Fichiers", "GitHub"]) await expect(page.getByRole("tab", { name, exact: true })).toBeInViewport({ ratio: 1 });
  await expect(page.getByRole("button", { name: "Suivre" })).toBeInViewport({ ratio: 1 });
  await page.getByRole("tab", { name: "GitHub", exact: true }).click();
  await expect(page.getByRole("button", { name: /Ne compte plus les espaces/ })).toBeVisible();
  await capture(page, "github-telephone-liste");
  await page.getByRole("button", { name: /Ne compte plus les espaces/ }).click();
  await expect(page.locator(".gh-fusion")).toContainText("Prête à rejoindre « main ».");
  await capture(page, "github-telephone-demande");

  // Un fichier, puis le suivant, puis retour là où l'on en était.
  await page.locator(".code-ligne", { hasText: "notes.md" }).click();
  await page.getByRole("button", { name: "Fichier suivant" }).click();
  await page.locator('.diff-num[data-ligne="7"]').click();
  await page.locator(".code-pied").getByRole("button", { name: "Commenter" }).click();
  await page.getByLabel("Ta remarque").fill("Bien vu.");
  await capture(page, "github-telephone-remarque");
  await page.getByRole("button", { name: "Ajouter à ta relecture" }).click();
  await expect(page.locator(".gh-sous")).toContainText("Bien vu.");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await capture(page, "github-telephone-fichier");
  await page.getByRole("button", { name: "Fermer le fichier" }).click();
  await page.getByRole("button", { name: "Approuver" }).click();
  await expect(page.locator(".gh-mot[data-avis]")).toContainText("ada approuve");
  await capture(page, "github-telephone-approuvee");

  // Fermer s'annule.
  await page.getByRole("button", { name: "Fermer sans fusionner" }).click();
  await expect(page.locator(".gh-etat")).toHaveText("Fermée");
  await page.locator(".code-avis").getByRole("button", { name: "Annuler" }).click();
  await expect(page.locator(".gh-etat")).toHaveText("Ouverte");
  await page.getByRole("button", { name: "Fusionner", exact: true }).click();
  await capture(page, "github-telephone-fusionner");
  await page.getByRole("dialog").getByRole("button", { name: "Fusionner", exact: true }).click();
  await expect(page.locator(".gh-etat")).toHaveText("Fusionnée");
  expect(git(nu, "show", "main:src/mots.rs")).toBe(APRES.trim());
});

test("sans dépôt sur GitHub, ou sur la branche principale, l'onglet guide", async ({ page }, info) => {
  await projetAvecCode(page, `sans github ${info.project.name}`);
  await onglet(page, "GitHub").click();
  await expect(carte(page).getByText("Ce projet n'est pas encore sur GitHub.")).toBeVisible();
  await capture(page, "github-sans-depot");
  await carte(page).getByRole("button", { name: "Aller à l'onglet Git" }).click();
  await expect(onglet(page, "Git")).toHaveAttribute("aria-selected", "true");
});
