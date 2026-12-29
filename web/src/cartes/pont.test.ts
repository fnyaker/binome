// Le pont côté interface (docs/cartes.md § 4) avec une carte simulée : les
// appels arrivent par `recevoir`, les réponses partent par `postMessage`.

import { type Mock, beforeEach, describe, expect, it, vi } from "vitest";

import { type Hote, creerPontHote } from "./pont";

let recu: unknown[];
let cadre: { postMessage: (m: unknown, cible: string) => void };
let hote: Record<keyof Hote, Mock>;
let temps: number;
let prise: { send: Mock; close: Mock; onmessage?: (e: unknown) => void };
let pont: ReturnType<typeof creerPontHote>;

beforeEach(() => {
  recu = [];
  temps = 1000;
  prise = { send: vi.fn(), close: vi.fn() };
  cadre = { postMessage: vi.fn((m: unknown, cible: string) => { expect(cible).toBe("*"); recu.push(m); }) };
  hote = {
    manifeste: vi.fn(() => ({ lit: ["n1"], modifie: ["n2"], tunnels: ["ecran"] })),
    relierTunnel: vi.fn(() => prise),
    ecrireEtat: vi.fn(),
    lireElement: vi.fn((id: string) =>
      id === "absent" ? null : { id, sorte: "note", texte: "t", x: 1, y: 2, largeur: 3, hauteur: 4 },
    ),
    taille: vi.fn(),
    reglages: vi.fn(),
    modifier: vi.fn(async () => {}),
    demander: vi.fn(async () => {}),
    emettre: vi.fn(async () => ({ sujet: "x", horodatage: 1 })),
    ecouter: vi.fn(async () => null),
    lancerFlux: vi.fn(async () => "fait"),
    retenir: vi.fn(async () => ({ id: "n1" })),
    historique: vi.fn(async () => [1, 2]),
    appeler: vi.fn(async () => ({ somme: 3 })),
    appelerBackend: vi.fn(async () => ({ moyenne: 2 })),
    repondre: vi.fn(async () => {}),
    fichiers: vi.fn(async (op: string) => ({ op })),
    ecrireFichier: vi.fn(async () => {}),
    deposerDocument: vi.fn(async () => ({ document: "e1" })),
    urlDocument: vi.fn(async () => ({ url: "/d/x" })),
    echap: vi.fn(),
    travail: vi.fn(),
    annuler: vi.fn(),
    erreur: vi.fn(),
    battement: vi.fn(),
    pret: vi.fn(),
    molette: vi.fn(),
  } as unknown as Record<keyof Hote, Mock>;
  pont = creerPontHote(hote as unknown as Hote, () => cadre, () => temps);
});

const appel = async (n: number, op: string, args: unknown) => {
  pont.recevoir({ source: cadre, data: { binome: 1, n, op, args } });
  await vi.waitFor(() => expect(recu.find((m) => (m as { n: number }).n === n)).toBeDefined());
  return recu.find((m) => (m as { n: number }).n === n);
};
const ok = (n: number, valeur: unknown = null) => ({ binome: 1, n, ok: true, valeur });
const ko = (n: number, erreur: string) => ({ binome: 1, n, ok: false, erreur });

