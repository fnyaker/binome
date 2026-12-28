import { afterEach, describe, expect, it, vi } from "vitest";

import type { ChatMessage } from "./chat";
import { type ALire, type EnLecture, Lecteur, PHRASE_MAX, aLire, aSuivre, choixDeVoix, decouper, ecrit, modeDe } from "./lecture";

const lu = (text: string, fini = true, activities: ChatMessage["activities"] = []) => aLire({ text, activities }, fini);

describe("les phrases d'un paragraphe", () => {
  it("coupe après un point, une question, une exclamation ou des points de suite", () => {
    expect(decouper("Un. Deux ? Trois ! Quatre… Cinq")).toEqual(["Un.", "Deux ?", "Trois !", "Quatre…", "Cinq"]);
    expect(decouper("Il dit « Oui. » Puis (non.) Ensuite.")).toEqual(["Il dit « Oui. »", "Puis (non.)", "Ensuite."]);
    expect(decouper("Quoi ?! Rien.")).toEqual(["Quoi ?!", "Rien."]);
  });

  it("ne coupe ni un nombre, ni un fichier, ni une abréviation", () => {
    expect(decouper("La version 1.24 lit main.rs. Fin.")).toEqual(["La version 1.24 lit main.rs.", "Fin."]);
    expect(decouper("Voir p. ex. la suite.")).toEqual(["Voir p. ex. la suite."]);
    expect(decouper("Vu par Mme. Durand et J. Martin (cf. Annexe).")).toEqual(["Vu par Mme. Durand et J. Martin (cf. Annexe)."]);
    // Un mot qui finit comme une abréviation n'en est pas une.
    expect(decouper("Le bus. Il part.")).toEqual(["Le bus.", "Il part."]);
  });

  it("une abréviation compte dès le premier mot, pas quand la phrase va plus loin", () => {
    expect(decouper("M. Durand part. Elle reste.")).toEqual(["M. Durand part.", "Elle reste."]);
    expect(decouper("Il dit « Oui.» Puis rien.")).toEqual(["Il dit « Oui.»", "Puis rien."]);
  });

  it("resserre les espaces", () => expect(decouper("  Un\n mot.   Puis\tdeux.  ")).toEqual(["Un mot.", "Puis deux."]));

  it("coupe une phrase trop longue à la dernière virgule, sinon entre deux mots", () => {
    const debut = `${"mot ".repeat(40)}fin,`;
    const [a, b, ...reste] = decouper(`${debut} ${"mot ".repeat(35)}bout`);
    expect(a).toBe(debut);
    expect(b).toBe(`${"mot ".repeat(35)}bout`);
    expect(reste).toEqual([]);

    const sans = decouper("abcd ".repeat(100).trim());
    expect(sans.join(" ")).toBe("abcd ".repeat(100).trim());
    expect(sans[0]).toHaveLength(279);
    // Une virgule trop près du début ne sert pas.
    expect(decouper(`Oui, ${"abcd ".repeat(100)}`)[0].length).toBeGreaterThan(200);
    expect(decouper(`${"a".repeat(PHRASE_MAX - 2)} b`)).toEqual([`${"a".repeat(PHRASE_MAX - 2)} b`]);
  });

  it("coupe aussi à un point-virgule ou à deux-points", () => {
    for (const signe of [";", ":"]) {
      const debut = `${"mot ".repeat(40)}fin${signe}`;
      expect(decouper(`${debut} ${"mot ".repeat(35)}bout`)).toEqual([debut, `${"mot ".repeat(35)}bout`]);
    }
  });

  it("ne perd rien quand un long mot suit la virgule", () => {
    // Après la virgule : 99 signes, une espace, puis le mot.
    const debut = `${"mot ".repeat(40)}fin,`;
    const suite = `${"abc ".repeat(24)}abc`;
    const juste = "x".repeat(PHRASE_MAX - 100);
    expect(decouper(`${debut} ${suite} ${juste}`)).toEqual([debut, `${suite} ${juste}`]);
    expect(decouper(`${debut} ${suite} ${juste}x`)).toEqual([`${debut} ${suite}`, `${juste}x`]);
  });

  it("tait un mot interminable", () => expect(decouper(`Clé ${"x".repeat(PHRASE_MAX + 1)} finie.`)).toEqual(["Clé", "finie."]));
});

