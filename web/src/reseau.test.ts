import { describe, expect, it } from "vitest";

import type { NetworkCatalog } from "./api";
import {
  AUDIT_KINDS,
  MASQUE,
  MODES_RESEAU,
  agentsDuSecret,
  auditKindLabel,
  basculer,
  basculerAgent,
  detailAudit,
  domainesDe,
  groupesDe,
  libelleListes,
  lireDomaines,
  nomSecretErreur,
  plusAncien,
  valeurSecretErreur,
} from "./reseau";

const catalogue: NetworkCatalog = {
  provider: {
    id: "fournisseur",
    name: "Fournisseur du modèle du harness",
    harnesses: { "claude-code": ["api.anthropic.com", "claude.ai"], codex: ["api.openai.com", "claude.ai"] },
  },
  lists: [
    { id: "npm", name: "npm", group: "Dépôts de paquets", domains: ["registry.npmjs.org"] },
    { id: "pypi", name: "PyPI", group: "Dépôts de paquets", domains: ["pypi.org"] },
    { id: "github", name: "GitHub", group: "Forges Git", domains: ["github.com"] },
  ],
};

describe("réseau des conteneurs", () => {
  it("propose les trois modes, la liste blanche d'abord", () => {
    expect(MODES_RESEAU.map((m) => m.valeur)).toEqual(["allowlist", "blocklist", "unlimited"]);
    expect(MODES_RESEAU[2].libelle).toContain("réseau du PC");
  });

  it("regroupe les listes, le fournisseur en tête avec les domaines du harness", () => {
    const g = groupesDe(catalogue, "claude-code");
    expect(g.map((x) => x.groupe)).toEqual(["Fournisseur", "Dépôts de paquets", "Forges Git"]);
    expect(g[0].listes).toEqual([{ id: "fournisseur", name: "Fournisseur du modèle du harness", domains: ["api.anthropic.com", "claude.ai"] }]);
    expect(g[1].listes.map((l) => l.id)).toEqual(["npm", "pypi"]);
    // Sans harness (l'application, le projet), tous les fournisseurs, sans doublon et triés.
    expect(groupesDe(catalogue)[0].listes[0].domains).toEqual(["api.anthropic.com", "api.openai.com", "claude.ai"]);
    // Un harness inconnu n'a aucun domaine de fournisseur.
    expect(groupesDe(catalogue, "inconnu")[0].listes[0].domains).toEqual([]);
  });

  it("coche et décoche une liste", () => {
    expect(basculer(["fournisseur"], "npm")).toEqual(["fournisseur", "npm"]);
    expect(basculer(["fournisseur", "npm"], "fournisseur")).toEqual(["npm"]);
    expect(basculer([], "npm")).toEqual(["npm"]);
  });

  it("nomme les listes cochées", () => {
    expect(libelleListes(["fournisseur", "github", "perdue"], catalogue)).toBe("Fournisseur du modèle du harness, GitHub, perdue");
    expect(libelleListes([], catalogue)).toBe("aucune");
    expect(libelleListes(["npm"])).toBe("npm");
  });

  it("lit des domaines saisis, normalisés comme le moteur", () => {
    expect(lireDomaines("")).toEqual({ domaines: [], erreur: null });
    expect(lireDomaines(" Exemple.FR.\n*.api.exemple.com, git_lab.local ; exemple.fr")).toEqual({
      domaines: ["exemple.fr", "api.exemple.com", "git_lab.local"],
      erreur: null,
    });
    expect(lireDomaines("10.0.0.2").domaines).toEqual(["10.0.0.2"]);
    for (const faux of ["a*.b.fr", "http://exemple.fr", "a..b", "-a.fr", "a-.fr", "a/b", `${"a".repeat(64)}.fr`, "*."]) {
      expect(lireDomaines(`ok.fr ${faux}`)).toEqual({ domaines: ["ok.fr"], erreur: `« ${faux} » n'est pas un nom de domaine` });
    }
    // 63 caractères par étiquette, 253 en tout.
    expect(lireDomaines(`${"a".repeat(63)}.fr`).erreur).toBeNull();
    const long = Array.from({ length: 4 }, () => "a".repeat(63)).join(".");
    expect(long.length).toBe(255);
    expect(lireDomaines(long).erreur).not.toBeNull();
    expect(lireDomaines(long.slice(2)).erreur).toBeNull();
    expect(domainesDe(["a.fr", "b.fr"])).toBe("a.fr\nb.fr");
  });
});