describe("les appels de la carte", () => {
  it("appelle son back-end", async () => {
    const args = { nom: "analyser", donnees: { a: 1 }, delai: 500 };
    expect(await appel(1, "backend.appeler", args)).toEqual(ok(1, { moyenne: 2 }));
    expect(hote.appelerBackend).toHaveBeenLastCalledWith("analyser", { a: 1 }, 500);
    await appel(2, "backend.appeler", { nom: "analyser" });
    expect(hote.appelerBackend).toHaveBeenLastCalledWith("analyser", null, undefined);
    expect(await appel(3, "backend.appeler", {})).toEqual(ko(3, "« nom » doit être un texte non vide."));
    expect(await appel(4, "backend.appeler", { nom: "a", delai: 0 })).toEqual(ko(4, "« delai » doit être un entier positif."));
    expect(hote.appelerBackend).toHaveBeenCalledTimes(2);
  });

  it("écrit l'état au nom de l'humain, dans les limites", async () => {
    expect(await appel(1, "etat.ecrire", { cle: "n", valeur: { a: [1] } })).toEqual(ok(1));
    expect(hote.ecrireEtat).toHaveBeenCalledWith("n", { a: [1] });
    expect(await appel(2, "etat.ecrire", { cle: "n", valeur: null })).toEqual(ok(2));
    expect(await appel(3, "etat.ecrire", { cle: "n" })).toEqual(ok(3));
    expect(hote.ecrireEtat).toHaveBeenLastCalledWith("n", null);
    const cle = "La clé d'état doit faire de 1 à 200 caractères.";
    expect(await appel(4, "etat.ecrire", { cle: "", valeur: 1 })).toEqual(ko(4, cle));
    expect(await appel(5, "etat.ecrire", { cle: "é".repeat(201), valeur: 1 })).toEqual(ko(5, cle));
    expect(await appel(6, "etat.ecrire", { cle: 3, valeur: 1 })).toEqual(ko(6, cle));
    expect(await appel(7, "etat.ecrire", { cle: "é".repeat(200), valeur: 1 })).toEqual(ok(7));
    const gros = "La valeur d'état dépasse 64 Kio une fois en JSON.";
    // 65 536 octets au plus : deux guillemets et des « é » de deux octets.
    expect(await appel(8, "etat.ecrire", { cle: "g", valeur: "é".repeat(32767) })).toEqual(ok(8));
    expect(await appel(9, "etat.ecrire", { cle: "g", valeur: "é".repeat(32768) })).toEqual(ko(9, gros));
    expect(hote.ecrireEtat).toHaveBeenCalledTimes(5);
  });

  it("ouvre les réglages de la carte à sa demande", async () => {
    expect(await appel(1, "reglages", {})).toEqual(ok(1));
    expect(hote.reglages).toHaveBeenCalledTimes(1);
  });

  it("rend un élément lu en copie simple (l'état d'une carte est un proxy)", async () => {
    hote.lireElement.mockReturnValue(new Proxy({ id: "n1", etat: { a: 1 } }, {}));
    const r = await appel(1, "canevas.lire", { id: "n1" });
    expect(r).toEqual(ok(1, { id: "n1", etat: { a: 1 } }));
    structuredClone(r);
  });

  it("lit un élément du manifeste seulement", async () => {
    expect(await appel(1, "canevas.lire", { id: "n1" })).toEqual(
      ok(1, { id: "n1", sorte: "note", texte: "t", x: 1, y: 2, largeur: 3, hauteur: 4 }),
    );
    expect((await appel(2, "canevas.lire", { id: "n2" }) as { ok: boolean }).ok).toBe(true);
    expect(await appel(3, "canevas.lire", { id: "n3" })).toEqual(
      ko(3, "La carte n'a pas le droit de lire « n3 » : ajoute-le à manifeste.lit."),
    );
    hote.manifeste.mockReturnValue({ lit: ["absent"], modifie: [] });
    expect(await appel(4, "canevas.lire", { id: "absent" })).toEqual(ko(4, "Élément introuvable : « absent »."));
    expect(await appel(5, "canevas.lire", { id: 7 })).toEqual(ko(5, "« id » doit être un texte non vide."));
    expect(await appel(6, "canevas.lire", {})).toEqual(ko(6, "« id » doit être un texte non vide."));
    expect(await appel(7, "canevas.lire", { id: "" })).toEqual(ko(7, "« id » doit être un texte non vide."));
  });

  it("modifie par le moteur, après le manifeste", async () => {
    expect(await appel(1, "canevas.modifier", { id: "n2", champs: { texte: "x" } })).toEqual(ok(1));
    expect(hote.modifier).toHaveBeenCalledWith("n2", { texte: "x" });
    expect(await appel(2, "canevas.modifier", { id: "n1", champs: { texte: "x" } })).toEqual(
      ko(2, "La carte n'a pas le droit de modifier « n1 » : ajoute-le à manifeste.modifie."),
    );
    expect(await appel(3, "canevas.modifier", { id: "n2", champs: "x" })).toEqual(
      ko(3, "« champs » doit être un objet."),
    );
    expect(await appel(4, "canevas.modifier", { id: "n2", champs: null })).toEqual(
      ko(4, "« champs » doit être un objet."),
    );
    expect(await appel(6, "canevas.modifier", { champs: {} })).toEqual(ko(6, "« id » doit être un texte non vide."));
    hote.modifier.mockRejectedValueOnce(new Error("L'humain a refusé : la note."));
    expect(await appel(5, "canevas.modifier", { id: "n2", champs: {} })).toEqual(ko(5, "L'humain a refusé : la note."));
    expect(hote.modifier).toHaveBeenCalledTimes(2);
  });

  it("demande à un agent et change la taille", async () => {
    expect(await appel(1, "demander", { question: "Combien ?", agent: "Critique" })).toEqual(ok(1));
    expect(hote.demander).toHaveBeenCalledWith("Combien ?", "Critique");
    expect(await appel(2, "demander", { question: "Et ?" })).toEqual(ok(2));
    expect(hote.demander).toHaveBeenLastCalledWith("Et ?", undefined);
    expect(await appel(3, "demander", { question: 3 })).toEqual(ko(3, "« question » doit être un texte."));
    expect(await appel(4, "demander", { question: "x", agent: 3 })).toEqual(ko(4, "« agent » doit être un texte."));
    hote.demander.mockRejectedValueOnce("Trop de demandes : 5 par minute au plus.");
    expect(await appel(5, "demander", { question: "x" })).toEqual(ko(5, "Trop de demandes : 5 par minute au plus."));

    expect(await appel(6, "taille", { largeur: 120, hauteur: 60 })).toEqual(ok(6));
    expect(await appel(7, "taille", { largeur: 4000, hauteur: 4000 })).toEqual(ok(7));
    expect(hote.taille).toHaveBeenCalledWith(120, 60);
    const t = "La taille va de 120 à 4000 × 60 à 4000 pixels.";
    for (const [n, args] of [
      [8, { largeur: 119, hauteur: 60 }],
      [9, { largeur: 120, hauteur: 59 }],
      [10, { largeur: 4001, hauteur: 60 }],
      [11, { largeur: 120, hauteur: 4001 }],
      [12, { largeur: "200", hauteur: 100 }],
      [13, { largeur: 200 }],
    ] as const) {
      expect(await appel(n, "taille", args)).toEqual(ko(n, t));
    }
    expect(hote.taille).toHaveBeenCalledTimes(2);
  });

  it("refuse une opération inconnue ou un hôte qui casse", async () => {
    expect(await appel(1, "fichiers.effacer", {})).toEqual(ko(1, "Opération inconnue : « fichiers.effacer »."));
    expect(await appel(2, "etat.ecrire", null)).toEqual(ko(2, "La clé d'état doit faire de 1 à 200 caractères."));
    hote.ecrireEtat.mockImplementationOnce(() => { throw new Error("document fermé"); });
    expect(await appel(3, "etat.ecrire", { cle: "a", valeur: 1 })).toEqual(ko(3, "document fermé"));
  });

  it("50 appels par seconde au plus", async () => {
    for (let n = 1; n <= 50; n++) pont.recevoir({ source: cadre, data: { binome: 1, n, op: "taille", args: { largeur: 200, hauteur: 100 } } });
    expect(await appel(51, "taille", { largeur: 200, hauteur: 100 })).toEqual(ko(51, "Trop d'appels : 50 par seconde au plus."));
    temps += 999;
    expect((await appel(52, "taille", { largeur: 200, hauteur: 100 }) as { ok: boolean }).ok).toBe(false);
    temps += 1;
    expect(await appel(53, "taille", { largeur: 200, hauteur: 100 })).toEqual(ok(53));
    expect(hote.taille).toHaveBeenCalledTimes(51);
  });

  it("n'écoute que sa carte et ses messages", async () => {
    pont.recevoir({ source: {}, data: { binome: 1, n: 1, op: "taille", args: { largeur: 200, hauteur: 100 } } });
    pont.recevoir({ source: cadre, data: { n: 1, op: "taille", args: { largeur: 200, hauteur: 100 } } });
    pont.recevoir({ source: cadre, data: { binome: 1, n: "1", op: "taille", args: {} } });
    pont.recevoir({ source: cadre, data: { binome: 1, n: 1, op: 3 } });
    pont.recevoir({ source: cadre, data: null });
    pont.recevoir({ source: cadre, data: { binome: 1, signal: "inconnu", erreur: { message: "x" } } });
    pont.recevoir({ source: cadre, data: { binome: 1, n: 1 } });
    pont.recevoir({ source: cadre, data: { binome: 1, op: "taille", args: {} } });
    // Les réponses partent après un tour : on l'attend.
    await new Promise((r) => setTimeout(r, 0));
    expect(recu).toEqual([]);
    expect(hote.erreur).not.toHaveBeenCalled();
    expect(hote.battement).not.toHaveBeenCalled();
    expect(hote.taille).not.toHaveBeenCalled();
    // Sans cadre (carte retirée), rien ne part.
    const seul = creerPontHote(hote as unknown as Hote, () => null, () => temps);
    seul.recevoir({ source: null, data: { binome: 1, n: 1, op: "taille", args: {} } });
    seul.envoyerEtat({ a: 1 });
    expect(recu).toEqual([]);
  });
});

