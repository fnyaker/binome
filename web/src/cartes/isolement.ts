// Ce que la CSP d'une carte ne couvre pas (docs/cartes.md § 2) : WebRTC
// enverrait des données sans passer par `connect-src`. Chromium le ferme par
// l'en-tête `Connection-Allowlist` ; pour les autres navigateurs, le pont
// retire WebRTC avant le code de la carte, et les cadres imbriqués, qui en
// apporteraient un neuf.

import { tr } from "../langues/langue";

const WEBRTC = ["RTCPeerConnection", "webkitRTCPeerConnection", "mozRTCPeerConnection"];
const CADRES = "iframe, frame, object, embed";

/** Isole la page ; rend de quoi arrêter. */
export function isoler(fenetre: Window & typeof globalThis, signaler: (message: string) => void): () => void {
  for (const nom of WEBRTC) delete (fenetre as unknown as Record<string, unknown>)[nom];

  const retirer = (cadre: Element) => {
    cadre.remove();
    signaler(tr("Cadre imbriqué retiré (<{localName}>) : une carte ne peut pas contenir d'autre page.", { localName: cadre.localName }));
  };
  const observateur = new fenetre.MutationObserver((changements) => {
    // Une racine changée plusieurs fois n'est relue qu'une fois.
    for (const cible of new Set(changements.map((c) => c.target as Element)))
      for (const cadre of cible.querySelectorAll(CADRES)) retirer(cadre);
  });
  const observer = (racine: Node) => observateur.observe(racine, { childList: true, subtree: true });
  observer(fenetre.document);

  const proto = fenetre.Element.prototype;
  const attacher = proto.attachShadow;
  proto.attachShadow = function (this: Element, options: ShadowRootInit) {
    const racine = attacher.call(this, options);
    observer(racine);
    return racine;
  };
  return () => {
    observateur.disconnect();
    proto.attachShadow = attacher;
  };
}
