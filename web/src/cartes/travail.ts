// Les cartes affichées qui gardent un travail pas encore enregistré
// (`binome.travail`, docs/cartes.md § 5) : le navigateur demande avant de fermer
// la page, et le projet avant de les quitter.

const cartes = new Set<string>();
const retenir = (e: Event) => e.preventDefault();

export function noterTravail(carte: string, enCours: boolean): void {
  if (enCours) cartes.add(carte);
  else cartes.delete(carte);
  if (cartes.size > 0) window.addEventListener("beforeunload", retenir);
  else window.removeEventListener("beforeunload", retenir);
}

export const travailEnCours = (): boolean => cartes.size > 0;
