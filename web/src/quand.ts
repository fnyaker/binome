// Les dates lisibles de l'accueil, et le journal du projet sans répétitions.

const jour = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** « il y a 5 min », « hier », « le 12 décembre ». */
export function ilYA(iso: string, maintenant: number): string {
  const [d, n] = [new Date(iso), new Date(maintenant)];
  const minutes = Math.floor((maintenant - d.getTime()) / 60_000);
  if (minutes < 1) return "à l'instant";
  if (minutes < 60) return `il y a ${minutes} min`;
  // Arrondi : un changement d'heure fait un jour de 23 ou 25 h.
  const jours = Math.round((jour(n) - jour(d)) / 86_400_000);
  if (jours === 0) return `il y a ${Math.floor(minutes / 60)} h`;
  if (jours === 1) return "hier";
  const annee = d.getFullYear() === n.getFullYear() ? undefined : "numeric";
  return `le ${d.toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: annee })}`;
}

/** Les entrées qui se suivent et disent la même chose n'en font qu'une. */
export function regrouper<T extends { actorId: string; summary: string }>(entrees: T[]): (T & { fois: number })[] {
  const r: (T & { fois: number })[] = [];
  for (const e of entrees) {
    const d = r.at(-1);
    if (d && d.actorId === e.actorId && d.summary === e.summary) d.fois++;
    else r.push({ ...e, fois: 1 });
  }
  return r;
}
