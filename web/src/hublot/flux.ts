// Le bureau de Hublot sur une toile (docs/hublot.md, § 2 et 3) : relie un
// transport de messages au décodeur, accuse réception, garde l'état, et répond
// aux captures et aux gestes par des promesses. Aucun texte ici : une erreur
// est un code, que la carte traduit.

import { type NavigateurVideo, codecsLus, creerDecodeur } from "./decodeur";
import { type Codec, type Demande, type Etat, type Geste, type Qualite, type Zone, ecrireDemande, lireMessage } from "./messages";

/** Ce qui porte les messages ; à celui qui l'a ouvert de le fermer. */
export interface Transport {
  envoyer(octets: Uint8Array<ArrayBuffer>): void;
  /** Posés par le flux, comme `onmessage` et `onclose` d'une WebSocket. */
  surMessage: ((octets: Uint8Array<ArrayBuffer>) => void) | null;
  surFermeture: (() => void) | null;
}

/**
 * - `decodage` : aucun codec ne se lit ici ;
 * - `toile` : la toile ne donne pas de quoi dessiner ;
 * - `ferme` : le flux s'est fermé avant la réponse ;
 * - `bureau` : le bureau a refusé ; `detail` est ce qu'il en dit.
 */
export type CodeErreur = "decodage" | "toile" | "ferme" | "bureau";

export class ErreurHublot extends Error {
  constructor(
    readonly code: CodeErreur,
    readonly detail?: string,
  ) {
    super(code);
  }
}

export interface OptionsFlux {
  transport: Transport;
  toile: HTMLCanvasElement;
  surEtat?(etat: Etat): void;
  /** `x`, `y` : le point actif. `url` vaut jusqu'au pointeur suivant. `null` : caché. */
  surPointeur?(pointeur: { x: number; y: number; url: string } | null): void;
  surErreur?(erreur: { code: CodeErreur }): void;
  /** Une image vient d'être dessinée. */
  surImage?(): void;
  /** Le transport s'est fermé : ce flux ne sert plus. */
  surFermeture?(): void;
}

export const RECU_MS = 250;