describe("l'ordre des écritures", () => {
  it.each([
    ["bus.emettre", "emettre", { sujet: "x" }],
    ["canevas.modifier", "modifier", { id: "n2", champs: {} }],
    ["fichiers.ecrire", "ecrireFichier", { chemin: "a", texte: "t" }],
  ] as const)("%s : la suivante attend la fin de la précédente, réussie ou non", async (op, methode, args) => {
    let refuser = (_: Error) => {};
    hote[methode].mockReturnValueOnce(new Promise((_, non) => (refuser = non)));
    pont.recevoir({ source: cadre, data: { binome: 1, n: 1, op, args } });
    pont.recevoir({ source: cadre, data: { binome: 1, n: 2, op, args } });
    await new Promise((r) => setTimeout(r, 5));
    expect(hote[methode]).toHaveBeenCalledTimes(1);
    // Une autre sorte d'écriture n'attend pas.
    await appel(3, "demander", { question: "q" });
    refuser(new Error("non"));
    await vi.waitFor(() => expect(recu).toHaveLength(3));
    expect(recu[1]).toEqual(ko(1, "non"));
    expect(recu[2]).toMatchObject({ n: 2, ok: true });
  });
});

describe("le bus d'événements", () => {
  it("émet par le moteur et rend l'événement", async () => {
    expect(await appel(1, "bus.emettre", { sujet: "x", donnees: { v: 1 }, portee: "projet" })).toEqual(
      ok(1, { sujet: "x", horodatage: 1 }),
    );
    expect(hote.emettre).toHaveBeenCalledWith("x", { v: 1 }, "projet");
    await appel(2, "bus.emettre", { sujet: "x" });
    expect(hote.emettre).toHaveBeenLastCalledWith("x", null, undefined);
    expect(await appel(3, "bus.emettre", { sujet: "" })).toEqual(ko(3, "« sujet » doit être un texte non vide."));
    expect(await appel(4, "bus.emettre", { sujet: "x", portee: 3 })).toEqual(ko(4, "« portee » doit être un texte."));
    hote.emettre.mockRejectedValueOnce(new Error("Trop d'événements : 50 par seconde au plus."));
    expect(await appel(5, "bus.emettre", { sujet: "x" })).toEqual(ko(5, "Trop d'événements : 50 par seconde au plus."));
    expect(hote.emettre).toHaveBeenCalledTimes(3);
  });

  it("lance un flux par le moteur, avec une entrée ou sans", async () => {
    expect(await appel(1, "flux.lancer", { nom: "Tri", entree: { x: 1 } })).toEqual(ok(1, "fait"));
    expect(hote.lancerFlux).toHaveBeenLastCalledWith("Tri", { x: 1 });
    expect(await appel(2, "flux.lancer", { nom: "Tri" })).toEqual(ok(2, "fait"));
    expect(hote.lancerFlux).toHaveBeenLastCalledWith("Tri", {});
    expect(await appel(3, "flux.lancer", {})).toEqual(ko(3, "« nom » doit être un texte non vide."));
  });

  it("garde une note dans la mémoire du projet, ou la corrige", async () => {
    expect(await appel(1, "memoire.retenir", { titre: "T", texte: "x" })).toEqual(ok(1, { id: "n1" }));
    expect(hote.retenir).toHaveBeenLastCalledWith({ titre: "T", texte: "x" });
    await appel(2, "memoire.retenir", { titre: "T", texte: "x", id: "n1", autre: 1 });
    expect(hote.retenir).toHaveBeenLastCalledWith({ titre: "T", texte: "x", id: "n1" });
    expect(await appel(3, "memoire.retenir", { titre: "", texte: "x" })).toEqual(ko(3, "« titre » doit être un texte non vide."));
    expect(await appel(4, "memoire.retenir", { titre: "T" })).toEqual(ko(4, "« texte » doit être un texte non vide."));
    expect(await appel(5, "memoire.retenir", { titre: "T", texte: "x", id: 3 })).toEqual(ko(5, "« id » doit être un texte non vide."));
    expect(hote.retenir).toHaveBeenCalledTimes(2);
  });

  it("s'abonne par le moteur, qui rend la dernière valeur", async () => {
    const derniere = { sujet: "x", donnees: 3, horodatage: 9 };
    hote.ecouter.mockResolvedValueOnce(derniere);
    expect(await appel(1, "bus.ecouter", { sujet: "x" })).toEqual(ok(1, derniere));
    expect(hote.ecouter).toHaveBeenCalledWith("x");
    expect(await appel(2, "bus.ecouter", { sujet: "x" })).toEqual(ok(2, null));
    expect(await appel(3, "bus.ecouter", {})).toEqual(ko(3, "« sujet » doit être un texte non vide."));
    expect(hote.ecouter).toHaveBeenCalledTimes(2);
  });

  it("le moteur limite le bus : il ne compte pas dans les 50 appels", async () => {
    for (let n = 1; n <= 50; n++) pont.recevoir({ source: cadre, data: { binome: 1, n, op: "taille", args: { largeur: 200, hauteur: 100 } } });
    expect(await appel(51, "bus.emettre", { sujet: "x" })).toEqual(ok(51, { sujet: "x", horodatage: 1 }));
    expect(await appel(53, "bus.appeler", { sujet: "x" })).toEqual(ok(53, { somme: 3 }));
    expect(await appel(54, "bus.repondre", { appel: 1 })).toEqual(ok(54));
    expect((await appel(52, "taille", { largeur: 200, hauteur: 100 }) as { ok: boolean }).ok).toBe(false);
  });

  it("relit les derniers événements", async () => {
    expect(await appel(1, "bus.historique", { sujet: "x", nombre: 5 })).toEqual(ok(1, [1, 2]));
    expect(hote.historique).toHaveBeenCalledWith("x", 5);
    expect(await appel(2, "bus.historique", { nombre: 5 })).toEqual(ko(2, "« sujet » doit être un texte non vide."));
    expect(await appel(3, "bus.historique", { sujet: "x", nombre: 0 })).toEqual(ko(3, "« nombre » doit être un entier positif."));
  });

  it("pose une question, sans retenir les suivantes", async () => {
    let fin = (_: unknown) => {};
    hote.appeler.mockReturnValueOnce(new Promise((r) => (fin = r)));
    pont.recevoir({ source: cadre, data: { binome: 1, n: 1, op: "bus.appeler", args: { sujet: "x", donnees: 1, delai: 500, portee: "projet" } } });
    expect(await appel(2, "bus.appeler", { sujet: "x" })).toEqual(ok(2, { somme: 3 }));
    fin("tard");
    await vi.waitFor(() => expect(recu[1]).toEqual(ok(1, "tard")));
    expect(hote.appeler.mock.calls).toEqual([
      ["x", 1, { delai: 500, portee: "projet" }],
      ["x", null, { delai: undefined, portee: undefined }],
    ]);
    expect(await appel(3, "bus.appeler", { sujet: "x", delai: "a" })).toEqual(ko(3, "« delai » doit être un entier positif."));
    expect(await appel(4, "bus.appeler", { sujet: "x", portee: 1 })).toEqual(ko(4, "« portee » doit être un texte."));
    expect(await appel(5, "bus.appeler", {})).toEqual(ko(5, "« sujet » doit être un texte non vide."));
  });

  it("passe la réponse de la carte, ou son erreur", async () => {
    expect(await appel(1, "bus.repondre", { appel: 7, donnees: { v: 1 } })).toEqual(ok(1));
    await appel(2, "bus.repondre", { appel: 7 });
    await appel(3, "bus.repondre", { appel: 7, erreur: "non" });
    expect(hote.repondre.mock.calls).toEqual([[7, { donnees: { v: 1 } }], [7, { donnees: null }], [7, { erreur: "non" }]]);
    expect(await appel(4, "bus.repondre", {})).toEqual(ko(4, "« appel » doit être un entier positif."));
  });

  it("passe un événement à la carte, en copie simple", () => {
    const evenement = new Proxy({ sujet: "x", donnees: { a: 1 }, horodatage: 2 }, {});
    pont.envoyerBus(evenement);
    expect(recu).toEqual([{ binome: 1, evenement: "bus", bus: { sujet: "x", donnees: { a: 1 }, horodatage: 2 } }]);
    structuredClone(recu[0]);
  });
});

