// Traduit ce qui est écrit dans la page d'une carte (docs/cartes.md § 1) : les
// textes et les infobulles de carte.html, avant que son code démarre. Ce que le
// code écrit ensuite passe par `binome.texte`.

const ATTRIBUTS = ["title", "aria-label", "placeholder"];
const MUETS = "script, style, textarea";

/** Traduit au fil de la lecture, jusqu'au script de la carte
 * (`<script data-code>`) ; rend de quoi arrêter. */
export function traduirePage(fenetre: Window & typeof globalThis, texte: (francais: string) => string): () => void {
  const { document } = fenetre;
  // Une traduction peut être le français d'un autre texte : une seule fois.
  const faits = new WeakSet<Node>();
  const passer = () => {
    const suite = document.createTreeWalker(document.body, fenetre.NodeFilter.SHOW_TEXT);
    while (suite.nextNode()) {
      const noeud = suite.currentNode as Text;
      if (faits.has(noeud) || noeud.parentElement!.closest(MUETS)) continue;
      const cle = noeud.data.trim().replace(/\s+/g, " ");
      const traduit = texte(cle);
      if (traduit === cle) continue;
      faits.add(noeud);
      // Les espaces autour séparent des balises voisines.
      noeud.data = /^\s*/.exec(noeud.data)![0] + traduit + /\s*$/.exec(noeud.data)![0];
    }
    for (const e of document.body.querySelectorAll(ATTRIBUTS.map((a) => `[${a}]`).join())) {
      if (faits.has(e)) continue;
      faits.add(e);
      for (const a of ATTRIBUTS) if (e.hasAttribute(a)) e.setAttribute(a, texte(e.getAttribute(a)!));
    }
  };
  const observateur = new fenetre.MutationObserver(() => {
    if (!document.body) return;
    passer();
    if (document.querySelector("script[data-code]")) observateur.disconnect();
  });
  observateur.observe(document, { childList: true, subtree: true });
  return () => observateur.disconnect();
}
