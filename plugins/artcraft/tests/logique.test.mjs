// La logique de la carte, sans page : `node --test plugins/artcraft/tests/`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { fauxBinome } from "./faux-binome.mjs";

const source = readFileSync(new URL("../commun/logique.js", import.meta.url), "utf8");
const charger = (binome) => new Function("binome", `${source}\nreturn Logique;`)(binome);
const Logique = charger(fauxBinome());
const octets = (t) => new TextEncoder().encode(t);
const texte = (o) => new TextDecoder().decode(o);

/** Un disque d'un seul fichier, et une session dessus. */
async function banc({ contenu = "un", chemin = "notes/a.docx" } = {}) {
  const b = { disque: octets(contenu), refus: null, ecrits: [], ranges: [], vues: [], pendant: null };
  b.session = Logique.creerSession({
    chemin,
    lire: async () => {
      if (!b.disque) throw new Error("Fichier introuvable.");
      return b.disque;
    },
    ecrire: async (o) => {
      await b.pendant?.();
      if (b.refus) throw new Error(b.refus);
      b.ecrits.push(texte(o));
      b.disque = o;
    },
    ranger: async (o) => {
      if (b.sansCalques) throw new Error(b.sansCalques);
      b.ranges.push(texte(o));
    },
    changer: (v) => b.vues.push(v),
    patience: 20,
  });
  b.session.ouvrir(b.disque);
  b.vue = () => b.session.vue();
  b.sauver = (t, plus = {}) => b.session.enregistrer({ name: "a.docx", saveAs: false, bytes: octets(t).buffer, ...plus });
  return b;
}

test("une taille se lit comme ailleurs dans Binome", () => {
  assert.equal(Logique.taille(12), "12 o");
  assert.equal(Logique.taille(1023), "1023 o");
  assert.equal(Logique.taille(1024), "1 Kio");
  assert.equal(Logique.taille(6797), "6,6 Kio");
  assert.equal(Logique.taille(1024 ** 2), "1 Mio");
  assert.equal(Logique.taille(3.2 * 1024 ** 2), "3,2 Mio");
});

test("en anglais, la carte parle anglais", () => {
  const en = JSON.parse(readFileSync(new URL("../commun/en.json", import.meta.url), "utf8"));
  const anglais = charger(fauxBinome(en, "en-GB"));
  assert.equal(anglais.taille(3.2 * 1024 ** 2), "3.2 MiB");
  const appli = { nom: "WordCraft", formats: ["docx"], exemple: "un document (.docx, .odt, .rtf)" };
  const { texte } = anglais.repos({ fichier: "", trouves: [], appli });
  assert.equal(texte, "Choose a document (.docx, .odt, .rtf) from the project, and this card will open it with WordCraft.");
});

test("le nom et l'extension d'un chemin", () => {
  assert.equal(Logique.nomDe("notes/été/a.docx"), "a.docx");
  assert.equal(Logique.nomDe("a.docx"), "a.docx");
  assert.equal(Logique.extension("a.b.DOCX"), "docx");
  assert.equal(Logique.extension("sansrien"), "");
  assert.equal(Logique.extension(".cache"), "");
});

