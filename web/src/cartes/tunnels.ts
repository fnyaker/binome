// Les tunnels d'une carte, côté interface (docs/back-end.md § 4) : un WebSocket
// par tunnel ouvert, rouvert s'il se coupe, et ce qui retient chaque côté. Un
// WebSocket et `postMessage` prennent tout ce qu'on leur donne : seuls les
// accusés (« lus ») disent à l'autre qu'il peut continuer.

import { sessionToken } from "../api";
import { tr } from "../langues/langue";

/** Ce que l'autre bout peut avoir à lire avant qu'on attende, comme dans le
 * moteur (tunnels/bouts.rs) : octets, et prix d'un message. */
export const PLACE = 2 * 1024 * 1024;
export const COUT = 1024;
/** Les messages directs en route, au plus (tunnels/page.rs). */
export const DIRECTS = 2;
/** Un message, au plus : la carte le vérifie aussi (tunnel-carte.ts). */
export const LONGUEUR_MAX = 16 * 1024 * 1024;
/** Ce qu'une carte peut laisser attendre ici sans attendre elle-même. */
export const ATTENTE_MAX = 64 * 1024 * 1024;
export const TUNNELS_MAX = 20;
export const REPRISE_MS = 250;
export const REPRISE_MAX_MS = 5000;

const TROP = tr("Trop de messages en attente : attends la promesse de envoyer().");

/** L'adresse du WebSocket d'un tunnel. */
export function urlTunnel(projet: string, carte: string, nom: string, loc: Pick<Location, "protocol" | "host"> = location) {
  const proto = loc.protocol === "https:" ? "wss" : "ws";
  const q = new URLSearchParams({ nom, token: sessionToken() });
  return `${proto}://${loc.host}/api/projects/${projet}/cartes/${carte}/tunnels?${q}`;
}

/** Ce qu'il faut d'un WebSocket. */
export type Prise = Pick<WebSocket, "send" | "close" | "binaryType" | "onmessage" | "onclose">;

export interface HoteTunnels {
  /** Un message à la page de la carte. */
  dire(message: Record<string, unknown>, transfert?: Transferable[]): void;
  /** Les noms du manifeste. */
  declares(): string[];
  relier(nom: string): Prise;
}

interface Envoi {
  n: number;
  octets: ArrayBuffer;
}

function creerTunnel(id: number, nom: string, hote: HoteTunnels) {
  let prise: Prise;
  let mode: unknown;
  let ouvert = false;
  let minuteur: ReturnType<typeof setTimeout> | undefined;
  let delai = REPRISE_MS;
  /** Ce qui attend de partir, et le prix de ce qui est parti sans être lu. */
  let file: Envoi[] = [];
  let enFile = 0;
  let enRoute: number[] = [];
  /** Donnés à la carte sans qu'elle les ait dits lus ; `anciens` viennent d'une
   * prise d'avant, qui n'attend plus rien. */
  let aLire = 0;
  let anciens = 0;

  const dire = (m: Record<string, unknown>, transfert?: Transferable[]) => hote.dire({ tunnel: id, ...m }, transfert);

  const libre = (e: Envoi) => {
    if (mode === "direct") return enRoute.length < DIRECTS;
    const pris = enRoute.reduce((a, b) => a + b, 0);
    return enRoute.length === 0 || pris + e.octets.byteLength + COUT <= PLACE;
  };
  const pousser = () => {
    while (file.length > 0 && libre(file[0])) {
      const { n, octets } = file.shift()!;
      enFile -= octets.byteLength;
      enRoute.push(octets.byteLength + COUT);
      prise.send(octets);
      dire({ parti: n });
    }
  };

  const couper = () => {
    if (!ouvert) return;
    ouvert = false;
    // La carte rejette elle-même les promesses en attente.
    file = [];
    enFile = 0;
    dire({ ouvert: false });
  };

  const surTexte = (texte: string) => {
    const m = JSON.parse(texte) as { mode?: string; ouvert?: boolean; lus?: number };
    if (m.mode) {
      mode = m.mode;
      delai = REPRISE_MS;
    } else if (m.ouvert) {
      ouvert = true;
      dire({ ouvert: true });
    } else if (m.lus) {
      enRoute.splice(0, m.lus);
      pousser();
    } else couper();
  };

  const relier = () => {
    prise = hote.relier(nom);
    prise.binaryType = "arraybuffer";
    prise.onmessage = ({ data }: MessageEvent) => {
      if (typeof data === "string") return surTexte(data);
      aLire += 1;
      dire({ octets: data }, [data as ArrayBuffer]);
    };
    prise.onclose = () => {
      enRoute = [];
      anciens = aLire;
      couper();
      minuteur = setTimeout(relier, delai);
      delai = Math.min(delai * 2, REPRISE_MAX_MS);
    };
  };
  relier();

  return {
    envoyer(n: number, octets: ArrayBuffer) {
      // La carte a appris la coupure entre-temps, ou va l'apprendre.
      if (!ouvert) return;
      if (octets.byteLength > LONGUEUR_MAX || enFile + octets.byteLength > ATTENTE_MAX)
        return dire({ perdu: n, erreur: TROP });
      if (mode === "direct") {
        // Le dernier remplace celui qui attend, et personne n'attend.
        for (const e of file) dire({ parti: e.n });
        file = [];
        enFile = 0;
      }
      file.push({ n, octets });
      enFile += octets.byteLength;
      pousser();
    },
    lu() {
      if (aLire === 0) return;
      aLire -= 1;
      if (anciens > 0) anciens -= 1;
      else prise.send('{"lus":1}');
    },
    fermer() {
      clearTimeout(minuteur);
      prise.onmessage = prise.onclose = null;
      prise.close();
    },
  };
}

export function creerTunnels(hote: HoteTunnels) {
  const tunnels = new Map<number, ReturnType<typeof creerTunnel>>();

  const ouvrir = (id: number, nom: string) => {
    const refuser = (refus: string) => hote.dire({ tunnel: id, refus });
    if (!hote.declares().includes(nom))
      return refuser(tr("La carte n'a pas de tunnel « {nom} » : ajoute-le à manifeste.tunnels.", { nom }));
    if (tunnels.size >= TUNNELS_MAX) return refuser(tr("Trop de tunnels ouverts : {TUNNELS_MAX} au plus par carte.", { TUNNELS_MAX }));
    if (!tunnels.has(id)) tunnels.set(id, creerTunnel(id, nom, hote));
  };

  return {
    /** Un message de la carte pour un tunnel. Il ne compte pas dans la limite
     * des appels : c'est la place qui le retient. */
    recevoir(m: Record<string, unknown>) {
      const id = m.tunnel as number;
      if (typeof m.ouvrir === "string") return ouvrir(id, m.ouvrir);
      const t = tunnels.get(id);
      if (!t) return;
      // pas-un-texte : un nom de type
      if (typeof m.n === "number" && Object.prototype.toString.call(m.octets) === "[object ArrayBuffer]")
        t.envoyer(m.n, m.octets as ArrayBuffer);
      else if (m.lu) t.lu();
      else if (m.fermer) {
        tunnels.delete(id);
        t.fermer();
      }
    },
    /** La page de la carte n'est plus là. */
    fermer() {
      for (const t of tunnels.values()) t.fermer();
      tunnels.clear();
    },
  };
}