describe("ce qui se lit d'un message", () => {
  it("retire la mise en forme, le code et les liens", () => {
    expect(
      lu(
        "# Titre\n\nUn **mot** et `cargo test`. Voir [la page](https://a.b) ou https://c.d/e.\n\n```rust\nfn main() {}\n```\n\n- un\n- deux\n\n> cité\n\n---\n\n1. premier",
      ),
    ).toEqual(["Titre", "Un mot et cargo test.", "Voir la page ou un lien.", "Bloc de code.", "un", "deux", "cité", "premier"]);
  });

  it("dit un lien qui parle d'une adresse, pas une adresse seule", () => {
    expect(lu("Voici [le `http://a.b`](http://a.b), ou http://c.d/e.")).toEqual(["Voici le http://a.b, ou un lien."]);
  });

  it("un retour à la ligne sépare deux mots", () => expect(lu("un  \ndeux\\\ntrois")).toEqual(["un deux trois"]));

  it("retire les signes restés seuls et le pictogramme du début", () => {
    expect(lu("\u2705 Un **gras et un ~~trait.")).toEqual(["Un gras et un trait."]);
  });

  it("dit la taille d'un tableau au lieu de l'épeler", () => {
    expect(lu("| a | b |\n|---|---|\n| 1 | 2 |")).toEqual(["Tableau de 1 ligne."]);
    expect(lu("| a |\n|---|\n| 1 |\n| 2 |")).toEqual(["Tableau de 2 lignes."]);
  });

  it("ne dit ni un pictogramme ni une ligne de signes", () => {
    // Ce qu'il séparait reste séparé.
    expect(lu("Bravo\u{1f389}merci")).toEqual(["Bravo merci"]);
    expect(lu("Fini \u{1f389}\u{1f1eb}\u{1f1f7} bravo.\n\n…\n\n***")).toEqual(["Fini bravo."]);
    expect(lu("")).toEqual([]);
  });

  it("garde l'ordre autour d'un outil, sans le dire", () => {
    const outil = { kind: "tool", id: "t", title: "Lire a.rs", status: "completed", at: 9 } as const;
    expect(lu("Je lis.\n\nC'est fait.", true, [outil])).toEqual(["Je lis.", "C'est fait."]);
  });

  it("ce qui précède un outil est entier : il se lit pendant que l'outil tourne", () => {
    const outil = { kind: "tool", id: "t", title: "Lire a.rs", status: "in_progress", at: 7 } as const;
    expect(lu("Je lis.", false)).toEqual([]);
    expect(lu("Je lis.", false, [outil])).toEqual(["Je lis."]);
    expect(lu("Je lis.C'est", false, [outil])).toEqual(["Je lis."]);
  });

  it("pendant l'écriture, la dernière phrase attend et rien de dit ne change", () => {
    const texte = "Bonjour **toi. Ça** va ?\n\nVoici `a.b` :\n\n```js\nlet a = 1;\nlet b;\n```\n\n| a |\n|---|\n| 1 |\n\n- « Un point. » Un autre.\n\nFin.";
    const tout = lu(texte);
    expect(tout).toHaveLength(8);
    let avant: string[] = [];
    for (let i = 0; i <= texte.length; i++) {
      const ici = lu(texte.slice(0, i), false);
      expect(ici.slice(0, avant.length)).toEqual(avant);
      avant = ici;
    }
    expect(avant).toEqual(tout.slice(0, -1));
    expect(lu("Un.", false)).toEqual([]);
  });
});