test("au repos, la carte dit ce qui manque ou montre le fichier", () => {
  const appli = { nom: "WordCraft", formats: ["docx", "odt"], exemple: "un document Word" };
  const repos = (fichier, trouves = []) => Logique.repos({ fichier, trouves, appli });
  assert.equal(repos("").sorte, "choisir");
  assert.equal(repos("  ").sorte, "choisir");
  assert.match(repos("").texte, /un document Word/);
  assert.equal(repos(undefined).sorte, "choisir");
  const absent = repos("notes/a.docx");
  assert.equal(absent.sorte, "absent");
  assert.match(absent.texte, /« notes\/a\.docx » n'est pas dans le projet/);
  const pret = repos("notes/a.docx", [{ chemin: "notes/a.docx", taille: 6797 }]);
  assert.deepEqual(pret, { sorte: "pret", chemin: "notes/a.docx", nom: "a.docx", taille: "6,6 Kio", avis: "", rangee: false });
  assert.equal(repos("*.docx", [{ chemin: "b.docx", taille: 1 }]).chemin, "b.docx");
  const deux = repos("*.docx", [{ chemin: "b.docx", taille: 1 }, { chemin: "c.docx", taille: 1 }]);
  assert.equal(deux.sorte, "choisir");
  assert.match(deux.texte, /plusieurs fichiers/);
});

test("au repos, la carte prévient de ce qu'elle ne pourra pas enregistrer", () => {
  const appli = { nom: "WordCraft", formats: ["docx"], exemple: "" };
  const avis = (chemin, taille) => Logique.repos({ fichier: chemin, trouves: [{ chemin, taille }], appli }).avis;
  assert.match(avis("a.md", 1), /pas l'enregistrer en \.md/);
  assert.match(avis("a", 1), /pas l'enregistrer dans ce format/);
  assert.equal(avis("a.DOCX", Logique.MAX_ECRITURE), "");
  assert.match(avis("a.docx", Logique.MAX_ECRITURE + 1), /64 Mio/);
});

test("un enregistrement réécrit le fichier et l'état le dit", async () => {
  const b = await banc();
  assert.deepEqual(b.vue().statut, { texte: "À jour", ton: "calme" });
  b.session.modifie(true);
  assert.deepEqual(b.vue().statut, { texte: "Modifié, pas enregistré", ton: "attention" });
  let pendant;
  b.pendant = () => (pendant = b.vue());
  const fin = b.sauver("deux");
  // Le logiciel se croit enregistré avant que le fichier soit écrit.
  b.session.modifie(false);
  await fin;
  assert.deepEqual(pendant, { statut: { texte: "Enregistrement…", ton: "calme" }, avis: null });
  assert.deepEqual(b.ecrits, ["deux"]);
  assert.deepEqual(b.vue(), { statut: { texte: "Enregistré", ton: "calme" }, avis: null });
  assert.ok(b.vues.length >= 3);
});

test("une écriture qui dure attend sans doute l'accord de l'humain", async () => {
  const b = await banc();
  b.pendant = () => new Promise((ok) => setTimeout(ok, 60));
  await b.sauver("deux");
  assert.deepEqual(b.vues.map((v) => [v.statut.texte, v.statut.ton]), [
    ["Enregistrement…", "calme"],
    ["Attend ton accord dans Binome", "attention"],
    ["Enregistré", "calme"],
  ]);
  b.vues.length = 0;
  b.pendant = null;
  await b.sauver("trois");
  await new Promise((ok) => setTimeout(ok, 40));
  assert.deepEqual(b.vues.map((v) => v.statut.texte), ["Enregistrement…", "Enregistré"]);
});

test("modifié pendant l'écriture : reste à enregistrer", async () => {
  const b = await banc();
  b.pendant = () => b.session.modifie(true);
  await b.sauver("deux");
  assert.equal(b.vue().statut.texte, "Modifié, pas enregistré");
});

test("un refus d'écrire se dit, garde le travail et se réessaie", async () => {
  const b = await banc();
  b.refus = "Refusé par l'humain.";
  b.session.modifie(false);
  await b.sauver("deux");
  assert.equal(b.vue().statut.texte, "Pas enregistré");
  assert.equal(b.vue().statut.ton, "danger");
  assert.match(b.vue().avis.texte, /Refusé par l'humain/);
  assert.deepEqual(b.vue().avis.actions.map((a) => a.id), ["reessayer"]);
  assert.equal(b.session.aPerdre(), true);
  b.refus = null;
  await b.session.agir("reessayer");
  assert.deepEqual(b.ecrits, ["deux"]);
  assert.equal(b.vue().avis, null);
  assert.equal(b.session.aPerdre(), false);
});

test("trop gros pour Binome : dit sans essayer", async () => {
  const b = await banc();
  await b.session.enregistrer({ name: "a.docx", bytes: new ArrayBuffer(Logique.MAX_ECRITURE + 1) });
  assert.deepEqual(b.ecrits, []);
  assert.match(b.vue().avis.texte, /64 Mio/);
  await b.session.enregistrer({ name: "a.docx", bytes: new ArrayBuffer(Logique.MAX_ECRITURE) });
  assert.equal(b.ecrits.length, 1);
});

test("son propre enregistrement n'est pas un changement du disque", async () => {
  const b = await banc();
  await b.sauver("deux");
  await b.session.disque();
  assert.equal(b.vue().avis, null);
});

test("changé sur le disque : la carte prévient et laisse choisir", async () => {
  const b = await banc();
  b.disque = octets("ailleurs");
  await b.session.disque();
  let { avis } = b.vue();
  assert.match(avis.texte, /« a\.docx » a changé sur le disque\.$/);
  assert.deepEqual(avis.actions.map((a) => a.id), ["recharger", "garder"]);
  b.session.modifie(true);
  assert.match(b.vue().avis.texte, /Recharger perd ce que tu n'as pas enregistré/);
  await b.session.agir("garder");
  assert.equal(b.vue().avis, null);
  assert.deepEqual(b.ecrits, [], "garder n'écrit rien");
  // L'humain a choisi : l'enregistrement suivant n'avertit plus.
  await b.sauver("la mienne");
  assert.deepEqual(b.ecrits, ["la mienne"]);
  assert.equal(b.vue().avis, null);
});

test("garder sa version, même sans rien avoir changé, reste à enregistrer", async () => {
  const b = await banc();
  b.disque = octets("ailleurs");
  await b.session.disque();
  await b.session.agir("garder");
  assert.equal(b.vue().statut.texte, "Modifié, pas enregistré");
  assert.equal(b.session.aPerdre(), true);
});

test("le fichier revient à ce que la carte connaît : plus rien à dire", async () => {
  const b = await banc();
  b.disque = octets("ailleurs");
  await b.session.disque();
  b.disque = octets("un");
  await b.session.disque();
  assert.equal(b.vue().avis, null);
});

test("enregistrer par-dessus un changement l'emporte, et le dit", async () => {
  const b = await banc();
  b.disque = octets("ailleurs");
  // L'annonce du changement n'est pas encore arrivée.
  await b.sauver("la mienne");
  assert.equal(texte(b.disque), "la mienne");
  assert.match(b.vue().avis.texte, /avait changé.*a remplacé/);
  await b.session.agir("compris");
  assert.equal(b.vue().avis, null);
});

test("effacé du disque : dit, et l'enregistrement le remet", async () => {
  const b = await banc();
  b.disque = null;
  await b.session.disque();
  assert.match(b.vue().avis.texte, /n'est plus sur le disque/);
  assert.deepEqual(b.vue().avis.actions.map((a) => a.id), ["enregistrer"]);
  assert.equal(b.session.aPerdre(), true);
  await b.sauver("deux");
  assert.equal(b.vue().avis, null);
  assert.equal(texte(b.disque), "deux");
});

test("effacé puis remis tel quel (un autre logiciel l'a réécrit) : rien à dire", async () => {
  const b = await banc();
  b.disque = null;
  await b.session.disque();
  assert.equal(b.vue().statut.texte, "Modifié, pas enregistré");
  b.disque = octets("un");
  await b.session.disque();
  assert.deepEqual(b.vue(), { statut: { texte: "À jour", ton: "calme" }, avis: null });
  assert.equal(b.session.aPerdre(), false);
});

test("une copie (PDF, CSV) n'est pas écrite, et ne touche pas au fichier", async () => {
  const b = await banc();
  for (const d of [{ name: "a.pdf" }, { name: "a.docx", export: true }]) {
    await b.sauver("copie", d);
    assert.deepEqual(b.ecrits, []);
    assert.match(b.vue().avis.texte, /Exporter.*pas encore possible.*rien n'a été écrit/);
    assert.deepEqual(b.vue().avis.actions.map((a) => a.id), ["compris"]);
    assert.equal(b.vue().statut.texte, "À jour");
  }
});

test("enregistrer sous : dit que non, propose le fichier ouvert", async () => {
  const b = await banc();
  b.session.modifie(true);
  await b.sauver("sous", { name: "b.docx", saveAs: true });
  // Le logiciel se croit enregistré sous ce nom : ce n'est pas le cas.
  b.session.modifie(false);
  assert.deepEqual(b.ecrits, []);
  assert.equal(b.vue().statut.texte, "Modifié, pas enregistré");
  assert.match(b.vue().avis.texte, /« b\.docx ».*pas encore possible/);
  assert.deepEqual(b.vue().avis.actions, [
    { id: "ici", texte: "Enregistrer dans « a.docx »" },
    { id: "compris", texte: "Compris" },
  ]);
  await b.session.agir("ici");
  assert.deepEqual(b.ecrits, ["sous"]);
  assert.equal(b.vue().statut.texte, "Enregistré");
  // Le logiciel garde ce nom : ses enregistrements suivants vont au même fichier.
  await b.sauver("encore", { name: "b.docx" });
  assert.deepEqual(b.ecrits, ["sous", "encore"]);
});

test("après un « enregistrer sous » refusé, Ctrl+S ne se perd pas en silence", async () => {
  const b = await banc();
  await b.sauver("sous", { name: "b.docx", saveAs: true });
  await b.session.agir("compris");
  assert.equal(b.vue().avis, null);
  await b.sauver("encore", { name: "b.docx" });
  assert.deepEqual(b.ecrits, []);
  assert.equal(b.vue().avis.actions[0].id, "ici");
  assert.equal(b.session.aPerdre(), true);
});

test("enregistrer sous un autre format ne propose pas d'écraser le fichier", async () => {
  const b = await banc();
  await b.sauver("odt", { name: "a.odt", saveAs: true });
  assert.deepEqual(b.vue().avis.actions.map((a) => a.id), ["compris"]);
  assert.equal(b.session.aPerdre(), true);
});

test("enregistrer sous le même nom écrit le fichier", async () => {
  const b = await banc();
  await b.sauver("deux", { name: "A.docx", saveAs: true });
  assert.deepEqual(b.ecrits, []);
  await b.sauver("deux", { saveAs: true });
  assert.deepEqual(b.ecrits, ["deux"]);
});

test("les enregistrements passent l'un après l'autre", async () => {
  const b = await banc();
  let lacher;
  b.pendant = () => new Promise((ok) => (lacher = ok));
  const un = b.sauver("premier");
  const deux = b.sauver("second");
  await new Promise((ok) => setTimeout(ok, 5));
  b.pendant = null;
  lacher();
  await Promise.all([un, deux]);
  assert.deepEqual(b.ecrits, ["premier", "second"]);
  assert.equal(b.vue().avis, null);
});

test("fermer demande d'abord s'il reste du travail", async () => {
  const b = await banc();
  assert.equal(b.session.fermer(), true);
  b.session.modifie(true);
  assert.equal(b.session.fermer(), false);
  assert.deepEqual(b.vue().avis.actions.map((a) => a.id), ["quitter", "rester"]);
  await b.session.agir("rester");
  assert.equal(b.vue().avis, null);
});

test("un seul octet, ou une autre longueur, suffit à dire que le fichier a changé", async () => {
  for (const autre of ["deux mots", "deux mois!", "deux", "Deux mois"]) {
    const b = await banc({ contenu: "deux mois" });
    b.disque = octets(autre);
    await b.session.disque();
    assert.ok(b.vue().avis, autre);
  }
});

test("un nom bordé d'espaces est celui que le logiciel rend sans elles", async () => {
  const b = await banc({ chemin: "notes/ a.docx" });
  await b.sauver("deux");
  assert.deepEqual(b.ecrits, ["deux"]);
});

test("chaque bouton a son nom", async () => {
  const noms = (b) => b.vue().avis.actions.map((a) => a.texte);
  const b = await banc();
  b.session.modifie(true);
  b.session.fermer();
  assert.match(b.vue().avis.texte, /Fermer maintenant perd/);
  assert.deepEqual(noms(b), ["Fermer quand même", "Rester"]);
  await b.session.agir("rester");
  b.disque = octets("ailleurs");
  await b.session.disque();
  assert.deepEqual(noms(b), ["Recharger", "Garder ma version"]);
  b.disque = null;
  await b.session.disque();
  assert.deepEqual(noms(b), ["Enregistrer"]);
  b.refus = "Non.";
  await b.sauver("deux");
  assert.deepEqual(noms(b), ["Réessayer"]);
  const c = await banc();
  c.disque = octets("ailleurs");
  await c.sauver("deux");
  assert.deepEqual(noms(c), ["Compris"]);
});

test("tout ce qui change la vue prévient la carte", async () => {
  const b = await banc();
  const vu = async (f) => {
    b.vues.length = 0;
    await f();
    assert.ok(b.vues.length > 0, String(f));
    assert.deepEqual(b.vues.at(-1), b.vue());
  };
  await vu(() => b.sauver("x", { name: "a.pdf" }));
  await vu(() => b.session.agir("compris"));
  await vu(() => ((b.disque = octets("ailleurs")), b.session.disque()));
  await vu(() => b.session.fermer());
});

test("la progression ne dépasse jamais 100 et tait un poids inconnu", () => {
  assert.equal(Logique.pourcent(0, 100), 0);
  assert.equal(Logique.pourcent(33.9, 100), 33);
  assert.equal(Logique.pourcent(200, 100), 100);
  assert.equal(Logique.pourcent(5, 0), null);
});

test("les calques d'une image se rangent avant elle, et avec elle", async () => {
  const b = await banc({ chemin: "a.docx" });
  await b.sauver("deux", { calques: octets("c2") });
  assert.deepEqual([b.ecrits, b.ranges], [["deux"], ["c2"]]);
  await b.sauver("trois");
  assert.deepEqual(b.ranges, ["c2"]);
  b.sansCalques = "refusé.";
  await b.sauver("quatre", { calques: octets("c4") });
  assert.deepEqual(b.ecrits, ["deux", "trois"]);
  assert.match(b.vue().avis.texte, /refusé/);
  b.sansCalques = null;
  await b.session.agir("reessayer");
  assert.deepEqual([b.ecrits.at(-1), b.ranges.at(-1)], ["quatre", "c4"]);
  await b.sauver("cinq", { calques: new Uint8Array(Logique.MAX_ECRITURE + 1) });
  assert.match(b.vue().avis.texte, /ses calques font 64 Mio/);
  assert.equal(b.ecrits.at(-1), "quatre");
});

test("un enregistrement qui n'est pas venu se dit, et se redemande au logiciel", async () => {
  const b = await banc();
  b.session.manque("rien rendu.");
  assert.equal(b.vue().statut.texte, "Pas enregistré");
  assert.deepEqual(b.vue().avis.actions, [{ id: "enregistrer", texte: "Réessayer" }]);
  await b.sauver("deux");
  assert.equal(b.vue().statut.texte, "Enregistré");
});

test("au repos, des calques rangés à côté se disent", () => {
  const appli = { nom: "P", formats: ["png"], exemple: "une image" };
  const trouves = [{ chemin: "a.png", taille: 1 }];
  assert.equal(Logique.repos({ fichier: "a.png", trouves, appli }).rangee, false);
  const r = Logique.repos({ fichier: "a.png", trouves, appli, rangee: true });
  assert.equal(r.rangee, true);
  assert.match(r.avis, /calques.*les remplace/);
});
