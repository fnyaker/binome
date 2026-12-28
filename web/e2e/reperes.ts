import { type Page, expect } from "@playwright/test";

// De quoi garnir un canevas vite : les outils des agents, appelés sans passer
// par le fil (cadres.spec.ts, reperes.spec.ts).

export const entetes = { "x-binome-token": "e2e" };

const idDe = (page: Page) => new URL(page.url()).searchParams.get("projet")!;

/** Un projet neuf, avec son agent « Assistant » ; rend l'id de celui-ci. */
export async function projet(page: Page, nom: string): Promise<string> {
  const reglages = await (await page.request.get("/api/settings", { headers: entetes })).json();
  await page.request.put("/api/settings", { headers: entetes, data: { ...reglages, defaultHarness: "opencode" } });
  await page.goto("/#token=e2e");
  await page.locator(".new-project input").fill(nom);
  await page.locator(".new-project button").click();
  await expect(page.locator(".agent-pill, .barre-haut").first()).toBeVisible();
  const l = await (await page.request.get("/api/projects", { headers: entetes })).json();
  return l.find((p: { id: string }) => p.id === idDe(page)).agents[0].id;
}

/** L'agent appelle un outil ; rend ce qu'il répond. */
export async function outil(page: Page, agent: string, name: string, args: object): Promise<string> {
  const r = await page.request.post(`/api/projects/${idDe(page)}/mcp?agent=${agent}`, {
    headers: entetes,
    data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } },
  });
  const { result } = await r.json();
  expect(result.isError, result.content[0].text).toBe(false);
  return result.content[0].text;
}

/** Une note ; rend son id. */
export const note = async (page: Page, agent: string, texte: string, x: number, y: number) =>
  (await outil(page, agent, "ajouter_note", { texte, x, y })).split(" ")[1];

/** Une carte et ses échanges ; rend son id. */
export const carte = async (page: Page, agent: string, titre: string, x: number, y: number, manifeste: object, plus: object = {}) =>
  (await outil(page, agent, "creer_carte", { titre, html: `<p>${titre}</p>`, x, y, largeur: 300, hauteur: 190, manifeste, ...plus })).split(" ")[1];

/** L'élément de cet id. */
export const la = (page: Page, id: string) => page.locator(`[data-id="${id}"]`);

/** Tire un élément par son en-tête, de (dx, dy) pixels ; `avant` de le lâcher. */
export async function tirer(page: Page, id: string, dx: number, dy: number, avant?: () => Promise<void>) {
  const b = (await la(page, id).locator(".handle").boundingBox())!;
  const [x, y] = [b.x + b.width * 0.6, b.y + b.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 6 });
  await avant?.();
  await page.mouse.up();
}

/** Où est un élément dans le document, dit par l'agent. */
export const ligne = async (page: Page, agent: string, id: string) =>
  (await outil(page, agent, "lire_canevas", {})).split("\n").find((l) => l.startsWith(`- `) && l.split(" ")[2] === id) ?? "";
