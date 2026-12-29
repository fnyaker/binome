// Remonter le fil (docs/conversation.md) : demander au moteur ce qui précède
// les derniers messages, et montrer un message trouvé par la recherche à sa
// place. Ce qui est chargé se perd avec la page : les derniers suffisent.

import { createSignal } from "solid-js";

import type { ChatMessage } from "../chat";
import { introuvable, routesCode } from "../codeApi";
import { errorText } from "../dossiers";
import { type Page, type Segment, ajouterApres, ajouterAvant, montres, plusAnciens, segmentDe, trou } from "../remonter";
import Icone from "./Icone";
import { tr } from "../langues/langue";

export function creerRemontee(o: {
  projet: string;
  canal: () => string;
  /** Les derniers messages de ce canal. */
  derniers: () => ChatMessage[];
  /** Tous les messages reçus, tous canaux réunis. */
  recus: () => number;
}) {
  const { appeler } = routesCode(o.projet, "fil");
  const [segments, setSegments] = createSignal<Record<string, Segment>>({});
  const [occupe, setOccupe] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const segment = (): Segment | undefined => segments()[o.canal()];
  const vue = () => montres(segment(), o.derniers());

  let file: Promise<unknown> = Promise.resolve();
  /** Demande une page, après celle en route, et la range ; `null` : refusée. */
  const demander = (q: Record<string, string>, ranger: (p: Page, s: Segment | undefined) => Segment) => {
    const tour = file.then(() => charger(q, ranger));
    file = tour;
    return tour;
  };
  const charger = async (q: Record<string, string>, ranger: (p: Page, s: Segment | undefined) => Segment) => {
    setOccupe(true);
    setErreur(null);
    try {
      const p = await appeler<Page>("GET", "", q);
      setSegments((l) => ({ ...l, [p.canal]: ranger(p, l[p.canal]) }));
      return p.canal;
    } catch (e) {
      setErreur(introuvable(e) ? tr("Ce message n'est plus dans ce projet.") : errorText(e));
      return null;
    } finally {
      setOccupe(false);
    }
  };

  return {
    tous: () => [...vue().avant, ...vue().apres],
    /** Avant ce message, il en manque ; `null` : tout se suit. */
    trouAvant: () => (trou(segment(), o.derniers()) ? o.derniers()[0].id : null),
    plus: () => plusAnciens(segment(), o.recus()),
    occupe,
    erreur,
    oublier: () => setErreur(null),
    versAvant: () => {
      const premier = [...vue().avant, ...vue().apres][0];
      return demander(premier ? { avant: premier.id } : { canal: o.canal() }, (p, s) => (s?.messages.length ? ajouterAvant(s, p) : segmentDe(p)));
    },
    versApres: () => {
      const s = segment();
      const dernier = s?.messages.at(-1);
      return dernier ? demander({ apres: dernier.id }, (p, l) => ajouterApres(l!, p)) : Promise.resolve(null);
    },
    /** Charge ce message avec ses voisins s'il n'est pas là ; rend son canal. */
    trouver: async (id: string): Promise<string | null> => {
      const la = Object.values(segments()).flatMap((s) => s.messages).find((m) => m.id === id);
      return la ? la.channel : demander({ autour: id }, segmentDe);
    },
  };
}
export type Remontee = ReturnType<typeof creerRemontee>;

/** Le bouton qui charge, en tête du fil ou dans un trou. */
export function ChargerFil(props: { libelle: string; r: Remontee; onCharger: () => void }) {
  return (
    <button class="petit charger-fil" disabled={props.r.occupe()} aria-busy={props.r.occupe()} onClick={() => props.onCharger()}>
      <Icone nom="historique" taille={14} />
      {props.libelle}
    </button>
  );
}
