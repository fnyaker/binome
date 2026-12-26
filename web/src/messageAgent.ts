// Ce que Binome ou une carte écrit à un agent (docs/file-de-taches.md,
// docs/apercu.md § 6) passe par le fil. L'humain en lit le début ; la suite,
// qui parle à l'agent, s'ouvre à la demande.

export interface Consigne {
  debut: string;
  suite: string;
}

export function consigneALAgent(texte: string): Consigne | null {
  // D'une carte : la première ligne dit la tâche. Sur les tests d'une version,
  // reconnue à l'outil de l'agent qu'elle nomme : la première phrase.
  const debut = texte.startsWith("[carte « ")
    ? texte.split("\n")[0]
    : texte.includes("tester_version")
      ? (/^.*?[.:](?=\s)/.exec(texte)?.[0] ?? texte)
      : texte;
  const suite = texte.slice(debut.length).trim();
  return suite ? { debut, suite } : null;
}
