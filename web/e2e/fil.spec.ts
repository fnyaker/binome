import { type Page, expect, test } from "@playwright/test";

// Lire et écrire dans le fil (docs/conversation.md, « Lire le fil ») : la mise
// en forme, copier, reprendre un message, ne rien perdre en rechargeant.

async function projet(page: Page, nom: string) {
  const entetes = { "x-binome-token": "e2e" };
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".status.online")).toBeVisible();
}
const champ = (page: Page) => page.locator(".chat-text");
async function ecrire(page: Page, texte: string) {
  await champ(page).fill(texte);
  await page.keyboard.press("Enter");
  await expect(champ(page)).toHaveValue("");
}
const agent = (page: Page) => page.locator('.chat-message[data-author-kind="agent"]');

const REPONSE = `## Ce qui change

| Fichier | Lignes |
| --- | ---: |
| [a.rs](src/a.rs:3) | 12 |

1. un

2. deux
   - [x] fait

> à savoir

\`\`\`rust
fn main() {}
\`\`\``;

test("une réponse mise en forme se lit, son code et son texte se copient", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await projet(page, "Lire");
  await ecrire(page, REPONSE);
  const moi = page.locator('.chat-message[data-author-kind="human"]').first();
  await expect(moi.locator(".titre-2")).toHaveText("Ce qui change");
  await expect(moi.locator("td")).toHaveText(["a.rs", "12"]);
  await expect(moi.locator("ol")).toHaveCount(1);
  await expect(moi.locator("ol > li")).toHaveCount(2);
  await expect(moi.getByRole("checkbox", { name: "Fait" })).toBeChecked();
  await expect(moi.locator("blockquote")).toHaveText("à savoir");
  // Rien ne déborde du fil.
  const [bulle, fil] = [(await moi.boundingBox())!, (await page.locator(".chat-messages").boundingBox())!];
  expect(bulle.x).toBeGreaterThanOrEqual(fil.x);
  expect(bulle.x + bulle.width).toBeLessThanOrEqual(fil.x + fil.width);

  const presse = () => page.evaluate(() => navigator.clipboard.readText());
  await moi.locator(".bloc-code").hover();
  await moi.getByRole("button", { name: "Copier le code" }).click();
  await expect(moi.getByRole("button", { name: "Copié" })).toBeVisible();
  expect(await presse()).toBe("fn main() {}");
  await moi.hover();
  await moi.getByRole("button", { name: "Copier le message" }).click();
  await expect.poll(presse).toBe(REPONSE);
});

test("un message commencé survit au rechargement, un message envoyé se rappelle", async ({ page }) => {
  await projet(page, "Reprendre");
  await ecrire(page, "premier");
  await ecrire(page, "second");
  await champ(page).fill("pas fini");
  await page.reload();
  await expect(champ(page)).toHaveValue("pas fini");
  // Le fil arrive après le champ : sans lui, rien à rappeler.
  await expect(page.locator('.chat-message[data-author-kind="human"]')).toHaveCount(2);
  // Un texte commencé ne se remplace pas.
  await champ(page).press("End");
  await champ(page).press("ArrowUp");
  await expect(champ(page)).toHaveValue("pas fini");
  await champ(page).fill("");
  await champ(page).press("ArrowUp");
  await expect(champ(page)).toHaveValue("second");
  await champ(page).press("ArrowUp");
  await expect(champ(page)).toHaveValue("premier");
  await champ(page).press("ArrowDown");
  await champ(page).press("ArrowDown");
  await expect(champ(page)).toHaveValue("");
});

test("remonter le fil le laisse en place, un bouton ramène aux derniers messages", async ({ page }) => {
  await projet(page, "Remonter");
  await ecrire(page, Array.from({ length: 60 }, (_, i) => `ligne ${i}`).join("\n"));
  await expect(agent(page).first()).toHaveAttribute("data-status", "done", { timeout: 15_000 });
  const bouton = page.getByRole("button", { name: "Derniers messages" });
  await expect(bouton).toHaveCount(0);
  const liste = page.locator(".chat-messages");
  await liste.hover();
  await page.mouse.wheel(0, -600);
  await expect(bouton).toBeVisible();
  await bouton.click();
  await expect(bouton).toHaveCount(0);
  expect(await liste.evaluate((e) => e.scrollHeight - e.scrollTop - e.clientHeight)).toBeLessThan(2);
});