describe("ce qu'une carte laisse en se fermant", () => {
  const garder = (sujet: unknown, donnees?: unknown, portee?: unknown) =>
    pont.recevoir({ source: cadre, data: { binome: 1, signal: "garder", sujet, donnees, portee } });

  it("part à la fermeture, la dernière valeur de chaque sujet, une fois", async () => {
    hote.emettre.mockRejectedValueOnce(new Error("refusé"));
    garder("a", 1);
    garder("a", 2, "projet");
    garder("b");
    expect(hote.emettre).not.toHaveBeenCalled();
    pont.fermer();
    pont.fermer();
    await vi.waitFor(() => expect(hote.emettre).toHaveBeenCalledTimes(2));
    expect(hote.emettre.mock.calls).toEqual([["a", 2, "projet"], ["b", null, undefined]]);
  });

  it("ne part pas si la carte l'a envoyée elle-même, et passe après ce qui est en route", async () => {
    let finir = () => {};
    hote.emettre.mockImplementationOnce(() => new Promise<void>((f) => (finir = f)));
    garder("a", 1);
    garder("b", 5);
    pont.recevoir({ source: cadre, data: { binome: 1, n: 1, op: "bus.emettre", args: { sujet: "a", donnees: 1 } } });
    pont.fermer();
    await new Promise((f) => setTimeout(f));
    expect(hote.emettre.mock.calls).toEqual([["a", 1, undefined]]);
    finir();
    await vi.waitFor(() => expect(hote.emettre).toHaveBeenCalledTimes(2));
    expect(hote.emettre).toHaveBeenLastCalledWith("b", 5, undefined);
  });

  it("un message mal formé est ignoré", async () => {
    garder("", 1);
    garder(3, 1);
    garder("a", 1, 4);
    pont.fermer();
    await new Promise((f) => setTimeout(f));
    expect(hote.emettre).not.toHaveBeenCalled();
  });
});