/** Une fausse sortie : chaque son dure jusqu'à ce qu'on le finisse. */
function sortie() {
  const dits: string[] = [];
  const demandes: string[] = [];
  const vus: (EnLecture | null)[] = [];
  const echecs: unknown[] = [];
  let finir = () => {};
  const s = {
    lire: vi.fn(async (phrase: string, agent: string | null, _: AbortSignal) => {
      demandes.push(`${agent} ${phrase}`);
      if (phrase === "panne") throw new Error("503 panne");
      return phrase as unknown as ArrayBuffer;
    }),
    jouer: (son: ArrayBuffer, signal: AbortSignal) =>
      new Promise<void>((r) => {
        dits.push(son as unknown as string);
        finir = r;
        signal.addEventListener("abort", () => r());
      }),
    change: (e: EnLecture | null) => void vus.push(e),
    echec: (e: unknown) => void echecs.push(e),
  };
  const attendre = () => new Promise((r) => setTimeout(r));
  return { s, dits, demandes, vus, echecs, attendre, fin: async () => (finir(), await attendre()) };
}
const m = (id: string, phrases: string[], fini = true): ALire => ({ id, agent: `agent-${id}`, auteur: id.toUpperCase(), phrases, fini });

describe("la file de lecture", () => {
  it("lit phrase par phrase, prépare la suivante, et dit où elle en est", async () => {
    const t = sortie();
    const l = new Lecteur(t.s);
    l.ajouter(m("a", ["un", "deux", "trois"]));
    l.ajouter(m("b", ["quatre"]));
    expect(l.a("a")).toBe(true);
    expect(l.a("c")).toBe(false);
    await t.attendre();
    expect(t.dits).toEqual(["un"]);
    // Une seule d'avance : le moteur n'en lit qu'une à la fois.
    expect(t.demandes).toEqual(["agent-a un", "agent-a deux"]);
    expect(t.vus).toEqual([
      { id: "a", auteur: "A", phrase: null },
      { id: "a", auteur: "A", phrase: "un" },
    ]);
    await t.fin();
    await t.fin();
    // Le message d'après se prépare pendant la dernière phrase.
    expect(t.dits).toEqual(["un", "deux", "trois"]);
    expect(t.demandes.at(-1)).toBe("agent-b quatre");
    await t.fin();
    await t.fin();
    expect(t.dits).toEqual(["un", "deux", "trois", "quatre"]);
    expect(t.s.lire).toHaveBeenCalledTimes(4);
    expect(t.vus.at(-1)).toBeNull();
    expect(l.a("a") || l.a("b")).toBe(false);
    // Elle repart.
    l.ajouter(m("c", ["cinq"]));
    await t.attendre();
    expect(t.dits.at(-1)).toBe("cinq");
  });

  it("attend la suite d'un message qui s'écrit", async () => {
    const t = sortie();
    const l = new Lecteur(t.s);
    l.ajouter(m("a", ["un"], false));
    await t.attendre();
    await t.fin();
    expect(t.dits).toEqual(["un"]);
    expect(t.vus.at(-1)).toEqual({ id: "a", auteur: "A", phrase: null });
    l.ajouter(m("a", ["un", "deux"], false));
    await t.attendre();
    expect(t.dits).toEqual(["un", "deux"]);
    await t.fin();
    l.ajouter(m("a", ["un", "deux"], true));
    await t.attendre();
    expect(t.vus.at(-1)).toBeNull();
    expect(l.a("a")).toBe(false);
    // Finir n'est pas une panne.
    expect(t.echecs).toEqual([]);
  });

  it("se tait tout de suite et rend ce qu'elle abandonne", async () => {
    const t = sortie();
    const l = new Lecteur(t.s);
    expect(l.arreter()).toEqual([]);
    expect(t.vus).toEqual([]);
    l.ajouter(m("a", ["un", "deux"]));
    l.ajouter(m("b", ["trois"]));
    await t.attendre();
    expect(l.arreter()).toEqual(["a", "b"]);
    expect(t.vus.at(-1)).toBeNull();
    expect(t.s.lire.mock.calls[0][2].aborted).toBe(true);
    await t.attendre();
    expect(t.dits).toEqual(["un"]);
    expect(t.vus.filter((v) => v === null)).toHaveLength(1);
    expect(t.echecs).toEqual([]);
  });

  it("s'arrête aussi pendant qu'elle attend la suite, ou un son", async () => {
    const t = sortie();
    const l = new Lecteur(t.s);
    l.ajouter(m("a", [], false));
    await t.attendre();
    l.arreter();
    await t.attendre();
    l.ajouter(m("b", ["un"]));
    l.arreter();
    await t.attendre();
    expect(t.dits).toEqual([]);
    expect(t.vus.at(-1)).toBeNull();
  });

  it("le bouton passe devant la file", async () => {
    const t = sortie();
    const l = new Lecteur(t.s);
    l.ajouter(m("a", ["un"]));
    await t.attendre();
    l.lire(m("b", ["deux"]));
    await t.attendre();
    expect(t.dits).toEqual(["un", "deux"]);
    expect(l.a("a")).toBe(false);
    expect(t.vus.at(-1)).toEqual({ id: "b", auteur: "B", phrase: "deux" });
  });

  it("ce qui se préparait quand le bouton passe devant ne sonne pas", async () => {
    const t = sortie();
    const l = new Lecteur(t.s);
    l.ajouter(m("a", ["un", "deux"]));
    // Le son de « un » n'est pas encore là.
    l.lire(m("b", ["trois", "quatre"]));
    await t.attendre();
    expect(t.dits).toEqual(["trois"]);
    expect(t.demandes).toEqual(["agent-a un", "agent-b trois", "agent-b quatre"]);
    expect(t.vus).not.toContainEqual({ id: "a", auteur: "A", phrase: "un" });
    expect(l.a("b")).toBe(true);
    await t.fin();
    expect(t.dits).toEqual(["trois", "quatre"]);
    await t.fin();
    expect(l.a("b")).toBe(false);
    expect(t.vus.at(-1)).toBeNull();
  });

  it("un son abandonné en route n'est pas une panne", async () => {
    const t = sortie();
    t.s.lire.mockImplementation((_p, _a, signal) => new Promise((_, non) => signal.addEventListener("abort", () => non(new DOMException("x", "AbortError")))));
    const l = new Lecteur(t.s);
    l.ajouter(m("a", ["un"]));
    l.arreter();
    await t.attendre();
    expect(t.echecs).toEqual([]);
    expect(t.vus).toEqual([{ id: "a", auteur: "A", phrase: null }, null]);
  });

  it("une panne préparée d'avance attend son tour, sans erreur perdue", async () => {
    const t = sortie();
    const perdues: unknown[] = [];
    const noter = (e: unknown) => void perdues.push(e);
    process.on("unhandledRejection", noter);
    // Sans `vi.fn`, qui attraperait l'erreur à notre place.
    const lire = async (phrase: string) => {
      if (phrase === "panne") throw new Error("503 panne");
      return phrase as unknown as ArrayBuffer;
    };
    const l = new Lecteur({ ...t.s, lire });
    l.ajouter(m("a", ["un", "panne"]));
    await t.attendre();
    await t.attendre();
    l.arreter();
    process.off("unhandledRejection", noter);
    expect(perdues).toEqual([]);
    expect(t.echecs).toEqual([]);
    expect(t.dits).toEqual(["un"]);
  });

  it("relire un message redemande ses sons : un son joué ne se rejoue pas", async () => {
    const t = sortie();
    const l = new Lecteur(t.s);
    l.ajouter(m("a", ["un"]));
    l.ajouter(m("b", ["deux"]));
    await t.attendre();
    await t.fin();
    l.ajouter(m("a", ["un"]));
    await t.fin();
    expect(t.dits).toEqual(["un", "deux", "un"]);
    expect(t.demandes).toEqual(["agent-a un", "agent-b deux", "agent-a un"]);
  });

  it("une panne se dit une fois et vide la file, au tour de sa phrase", async () => {
    const t = sortie();
    const l = new Lecteur(t.s);
    l.ajouter(m("a", ["un", "panne", "deux"]));
    l.ajouter(m("b", ["trois"]));
    await t.attendre();
    expect(t.echecs).toEqual([]);
    await t.fin();
    expect(t.echecs).toEqual([new Error("503 panne")]);
    // Ce qui se préparait encore s'arrête.
    expect(t.s.lire.mock.calls[0][2].aborted).toBe(true);
    expect(t.dits).toEqual(["un"]);
    expect(t.vus.at(-1)).toBeNull();
    expect(l.a("b")).toBe(false);
    l.ajouter(m("c", ["quatre"]));
    await t.attendre();
    expect(t.dits).toEqual(["un", "quatre"]);
  });
});

