// Ce qu'une carte écrit à un agent (docs/file-de-taches.md, docs/echanges.md)
// passe par le fil. L'humain en lit la première ligne ; la suite, qui parle à
// l'agent, s'ouvre à la demande.

export interface Consigne {
  debut: string;
  suite: string;
}

export function consigneDeCarte(texte: string): Consigne | null {
  if (!texte.startsWith("[carte « ")) return null;
  const [debut, ...reste] = texte.split("\n");
  const suite = reste.join("\n").trim();
  return suite ? { debut, suite } : null;
}
