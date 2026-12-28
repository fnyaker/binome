import { expect, test } from "@playwright/test";
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

// Écrire une carte sans agent (docs/sdk-cartes.md) : la vraie commande, son
// moteur à elle, et l'onglet « Aide » de l'éditeur.

const LOT = "ecosysteme";
const BINOME = resolve(process.cwd(), "..", process.env.CARGO_TARGET_DIR || "target", "debug/binome");

test("une carte du gabarit s'essaie à côté de son banc", async ({ page }, info) => {
  const ici = mkdtempSync(join(tmpdir(), "binome-atelier-"));
  // Le gabarit s'écrit dans la langue du Binome installé.
  const data = join(ici, "donnees");
  mkdirSync(data);
  writeFileSync(join(data, "reglages.json"), JSON.stringify({ language: "fr" }));
  expect(spawnSync(BINOME, ["--data", data, "carte", "nouvelle", "compteur"], { cwd: ici }).status).toBe(0);
  const essai = spawn(BINOME, ["--data", data, "carte", "essayer", "compteur", "--port-essai", "0", "--sans-navigateur"], { cwd: ici });
  try {
    const url = await new Promise<string>((ok, non) => {
      let sortie = "";
      essai.on("exit", () => non(new Error(`arrêté : ${sortie}`)));
      essai.stdout.on("data", (d) => {
        sortie += d;
        const m = sortie.match(/http:\S+/);
        if (m) ok(m[0]);
      });
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(url);
    const cadre = (titre: string) => page.frameLocator(`iframe[title="${titre}"]`);
    const carte = cadre("compteur");
    const banc = cadre("Banc d'essai");
    // Le banc n'entend que ce qui se dit après son arrivée.
    await expect(banc.getByLabel("Donnée (JSON)")).toBeVisible();
    await carte.getByRole("button", { name: "Ajouter" }).click();
    await expect(banc.locator("#evenements li").first()).toHaveText("compteur/valeur : 1");
    await banc.getByLabel("Donnée (JSON)").fill("41");
    await banc.getByRole("button", { name: "Émettre" }).click();
    await expect(banc.locator("#reponse")).toHaveText("Émis.");
    await expect(carte.locator("#valeur")).toHaveText("41");
    // Le schéma du manifeste refuse le reste, et le banc le dit.
    await banc.getByLabel("Donnée (JSON)").fill('"non"');
    await banc.getByRole("button", { name: "Émettre" }).click();
    await expect(banc.locator("#reponse")).toContainText("Donnée refusée");
    await page.getByRole("button", { name: "Tout voir" }).click();
    await page.screenshot({ path: info.outputPath(`${LOT}-atelier.png`) });

    const html = join(ici, "compteur/carte.html");
    writeFileSync(html, readFileSync(html, "utf8").replace("Ajouter", "Compter"));
    await expect(carte.getByRole("button", { name: "Compter" })).toBeVisible();
    await expect(carte.locator("#valeur")).toHaveText("41");
    writeFileSync(join(ici, "compteur/modele.json"), "{");
    await expect(banc.getByRole("alert")).toContainText("modele.json illisible");

    await page.getByRole("group", { name: "Carte : compteur" }).getByRole("button", { name: "Code", exact: true }).click();
    const editeur = page.getByRole("dialog", { name: /Code de la carte/ });
    await editeur.getByRole("tab", { name: "Aide" }).click();
    await expect(editeur.getByRole("tabpanel")).toContainText("emettre(sujet: string");
    await page.screenshot({ path: info.outputPath(`${LOT}-aide-carte.png`) });
  } finally {
    essai.kill();
  }
});