describe("lire sans qu'on le demande", () => {
  const msg = (id: string, authorKind: ChatMessage["authorKind"], authorId: string, channel = "fil") =>
    ({ id, authorKind, authorId, channel }) as ChatMessage;

  it("seulement les réponses à cette page, des agents réglés ainsi", () => {
    const messages = [
      msg("1", "agent", "a"),
      msg("2", "human", "moi"),
      msg("3", "agent", "a"),
      msg("4", "agent", "muet"),
      msg("5", "system", "a"),
      msg("6", "agent", "a", "prive"),
      msg("7", "human", "autre"),
      msg("8", "agent", "a"),
      msg("9", "human", "moi", "prive"),
      msg("10", "agent", "a", "prive"),
    ];
    expect(aSuivre(messages, "moi", (a) => a === "a").map((x) => x.id)).toEqual(["3", "10"]);
  });

  it("l'agent passe avant le projet", () => {
    expect(modeDe("auto", { speech: "off" })).toBe("off");
    expect(modeDe("auto", { speech: null })).toBe("auto");
    expect(modeDe("button", undefined)).toBe("button");
  });
});

describe("les voix au choix", () => {
  const voix = [{ id: "supertonic-3:F1", name: "Femme 1", source: "Supertonic 3", french: true }];
  const auto = { valeur: "auto", libelle: "automatique (la première en français)" };
  const f1 = { valeur: "supertonic-3:F1", libelle: "Femme 1, Supertonic 3" };
  it("celles du PC, et la choisie même disparue", () => {
    expect(choixDeVoix(voix, "auto")).toEqual([auto, f1]);
    expect(choixDeVoix(voix, "supertonic-3:F1")).toEqual([auto, f1]);
    expect(choixDeVoix([...voix, { ...voix[0], id: "autre" }], "supertonic-3:F1")).toHaveLength(3);
    expect(choixDeVoix(voix, "piper:x")).toEqual([auto, f1, { valeur: "piper:x", libelle: "piper:x (introuvable)" }]);
    expect(choixDeVoix([], "auto")).toEqual([auto]);
  });
});

describe("l'humain écrit", () => {
  afterEach(() => void (document.body.innerHTML = ""));
  it("dans un champ de texte, pas en cochant ou en choisissant", () => {
    document.body.innerHTML =
      '<textarea></textarea><input><input type="text"><input type="search"><div contenteditable="true"><b></b></div>' +
      '<input type="checkbox"><input type="range"><select></select><div contenteditable="false"></div>';
    const cibles = [...document.body.querySelectorAll("textarea, input, b, select, div")];
    expect(cibles.map(ecrit)).toEqual([true, true, true, true, true, true, false, false, false, false]);
    expect(ecrit(null)).toBe(false);
    expect(ecrit(window)).toBe(false);
  });
});