describe("les fichiers", () => {
  it("lit, donne l'adresse, liste et vérifie un motif par le moteur", async () => {
    expect(await appel(1, "fichiers.lire", { chemin: "a.md" })).toEqual(ok(1, { op: "lire" }));
    expect(hote.fichiers).toHaveBeenLastCalledWith("lire", { chemin: "a.md" });
    expect(await appel(2, "fichiers.url", { chemin: "a.png" })).toEqual(ok(2, { op: "url" }));
    expect(hote.fichiers).toHaveBeenLastCalledWith("url", { chemin: "a.png" });
    expect(await appel(3, "fichiers.lister", { motif: "*.md" })).toEqual(ok(3, { op: "lister" }));
    expect(hote.fichiers).toHaveBeenLastCalledWith("lister", { motif: "*.md" });
    expect(await appel(4, "fichiers.motif", { motif: "**" })).toEqual(ok(4, { op: "motif" }));
    expect(hote.fichiers).toHaveBeenLastCalledWith("motif", { motif: "**" });
    expect(await appel(5, "fichiers.lire", { chemin: "" })).toEqual(ko(5, "« chemin » doit être un texte non vide."));
    expect(await appel(6, "fichiers.url", {})).toEqual(ko(6, "« chemin » doit être un texte non vide."));
    expect(await appel(7, "fichiers.lister", { motif: 3 })).toEqual(ko(7, "« motif » doit être un texte non vide."));
    expect(await appel(8, "fichiers.motif", {})).toEqual(ko(8, "« motif » doit être un texte non vide."));
    expect(hote.fichiers).toHaveBeenCalledTimes(4);
    hote.fichiers.mockRejectedValueOnce(new Error("La carte n'a pas le droit de lire « x »"));
    expect(await appel(9, "fichiers.lire", { chemin: "x" })).toEqual(ko(9, "La carte n'a pas le droit de lire « x »"));
  });

  it("écrit un texte ou des octets en base64, par le moteur", async () => {
    expect(await appel(1, "fichiers.ecrire", { chemin: "a.txt", texte: "x" })).toEqual(ok(1));
    expect(hote.ecrireFichier).toHaveBeenLastCalledWith({ chemin: "a.txt", texte: "x" });
    expect(await appel(2, "fichiers.ecrire", { chemin: "b", base64: "AAE=" })).toEqual(ok(2));
    expect(hote.ecrireFichier).toHaveBeenLastCalledWith({ chemin: "b", base64: "AAE=" });
    // Un texte vide s'écrit aussi.
    expect(await appel(3, "fichiers.ecrire", { chemin: "c", texte: "" })).toEqual(ok(3));
    const contenu = "« texte » ou « base64 » doit être un texte.";
    expect(await appel(4, "fichiers.ecrire", { chemin: "d", texte: 3 })).toEqual(ko(4, contenu));
    expect(await appel(5, "fichiers.ecrire", { chemin: "d" })).toEqual(ko(5, contenu));
    expect(await appel(6, "fichiers.ecrire", { texte: "x" })).toEqual(ko(6, "« chemin » doit être un texte non vide."));
    expect(hote.ecrireFichier).toHaveBeenCalledTimes(3);
  });

  it("passe les fichiers changés à la carte, en copie simple", () => {
    const chemins = new Proxy([{ chemin: "a.md", existe: true }], {});
    pont.envoyerFichiers(chemins);
    expect(recu).toEqual([{ binome: 1, evenement: "fichiers", chemins: [{ chemin: "a.md", existe: true }] }]);
    structuredClone(recu[0]);
  });
});

