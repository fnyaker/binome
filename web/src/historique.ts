// Les conversations importées de ChatGPT et de Claude (docs/historique.md) :
// les routes du moteur, et ce qui se dit sans la page.

import { routesCode } from "./codeApi";
import { region, tr, trn } from "./langues/langue";

export type Service = "chatgpt" | "claude";

export const SERVICES: { service: Service; nom: string; chemin: string; aide: string }[] = [
  {
    service: "chatgpt",
    nom: tr("ChatGPT"),
    chemin: tr("Paramètres, Gestion des données, Exporter les données."),
    aide: "https://help.openai.com/en/articles/7260999-how-do-i-export-my-chatgpt-history-and-data",
  },
  {
    service: "claude",
    nom: tr("Claude"),
    chemin: tr("Paramètres, Confidentialité, Exporter les données. Seulement sur un ordinateur."),
    aide: "https://support.claude.com/en/articles/9450526-export-your-claude-data",
  },
];

export const nomService = (s: Service): string => SERVICES.find((x) => x.service === s)!.nom;

/** Ce qu'un service a donné à ce projet. */
export interface Importe {
  service: Service;
  importe: string;
  /** Les agents du projet peuvent les lire. */
  agents: boolean;
  conversations: number;
  messages: number;
  du: string;
  au: string;
}

export interface Fiche {
  id: number;
  service: Service;
  titre: string;
  cree: string;
  modifie: string;
  messages: number;
}

export interface MessageImporte {
  humain: boolean;
  quand: string | null;
  texte: string;
  pieces: { nom: string; texte: string | null }[];
}

export type Lecture = Fiche & { de: number; suite: MessageImporte[] };

export interface Bilan {
  neuves: number;
  misesAJour: number;
  connues: number;
  vides: number;
  illisibles: number;
}

/** Ce que le moteur accepte de recevoir, en octets. */
const MAX_RECU = 2 * 1024 ** 3;

export function historiqueApi(projet: string) {
  const { appeler } = routesCode(projet, "historique");
  const importer = (f: File): Promise<Bilan> => {
    if (f.size > MAX_RECU) throw new Error(tr("Plus de 2 Go : décompresse l'archive et choisis ses fichiers « conversations.json »."));
    return appeler<Bilan>("POST", "", {}, f);
  };
  return {
    services: () => appeler<Importe[]>("GET", ""),
    /** L'un après l'autre. Un fichier refusé n'arrête pas les autres. */
    async importer(fichiers: File[]): Promise<{ bilan: Bilan; echecs: string[] }> {
      const bilan: Bilan = { neuves: 0, misesAJour: 0, connues: 0, vides: 0, illisibles: 0 };
      const echecs: string[] = [];
      for (const f of fichiers) {
        try {
          const b = await importer(f);
          for (const k of Object.keys(bilan) as (keyof Bilan)[]) bilan[k] += b[k];
        } catch (e) {
          echecs.push(`${f.name} : ${(e as Error).message}`);
        }
      }
      return { bilan, echecs };
    },
    ouvrirAuxAgents: (s: Service, agents: boolean) => appeler<void>("PUT", `/services/${s}`, {}, { agents }),
    effacer: (s: Service) => appeler<void>("DELETE", `/services/${s}`),
    liste: (apres: number) => appeler<Fiche[]>("GET", "/conversations", { apres }),
    lire: (id: string, de: number) => appeler<Lecture>("GET", `/conversations/${encodeURIComponent(id)}`, { de }),
  };
}

export type HistoriqueApi = ReturnType<typeof historiqueApi>;

/** Les conversations d'une page de la liste, les messages d'une page de lecture. */
export const PAR_PAGE = 50;
export const MESSAGES_PAR_PAGE = 100;

/** Où commence la page qui montre ce message, un peu après son début. */
export const debutPour = (message: number): number => Math.max(1, message - 5);

/** Où commence la page d'avant. */
export const debutAvant = (de: number): number => Math.max(1, de - MESSAGES_PAR_PAGE);

export function direBilan(b: Bilan): string {
  const dits = [
    b.neuves > 0 && trn(b.neuves, "{n} conversation en plus", "{n} conversations en plus"),
    b.misesAJour > 0 && tr("{misesAJour} à jour", { misesAJour: b.misesAJour }),
    b.connues > 0 && tr("{connues} déjà là", { connues: b.connues }),
    b.illisibles > 0 && trn(b.illisibles, "{n} illisible", "{n} illisibles"),
  ].filter(Boolean);
  return dits.length > 0 ? `${dits.join(", ")}.` : "";
}

const mois = (iso: string) => new Date(iso).toLocaleDateString(region(), { month: "long", year: "numeric" });

/** « 1 204 conversations, de mars 2023 à juin 2026 ». */
export function direService(i: Importe): string {
  const combien = trn(i.conversations, "{n} conversation", "{n} conversations");
  // Une archive sans dates n'en invente pas.
  if (!i.du || !i.au) return combien;
  const [du, au] = [mois(i.du), mois(i.au)];
  return du === au ? `${combien}, ${du}` : tr("{combien}, de {du} à {au}", { combien, du, au });
}
