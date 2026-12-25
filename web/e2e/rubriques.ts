import type { Locator, Page } from "@playwright/test";

/** Ouvre une rubrique d'une fenêtre de réglages, par son nom, depuis la liste
 * ou (sur téléphone) depuis une autre rubrique. */
export async function rubrique(fenetre: Locator, nom: string) {
  const onglet = fenetre.getByRole("tab", { name: nom, exact: true });
  const retour = fenetre.getByRole("button", { name: "Retour aux rubriques" });
  await onglet.or(retour).first().waitFor();
  if (!(await onglet.isVisible())) await retour.click();
  await onglet.click();
}

/** Ouvre les Réglages de l'application à une rubrique. */
export async function reglages(page: Page, nom: string): Promise<Locator> {
  await page.getByTitle("Réglages", { exact: true }).or(page.locator(".sidebar").getByRole("button", { name: "Réglages", exact: true })).first().click();
  const fenetre = page.getByRole("dialog", { name: "Réglages", exact: true });
  await rubrique(fenetre, nom);
  return fenetre;
}

/** Ouvre les Réglages du projet à une rubrique. */
export async function reglagesProjet(page: Page, nom: string): Promise<Locator> {
  await page.getByTitle("Réglages du projet").click();
  const fenetre = page.getByRole("dialog", { name: "Réglages du projet" });
  await rubrique(fenetre, nom);
  return fenetre;
}
