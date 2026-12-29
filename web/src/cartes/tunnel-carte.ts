// Un tunnel vu de la carte (docs/back-end.md § 4) : des octets vers son
// back-end ou d'autres cartes. L'interface tient la connexion ; les octets lui
// passent par transfert.

import { texte } from "./textes-pont";

export interface Tunnel {
  readonly nom: string;
  /** Envoie un message, de 16 Mio au plus ; le tableau reste à l'appelant. La
   * promesse est tenue quand il est parti : en `complet`, l'attendre suit le
   * rythme de l'autre bout. Rejetée si le tunnel n'est pas ouvert. */
  envoyer(octets: ArrayBuffer | ArrayBufferView): Promise<void>;
  surMessage: ((octets: Uint8Array<ArrayBuffer>) => void) | null;
  /** Quelqu'un est en face, la première fois ou de nouveau. */
  surOuverture: (() => void) | null;
  /** Plus personne n'est en face. Le tunnel se rouvre tout seul. */
  surFermeture: (() => void) | null;
  /** Ferme pour de bon, sans appeler `surFermeture`. */
  fermer(): void;
}

/** Ce qu'il faut du pont. */
export interface LienTunnel {
  dire(message: Record<string, unknown>, transfert?: Transferable[]): void;
  /** Appelle `f` ; son erreur est signalée sans remonter. */
  proteger(f: () => void): void;
  /** Range une erreur de la carte. */
  signaler(message: string): void;
}

export const LONGUEUR_MAX = 16 * 1024 * 1024;

/** Une copie des octets, à elle seule dans son tampon. */
const copier = (o: ArrayBuffer | ArrayBufferView): ArrayBuffer =>
  (ArrayBuffer.isView(o) ? new Uint8Array(o.buffer, o.byteOffset, o.byteLength) : new Uint8Array(o)).slice().buffer;

interface Ouvert {
  tunnel: Tunnel;
  ouvert: boolean;
  /** Ce que l'interface a refusé pour de bon. */
  refus?: string;
  attentes: Map<number, { ok(): void; ko(e: Error): void }>;
}

export function creerTunnelsCarte(lien: LienTunnel) {
  const tunnels = new Map<number, Ouvert>();
  let suivant = 0;
  let numero = 0;

  const ouvrir = (nom: string): Tunnel => {
    const id = ++suivant;
    const partir = (octets: ArrayBuffer | ArrayBufferView) =>
      new Promise<void>((ok, ko) => {
        const copie = copier(octets);
        if (copie.byteLength > LONGUEUR_MAX) throw new Error(texte("Un message fait 16 Mio au plus."));
        if (!t.ouvert) throw new Error(t.refus ?? texte("Le tunnel « {nom} » n'est pas ouvert.", { nom }));
        const n = ++numero;
        t.attentes.set(n, { ok, ko });
        lien.dire({ tunnel: id, n, octets: copie }, [copie]);
      });
    const tunnel: Tunnel = {
      nom,
      surMessage: null,
      surOuverture: null,
      surFermeture: null,
      envoyer: (octets) => {
        const p = partir(octets);
        // Un message perdu dans une coupure n'est pas une erreur de la carte.
        p.catch(() => {});
        return p;
      },
      fermer: () => {
        if (!tunnels.delete(id)) return;
        lien.dire({ tunnel: id, fermer: true });
        fermer(t);
      },
    };
    const t: Ouvert = { tunnel, ouvert: false, attentes: new Map() };
    tunnels.set(id, t);
    lien.dire({ tunnel: id, ouvrir: nom });
    return tunnel;
  };

  const fermer = (t: Ouvert) => {
    t.ouvert = false;
    for (const a of t.attentes.values()) a.ko(new Error(texte("Le tunnel « {nom} » s'est fermé.", { nom: t.tunnel.nom })));
    // Stryker disable next-line CallExpression: une promesse ne se règle qu'une fois ; ceci rend la mémoire.
    t.attentes.clear();
  };

  /** Un message de l'interface pour un tunnel. */
  const recevoir = (m: Record<string, unknown>) => {
    const id = m.tunnel as number;
    const t = tunnels.get(id);
    if (!t) return;
    if (m.octets) {
      lien.proteger(() => t.tunnel.surMessage?.(new Uint8Array(m.octets as ArrayBuffer)));
      // Lu : l'autre bout peut continuer.
      lien.dire({ tunnel: id, lu: true });
    } else if (typeof m.parti === "number") {
      t.attentes.get(m.parti)?.ok();
      // Stryker disable next-line CallExpression: une promesse ne se règle qu'une fois ; ceci rend la mémoire.
      t.attentes.delete(m.parti);
    } else if (typeof m.perdu === "number") {
      t.attentes.get(m.perdu)?.ko(new Error(String(m.erreur)));
      // Stryker disable next-line CallExpression: une promesse ne se règle qu'une fois ; ceci rend la mémoire.
      t.attentes.delete(m.perdu);
    } else if (typeof m.refus === "string") {
      t.refus = m.refus;
      lien.signaler(m.refus);
    } else if (m.ouvert === true) {
      t.ouvert = true;
      lien.proteger(() => t.tunnel.surOuverture?.());
    } else if (m.ouvert === false) {
      fermer(t);
      lien.proteger(() => t.tunnel.surFermeture?.());
    }
  };

  return { ouvrir, recevoir };
}
