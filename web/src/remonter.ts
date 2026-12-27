// Remonter le fil (docs/conversation.md) : l'interface reçoit les derniers
// messages en arrivant ; les plus anciens se demandent par pages, rangées avant
// eux. Entre une page lointaine et les derniers, il peut manquer des messages :
// c'est un trou, que l'interface montre et sait combler.

import type { ChatMessage } from "./chat";

/** Une page du moteur : des messages qui se suivent dans un canal. */
export interface Page {
  canal: string;
  messages: ChatMessage[];
  /** Il y en a de plus anciens. */
  avant: boolean;
  /** Le message qui suit ; `null` : c'était la fin du canal. */
  apres: string | null;
}
/** Les anciens messages chargés d'un canal, sans trou entre eux. */
export type Segment = Omit<Page, "canal">;

/** Les messages que le moteur envoie en arrivant (HISTORY_LIMIT, chat.rs). */
const RECUS = 200;

export const segmentDe = ({ messages, avant, apres }: Page): Segment => ({ messages, avant, apres });

const sans = (l: ChatMessage[], autres: ChatMessage[]) => {
  const la = new Set(autres.map((m) => m.id));
  return l.filter((m) => !la.has(m.id));
};

export const ajouterAvant = (s: Segment, p: Page): Segment => ({ messages: [...sans(p.messages, s.messages), ...s.messages], avant: p.avant, apres: s.apres });
export const ajouterApres = (s: Segment, p: Page): Segment => ({ messages: [...s.messages, ...sans(p.messages, s.messages)], avant: s.avant, apres: p.apres });

/** Ce qui s'affiche : les anciens, puis les derniers, dont l'état est à jour. */
export const montres = (s: Segment | undefined, derniers: ChatMessage[]) => ({ avant: s ? sans(s.messages, derniers) : [], apres: derniers });

/** Il manque des messages entre les anciens et les derniers. */
export function trou(s: Segment | undefined, derniers: ChatMessage[]): boolean {
  if (!s || s.messages.length === 0 || derniers.length === 0) return false;
  const la = new Set(derniers.map((m) => m.id));
  return !(s.apres !== null && la.has(s.apres)) && !s.messages.some((m) => la.has(m.id));
}

/** Y a-t-il plus ancien ? Sans page chargée, on le suppose dès que le moteur a
 * envoyé tout ce qu'il envoie (`recus`, tous canaux réunis). */
export const plusAnciens = (s: Segment | undefined, recus: number): boolean => (s ? s.avant : recus >= RECUS);