describe("les signaux de la carte", () => {
  const signal = (data: Record<string, unknown>) => pont.recevoir({ source: cadre, data: { binome: 1, ...data } });

  it("Échap dans la carte la rend à sa taille", () => {
    signal({ signal: "echap" });
    expect(hote.echap).toHaveBeenCalledTimes(1);
    expect(hote.annuler).not.toHaveBeenCalled();
    signal({ signal: "annuler" });
    signal({ signal: "retablir" });
    expect(vi.mocked(hote.annuler).mock.calls).toEqual([[false], [true]]);
    expect(hote.pret).not.toHaveBeenCalled();
  });

  it("dit si elle garde un travail pas enregistré", () => {
    signal({ signal: "travail", enCours: true });
    signal({ signal: "travail", enCours: "oui" });
    expect(vi.mocked(hote.travail).mock.calls).toEqual([[true], [false]]);
  });

  it("prête, elle bat", () => {
    signal({ signal: "pret" });
    signal({ signal: "battement" });
    expect(hote.pret).toHaveBeenCalledTimes(1);
    expect(hote.battement).toHaveBeenCalledTimes(1);
  });

  it("une erreur distincte part une fois par chargement, nettoyée", () => {
    const e = { message: "Boum", champ: "js", ligne: 3, colonne: 2, pile: "Boum\n at f" };
    signal({ signal: "erreur", erreur: e });
    signal({ signal: "erreur", erreur: e });
    signal({ signal: "erreur", erreur: { ...e, colonne: 9 } });
    signal({ signal: "erreur", erreur: { ...e, ligne: 4 } });
    expect(hote.erreur.mock.calls.map((c) => c[0])).toEqual([e, { ...e, ligne: 4 }]);
    signal({ signal: "erreur", erreur: { message: "x", champ: "ailleurs", ligne: -1, colonne: 1.5, pile: 3 } });
    signal({ signal: "erreur", erreur: { message: "y", champ: "html", ligne: 0, colonne: 0 } });
    signal({ signal: "erreur", erreur: { message: "z", champ: "bibliotheque", ligne: 2 } });
    expect(hote.erreur.mock.calls.slice(2).map((c) => c[0])).toStrictEqual([
      { message: "x", champ: "page" },
      { message: "y", champ: "html" },
      { message: "z", champ: "bibliotheque", ligne: 2 },
    ]);
    signal({ signal: "erreur", erreur: { champ: "js" } });
    signal({ signal: "erreur", erreur: { message: "   " } });
    signal({ signal: "erreur", erreur: "texte" });
    signal({ signal: "erreur" });
    signal({ signal: "erreur", erreur: null });
    expect(hote.erreur).toHaveBeenCalledTimes(5);
    // Un nouveau chargement remet le compte à zéro.
    signal({ signal: "pret" });
    signal({ signal: "erreur", erreur: e });
    expect(hote.erreur).toHaveBeenCalledTimes(6);
  });

  it("50 erreurs distinctes par chargement au plus, coupées", () => {
    for (let i = 0; i < 60; i++) signal({ signal: "erreur", erreur: { message: `e${i}` } });
    expect(hote.erreur).toHaveBeenCalledTimes(50);
    pont.nouveauChargement();
    signal({ signal: "erreur", erreur: { message: "é".repeat(1500), pile: "p".repeat(2500) } });
    const e = hote.erreur.mock.calls[50][0] as { message: string; pile: string };
    expect([...e.message]).toHaveLength(1000);
    expect(e.pile).toHaveLength(2000);
  });
});