export function creerFlux(o: OptionsFlux, navigateur?: NavigateurVideo) {
  const { transport, toile, surErreur = () => {}, surImage = () => {} } = o;
  const dessin = toile.getContext("2d", { alpha: false });
  let ferme = false;
  let codecs: Codec[] | null = null;
  /** La qualité voulue ; `null` : on ne regarde pas. */
  let voulue: Qualite | null = null;
  /** Celle demandée au bureau, qui nous envoie des images. */
  let demandee: Qualite | null = null;
  let etat: Etat | null = null;
  let pointeur: string | null = null;
  let id = 0;
  const attentes = new Map<number, { finir(png?: Uint8Array<ArrayBuffer>): void; rejeter(e: ErreurHublot): void }>();

  const envoyer = (d: Demande) => {
    if (!ferme) transport.envoyer(ecrireDemande(d));
  };

  // ---- Les accusés

  let minuteur: ReturnType<typeof setTimeout> | undefined;
  let octets = 0;
  let dessinee: number | null = null;
  let accusee: number | null = null;
  let accuseLe = 0;

  const accuser = () => {
    minuteur = undefined;
    if (dessinee === null || (octets === 0 && dessinee === accusee)) return;
    const t = performance.now();
    envoyer({ t: "recu", numero: dessinee, octets, ms: Math.round(t - accuseLe) });
    [octets, accusee, accuseLe] = [0, dessinee, t];
    armer();
  };
  const armer = () => {
    minuteur ??= setTimeout(accuser, RECU_MS);
  };

  // ---- Regarder

  const decodeur = creerDecodeur(
    {
      dessiner(image, { largeur, hauteur, haut, bande }) {
        // Changer la taille efface la toile, même pour la même valeur.
        if (toile.width !== largeur) toile.width = largeur;
        if (toile.height !== hauteur) toile.height = hauteur;
        dessin!.drawImage(image, 0, haut, largeur, bande);
      },
      dessinee(numero) {
        dessinee = numero;
        armer();
        surImage();
      },
      demanderCle: () => envoyer({ t: "cle" }),
      renoncer(codec) {
        if (codec === "jpeg") return surErreur({ code: "decodage" });
        codecs = ["jpeg"];
        demandee = null;
        accorder();
      },
    },
    navigateur,
  );

  /** Met le bureau d'accord avec ce qu'on veut voir. */
  const accorder = () => {
    const qualite = document.hidden ? null : voulue;
    if (ferme || !codecs || qualite === demandee) return;
    if (!qualite) return cesser();
    if (!demandee) [octets, dessinee, accusee, accuseLe] = [0, null, null, performance.now()];
    demandee = qualite;
    envoyer({ t: "regarder", codecs, qualite });
  };
  const cesser = () => {
    if (demandee) envoyer({ t: "arreter" });
    demandee = null;
    decodeur.vider();
    clearTimeout(minuteur);
    minuteur = undefined;
  };

  // ---- Les demandes à réponse

  const demander = (faire: (id: number) => Demande) =>
    new Promise<Uint8Array<ArrayBuffer> | undefined>((finir, rejeter) => {
      if (ferme) return rejeter(new ErreurHublot("ferme"));
      attentes.set(++id, { finir, rejeter });
      envoyer(faire(id));
    });
  /** La demande `id`, une seule fois. */
  const prendre = (id: number) => {
    const attente = attentes.get(id);
    // Stryker disable next-line CallExpression: une promesse ne se règle qu'une fois ; ceci rend la mémoire.
    attentes.delete(id);
    return attente;
  };

  const montrerPointeur = (p: { x: number; y: number; png: Uint8Array<ArrayBuffer> }) => {
    const avant = pointeur;
    pointeur = p.png.length > 0 ? URL.createObjectURL(new Blob([p.png], { type: "image/png" })) : null;
    o.surPointeur?.(pointeur === null ? null : { x: p.x, y: p.y, url: pointeur });
    if (avant !== null) URL.revokeObjectURL(avant);
  };

  const liberer = () => {
    cesser();
    ferme = true;
    document.removeEventListener("visibilitychange", accorder);
    [transport.surMessage, transport.surFermeture] = [null, null];
    if (pointeur !== null) URL.revokeObjectURL(pointeur);
    pointeur = null;
    for (const a of attentes.values()) a.rejeter(new ErreurHublot("ferme"));
  };

  transport.surMessage = (recu) => {
    const m = lireMessage(recu);
    switch (m?.sorte) {
      case "image":
        // Après « arreter », il en arrive encore.
        if (!demandee) return;
        octets += recu.length;
        armer();
        return decodeur.recevoir(m);
      case "pointeur":
        return montrerPointeur(m);
      case "etat": {
        const { sorte: _, ...reste } = m;
        etat = reste;
        return o.surEtat?.(etat);
      }
      case "capture":
        return prendre(m.id)?.finir(m.png);
      case "reponse": {
        const attente = prendre(m.id);
        return m.erreur === undefined ? attente?.finir() : attente?.rejeter(new ErreurHublot("bureau", m.erreur));
      }
    }
  };
  transport.surFermeture = () => {
    // Rien ne part dans un transport fermé.
    ferme = true;
    liberer();
    o.surFermeture?.();
  };
  document.addEventListener("visibilitychange", accorder);
  void codecsLus(navigateur).then((c) => {
    codecs = c;
    accorder();
  });

  return {
    /** Demande les images, ou une autre qualité. Page cachée, elles attendent son retour. */
    regarder(qualite: Qualite) {
      if (!dessin) return surErreur({ code: "toile" });
      voulue = qualite;
      accorder();
    },
    arreter() {
      voulue = null;
      accorder();
    },
    /** Le dernier état dit par le bureau. */
    etat: () => etat,
    /** Une demande sans réponse : `souris`, `touche`, `taille`… */
    envoyer,
    /** Un PNG de l'écran, ou d'une zone. */
    async capturer(zone?: Zone): Promise<Uint8Array<ArrayBuffer>> {
      const png = await demander((id) => ({ t: "capture", id, ...(zone && { zone }) }));
      if (!png) throw new ErreurHublot("bureau");
      return png;
    },
    async jouer(gestes: Geste[]): Promise<void> {
      await demander((id) => ({ t: "gestes", id, gestes }));
    },
    /** Libère tout, sauf le transport. */
    fermer() {
      if (!ferme) liberer();
    },
  };
}