describe("coffre à secrets", () => {
  it("vérifie un nom de variable comme le moteur", () => {
    expect(nomSecretErreur("JETON_GITHUB")).toBeNull();
    expect(nomSecretErreur("_x9")).toBeNull();
    expect(nomSecretErreur("a".repeat(128))).toBeNull();
    for (const faux of ["", "9A", "A-B", "A B", "a".repeat(129), "É"]) {
      expect(nomSecretErreur(faux)).toBe(`« ${faux} » n'est pas un nom de variable (lettres, chiffres et _, sans chiffre au début)`);
    }
    for (const r of ["PATH", "home", "HTTPS_PROXY", "no_proxy", "BINOME_TOKEN", "binome_x", "NODE_USE_ENV_PROXY", "HTTP_PROXY"]) {
      expect(nomSecretErreur(r)).toBe(`la variable ${r} est réglée par Binome`);
    }
  });

  it("vérifie une valeur : au moins quatre caractères, ou rien", () => {
    expect(valeurSecretErreur("abcd")).toBeNull();
    expect(valeurSecretErreur("")).toBeNull();
    expect(valeurSecretErreur("abc")).toBe("un secret fait au moins 4 caractères : plus court, il ne pourrait pas être masqué");
    expect(MASQUE).toBe("••••••••");
  });

  it("dit quels agents reçoivent un secret et en coche un", () => {
    const roster = [
      { id: "a1", name: "Assistant" },
      { id: "a2", name: "Critique" },
    ];
    expect(agentsDuSecret(undefined, roster)).toBe("tous les agents");
    expect(agentsDuSecret(["a2", "perdu"], roster)).toBe("Critique");
    expect(agentsDuSecret([], roster)).toBe("aucun agent");
    expect(agentsDuSecret(["a1", "a2"], roster)).toBe("Assistant, Critique");
    // Décocher depuis « tous » garde les autres agents.
    expect(basculerAgent(undefined, "a1", roster)).toEqual(["a2"]);
    expect(basculerAgent(["a2"], "a1", roster)).toBeUndefined();
    expect(basculerAgent(["a1", "a2"], "a2", roster)).toEqual(["a1"]);
    expect(basculerAgent([], "a2", roster)).toEqual(["a2"]);
  });
});

describe("journal d'audit", () => {
  it("nomme chaque sorte d'entrée", () => {
    expect(AUDIT_KINDS).toEqual([
      { kind: "tool", label: "Outil MCP" },
      { kind: "command", label: "Commande" },
      { kind: "file", label: "Fichier" },
      { kind: "network", label: "Réseau" },
      { kind: "approval", label: "Approbation" },
    ]);
    expect(auditKindLabel("network")).toBe("Réseau");
    expect(auditKindLabel("tool")).toBe("Outil MCP");
  });

  it("donne le numéro à partir duquel lire les plus anciennes", () => {
    expect(plusAncien([])).toBeUndefined();
    expect(plusAncien([{ seq: 9 }, { seq: 4 }, { seq: 2 }])).toBe(2);
  });

  it("déplie les arguments d'un outil, et rend le reste tel quel", () => {
    expect(detailAudit('{"texte":"Hypothèse","x":0,"options":{"a":[1]}}')).toEqual([
      { nom: "texte", valeur: "Hypothèse" },
      { nom: "x", valeur: "0" },
      { nom: "options", valeur: '{"a":[1]}' },
    ]);
    // Coupé par le moteur, ou pas un objet : du texte.
    for (const brut of ['{"texte":"Hypo', "exemple.fr:443", "42", "null", '["a"]']) expect(detailAudit(brut)).toEqual([{ nom: null, valeur: brut }]);
    expect(detailAudit("{}")).toEqual([]);
    expect(detailAudit("")).toEqual([]);
  });
});
