// Les dates lisibles de l'accueil, et le journal du projet sans répétitions.

import { tr } from "./langues/langue";

const jour = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** « il y a 5 min », « hier », « le 12 décembre ». */
export function ilYA(iso: string, maintenant: number): string {
  const [d, n] = [new Date(iso), new Date(maintenant)];
  const minutes = Math.floor((maintenant - d.getTime()) / 60_000);
  if (minutes < 1) return tr("à l'instant");
  if (minutes < 60) return tr("il y a {minutes} min", { minutes });
  // Arrondi : un changement d'heure fait un jour de 23 ou 25 h.
  const jours = Math.round((jour(n) - jour(d)) / 86_400_000);
  if (jours === 0) return tr("il y a {floor} h", { floor: Math.floor(minutes / 60) });
  if (jours === 1) return tr("hier");
  const annee = d.getFullYear() === n.getFullYear() ? undefined : "numeric";
  return tr("le {toLocaleDateString}", { toLocaleDateString: d.toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: annee }) });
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

/** « Aujourd'hui », « Hier », « 12 décembre », « 31 décembre 2025 ». */
export function nomJour(d: Date, maintenant: number): string {
  const ici = new Date(maintenant);
  if (jour(d) === jour(ici)) return tr("Aujourd'hui");
  if (jour(d) === new Date(ici.getFullYear(), ici.getMonth(), ici.getDate() - 1).getTime()) return tr("Hier");
  const year = d.getFullYear() === ici.getFullYear() ? undefined : "numeric";
  return d.toLocaleDateString("fr-FR", { day: "numeric", month: "long", year });
}

/** Le jour à écrire au-dessus d'un message : il n'est plus celui du message
 * d'avant. Un fil qui commence aujourd'hui ne le dit pas. */
export function jourChange(avant: string | undefined, at: string, maintenant: number): string | null {
  const d = new Date(at);
  return jour(d) === jour(avant ? new Date(avant) : new Date(maintenant)) ? null : nomJour(d, maintenant);
}
