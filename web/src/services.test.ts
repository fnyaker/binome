import { describe, expect, it } from "vitest";

import type { ServiceRelie } from "./api";
import { detail, etat, faute, identifiantRequis, saisieDe, saisieNeuve, voulu } from "./services";

const notion: ServiceRelie = {
  id: "notion",
  nom: "Notion",
  livre: true,
  parties: [{ id: "notion", nom: "Notion", reliee: false }],
  relie: false,
  aRelier: false,
  compte: null,
  ecriture: false,
  tous: false,
  client: false,
  attend: false,
  erreur: null,
};
const google: ServiceRelie = {
  ...notion,
  id: "google",
  nom: "Google",
  parties: [
    { id: "gmail", nom: "Mail", reliee: false },
    { id: "drive", nom: "Drive", reliee: false },
  ],
};
const relie = { relie: true, compte: "ada@exemple.fr" };

describe("ce que montre un service", () => {
  it("son état, l'attente d'abord", () => {
    expect(etat(notion)).toBe("");
    expect(etat({ ...notion, relie: true })).toBe("Relié");
    expect(etat({ ...notion, relie: true, aRelier: true })).toBe("À relier de nouveau");
    expect(etat({ ...notion, relie: true, aRelier: true, attend: true })).toBe("En attente de ton accord");
  });

  it("à quoi il sert, ou ce qu'il donne", () => {
    expect(detail(google)).toBe("Ton mail, ton agenda et tes fichiers.");
    expect(detail(notion)).toBe("Tes pages et tes bases.");
    expect(detail({ ...notion, id: "suivi", livre: false })).toBe("Un service ajouté par son adresse.");
    const relies = google.parties.map((p) => ({ ...p, reliee: true }));
    expect(detail({ ...google, ...relie, parties: relies })).toBe("ada@exemple.fr, Mail et Drive, lecture seule, aux agents choisis");
    expect(detail({ ...google, ...relie, parties: [relies[0], google.parties[1]], ecriture: true, tous: true })).toBe(
      "ada@exemple.fr, Mail, lecture et écriture, à tous les agents",
    );
    // Une seule partie : son nom n'apprendrait rien.
    expect(detail({ ...notion, relie: true, parties: [{ ...notion.parties[0], reliee: true }] })).toBe("Lecture seule, aux agents choisis");
  });
});

describe("la demande", () => {
  it("part de tout, en lecture, pour des agents choisis", () => {
    expect(saisieDe(google)).toEqual({ id: "google", nom: "", adresse: "", parties: ["gmail", "drive"], ecriture: false, tous: false, client: "", secret: "" });
  });

  it("ou de ce qui est déjà relié", () => {
    const parties = [google.parties[0], { ...google.parties[1], reliee: true }];
    expect(saisieDe({ ...google, ...relie, parties, ecriture: true, tous: true })).toMatchObject({ parties: ["drive"], ecriture: true, tous: true });
  });

  it("dit ce qui manque avant d'ouvrir une page", () => {
    const s = saisieDe(google);
    expect(faute(s, google)).toContain("identifiant");
    expect(faute({ ...s, client: " " }, google)).toContain("identifiant");
    expect(faute({ ...s, client: "a", secret: " " }, google)).toContain("secret");
    expect(faute({ ...s, client: "a", secret: "b" }, google)).toBeNull();
    expect(faute({ ...s, client: "a" }, { ...google, client: true })).toContain("secret");
    expect(faute(s, { ...google, client: true })).toBeNull();
    expect(faute({ ...s, parties: [] }, { ...google, client: true })).toBe("Coche au moins une partie.");
    expect(faute(saisieDe(notion), notion)).toBeNull();
    const neuve = saisieNeuve();
    expect(faute(neuve, undefined)).toBe("Donne un nom et l'adresse du service.");
    expect(faute({ ...neuve, nom: "a", adresse: " " }, undefined)).not.toBeNull();
    expect(faute({ ...neuve, nom: " ", adresse: "a" }, undefined)).not.toBeNull();
    // Ailleurs que chez Google, un identifiant peut aller sans secret, et un
    // service ajouté n'a pas de parties.
    expect(faute({ ...neuve, client: "a" }, { ...notion, id: "suivi", livre: false, parties: [] })).toBeNull();
    expect(faute({ ...s, client: " " }, { ...google, client: true })).toBeNull();
    expect(faute({ ...neuve, nom: "Linear", adresse: "https://a.fr" }, undefined)).toBeNull();
    expect(identifiantRequis(google)).toBe(true);
    expect(identifiantRequis({ ...google, client: true })).toBe(false);
    expect(identifiantRequis(notion)).toBe(false);
    expect(identifiantRequis(undefined)).toBe(false);
  });

  it("envoie seulement ce qui est donné", () => {
    expect(voulu({ ...saisieDe(notion), tous: true })).toEqual({ id: "notion", corps: { parties: ["notion"], ecriture: false, tous: true } });
    expect(voulu({ ...saisieDe(notion), adresse: " ", client: " " }).corps).toEqual({ parties: ["notion"], ecriture: false, tous: false });
    const neuve = { ...saisieNeuve(), nom: " Mon  Suivi ", adresse: " https://a.fr/mcp ", client: "moi", secret: "" };
    expect(voulu(neuve)).toEqual({
      id: "mon-suivi",
      corps: { parties: [], ecriture: false, tous: false, adresse: "https://a.fr/mcp", client: { id: "moi", secret: "" } },
    });
  });
});