describe("ce que l'interface envoie", () => {
  it("une copie simple de l'état : un proxy ne passe pas postMessage", () => {
    const etat = { n: { a: 1 } };
    const proxy = new Proxy(etat, {});
    pont.envoyerEtat(proxy);
    const envoye = (recu[0] as { etat: unknown }).etat;
    expect(envoye).toEqual({ n: { a: 1 } });
    expect(envoye).not.toBe(proxy);
    expect((envoye as typeof etat).n).not.toBe(etat.n);
    structuredClone(recu[0]);
  });

  it("l'état et le thème", () => {
    pont.envoyerEtat({ n: 2 });
    pont.envoyerTouches({ annuler: ["Alt+U"], retablir: [] });
    expect(recu.pop()).toEqual({ binome: 1, evenement: "touches", touches: { annuler: ["Alt+U"], retablir: [] } });
    pont.envoyerTheme({ nom: "papier", accent: null });
    expect(recu).toEqual([
      { binome: 1, evenement: "etat", etat: { n: 2 } },
      { binome: 1, evenement: "theme", theme: { nom: "papier", accent: null } },
    ]);
  });
});

describe("la molette d'une carte", () => {
  const molette = { deltaMode: 0, deltaX: 1, deltaY: 2, wheelDeltaY: -6, ctrlKey: true, metaKey: false, x: 3, y: 4 };
  const dire = (m: unknown) => pont.recevoir({ source: cadre, data: { binome: 1, signal: "molette", molette: m } });

  it("arrive à l'interface, nettoyée", () => {
    dire({ ...molette, autre: "x" });
    expect(hote.molette).toHaveBeenCalledWith(molette);
    dire({ ...molette, wheelDeltaY: undefined, ctrlKey: "oui", metaKey: true });
    expect(hote.molette).toHaveBeenLastCalledWith({ ...molette, wheelDeltaY: undefined, ctrlKey: false, metaKey: true });
  });

  it("est ignorée si elle ne veut rien dire", () => {
    for (const m of [null, 3, { ...molette, deltaMode: 3 }, { ...molette, deltaX: "1" }, { ...molette, deltaY: NaN }, { ...molette, x: Infinity }, { ...molette, y: undefined }])
      dire(m);
    expect(hote.molette).not.toHaveBeenCalled();
  });
});

describe("les documents", () => {
  it("déposent un Blob par le moteur", async () => {
    const contenu = new Blob(["abc"]);
    expect(await appel(1, "documents.deposer", { contenu, nom: "a.csv", type: "text/csv" })).toEqual(
      ok(1, { document: "e1" }),
    );
    expect(hote.deposerDocument).toHaveBeenCalledWith(contenu, "a.csv", "text/csv");
    await appel(2, "documents.deposer", { contenu, nom: "a" });
    expect(hote.deposerDocument).toHaveBeenLastCalledWith(contenu, "a", "");
    expect(await appel(3, "documents.deposer", { contenu: "abc", nom: "a" })).toEqual(
      ko(3, "« contenu » doit être un Blob."),
    );
    expect(await appel(4, "documents.deposer", { contenu })).toEqual(ko(4, "« nom » doit être un texte non vide."));
    expect(hote.deposerDocument).toHaveBeenCalledTimes(2);
  });

  it("donnent leur adresse", async () => {
    const reference = { document: "e1", nom: "a.png", type: "image/png" };
    expect(await appel(1, "documents.url", { ...reference, taille: 3 })).toEqual(ok(1, { url: "/d/x" }));
    expect(hote.urlDocument).toHaveBeenCalledWith(reference);
    await appel(2, "documents.url", { document: "e1" });
    expect(hote.urlDocument).toHaveBeenLastCalledWith({ document: "e1", nom: "", type: "" });
    expect(await appel(3, "documents.url", {})).toEqual(ko(3, "« document » doit être un texte non vide."));
  });
});

describe("les tunnels", () => {
  const dire = (m: object) => pont.recevoir({ source: cadre, data: { binome: 1, ...m } });

  it("passe les octets par transfert, hors de la limite des appels", () => {
    dire({ tunnel: 1, ouvrir: "ecran" });
    expect(hote.relierTunnel).toHaveBeenCalledWith("ecran");
    prise.onmessage!({ data: '{"mode":"complet"}' });
    prise.onmessage!({ data: '{"ouvert":true}' });
    expect(recu).toEqual([{ binome: 1, tunnel: 1, ouvert: true }]);
    const octets = new ArrayBuffer(3);
    prise.onmessage!({ data: octets });
    expect(cadre.postMessage).toHaveBeenLastCalledWith({ binome: 1, tunnel: 1, octets }, "*", [octets]);
    for (let n = 1; n <= 200; n++) dire({ tunnel: 1, n, octets: new ArrayBuffer(1) });
    expect(prise.send).toHaveBeenCalledTimes(200);
    expect(recu).toHaveLength(202);
  });

  it("les ferme quand la carte se recharge ou s'en va", () => {
    for (const partir of [() => dire({ signal: "pret" }), () => pont.nouveauChargement(), () => pont.fermer()]) {
      dire({ tunnel: 1, ouvrir: "ecran" });
      prise.close.mockClear();
      partir();
      expect(prise.close).toHaveBeenCalledTimes(1);
    }
  });

  it("perd ce qui arrive pour une carte retirée", () => {
    let present = true;
    const p = creerPontHote(hote as unknown as Hote, () => (present ? cadre : null), () => temps);
    p.recevoir({ source: cadre, data: { binome: 1, tunnel: 1, ouvrir: "ecran" } });
    present = false;
    prise.onmessage!({ data: new ArrayBuffer(1) });
    expect(recu).toEqual([]);
  });

  it("refuse un tunnel que le manifeste ne nomme pas", () => {
    dire({ tunnel: 4, ouvrir: "son" });
    expect(recu).toEqual([{ binome: 1, tunnel: 4, refus: "La carte n'a pas de tunnel « son » : ajoute-le à manifeste.tunnels." }]);
    expect(hote.relierTunnel).not.toHaveBeenCalled();
  });
});
