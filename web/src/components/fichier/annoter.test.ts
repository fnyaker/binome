import { LoroDoc, LoroMap } from "loro-crdt";
import { createRoot } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { afterEach, describe, expect, it, vi } from "vitest";

import { imagesApi } from "../../api";
import { liaisonDe } from "../../liaisonCode";
import * as S from "../../schema";
import type { ProjectSync } from "../../sync";
import { creerAnnoter } from "./annoter";

const image = new Blob(["png"], { type: "image/png" });

function monter(vue: Parameters<ReturnType<typeof creerAnnoter>["poserVue"]>[0] | null = null) {
  const doc = new LoroDoc();
  const racine = doc.getMap("canvases").setContainer(S.ROOT_CANVAS, new LoroMap());
  racine.set("name", "x");
  const id = S.createNote(doc, S.ROOT_CANVAS, 0, 0);
  const [state, poser] = createStore<S.ProjectJSON>(doc.toJSON() as S.ProjectJSON);
  const ecrire = (cle: string, v: unknown) => {
    S.ecrireEtatCarte(doc, id, cle, v);
    doc.commit();
    poser(reconcile(doc.toJSON() as S.ProjectJSON));
  };
  const say = vi.fn((..._a: unknown[]) => true);
  const messages: (string | undefined)[] = [];
  const edit = (f: (d: LoroDoc) => void, message?: string) => {
    messages.push(message);
    f(doc);
    doc.commit();
    poser(reconcile(doc.toJSON() as S.ProjectJSON));
  };
  const sync = { projectId: "p", state, edit, say, actor: { name: "Alice" } } as unknown as ProjectSync;
  const dire = vi.fn();
  const aller = vi.fn();
  return createRoot((fin) => {
    const a = creerAnnoter({ sync, id, chemin: "d/r.pdf", agents: () => [{ id: "g", name: "Bob" }], dire, aller });
    const retirer = vue && a.poserVue(vue);
    return { a, sync, say, dire, aller, ecrire, retirer, messages, fin };
  });
}

afterEach(() => vi.restoreAllMocks());

describe("annoter", () => {
  it("garde le texte de la zone, avec son auteur et sa date", async () => {
    const m = monter({ etendue: () => ({}), extrait: async (ou) => ` page ${ou.page} ` });
    await m.a.commencer({ page: 3, zone: [0, 0, 1, 1] });
    expect(m.a.ouvert()).toBe(true);
    expect(m.a.brouillon()).toEqual({ ou: { page: 3, zone: [0, 0, 1, 1] }, extrait: "page 3" });
    await m.a.garder("à revoir");
    expect(m.a.brouillon()).toBeNull();
    const [x] = m.a.liste();
    expect(x).toMatchObject({ chemin: "d/r.pdf", auteur: "Alice", texte: "à revoir", extrait: "page 3", etat: "ouverte", reponses: [] });
    expect(x.id).toMatch(/^[0-9a-f]{8}$/);
    expect(Date.now() - Date.parse(x.quand)).toBeLessThan(5000);
    expect(m.a.choisie()).toBe(x.id);
    m.fin();
  });

  it("prend l'extrait donné sans relire, et survit à un texte illisible", async () => {
    const extrait = vi.fn(async () => Promise.reject(new Error("abîmé")));
    const m = monter({ etendue: () => ({}), extrait });
    await m.a.commencer({ lignes: [1, 2] }, "deux\nlignes\n");
    expect(m.a.brouillon()!.extrait).toBe("deux\nlignes");
    expect(extrait).not.toHaveBeenCalled();
    await m.a.commencer({ page: 1 });
    expect(m.a.brouillon()!.extrait).toBe("");
    m.a.abandonner();
    expect(m.a.brouillon()).toBeNull();
    expect(m.a.liste()).toEqual([]);
    m.fin();
  });

  it("modifie et résout sans perdre une réponse arrivée entre-temps", async () => {
    const m = monter();
    await m.a.commencer({ page: 1 }, "x");
    await m.a.garder("un");
    const { id, ...v } = JSON.parse(JSON.stringify(m.a.liste()[0]));
    m.ecrire(`annotation:${id}`, { ...v, reponses: [{ auteur: "Bob", quand: v.quand, texte: "fait" }] });
    m.a.modifier(id, "deux");
    m.a.resoudre(id, true);
    expect(m.a.liste()[0]).toMatchObject({ texte: "deux", etat: "resolue", reponses: [{ texte: "fait" }] });
    m.a.resoudre(id, false);
    expect(m.a.liste()[0].etat).toBe("ouverte");
    m.a.modifier("inconnue", "rien");
    expect(m.a.liste()).toHaveLength(1);
    m.fin();
  });

  it("efface, et l'annulation la remet telle quelle", async () => {
    const m = monter();
    await m.a.commencer({ page: 1 }, "x");
    await m.a.garder("un");
    const [x] = m.a.liste();
    const avant = JSON.parse(JSON.stringify(x));
    m.a.effacer(x);
    expect(m.a.liste()).toEqual([]);
    m.dire.mock.calls[0][1].agir();
    expect(m.a.liste()).toEqual([avant]);
    m.fin();
  });

  it("l'envoie à un agent avec son extrait et son image", async () => {
    const m = monter({ etendue: () => ({}), image: async () => image });
    const ajouter = vi.spyOn(imagesApi, "ajouter").mockResolvedValue({ id: "i1" } as never);
    await m.a.commencer({ page: 3 }, "le texte");
    await m.a.garder("à revoir");
    const [x] = m.a.liste();
    await m.a.envoyer(x, { id: "g", name: "Bob" });
    expect(ajouter.mock.calls[0][2]).toBe("r.pdf p.3.png");
    const [mot, , contexte, images] = m.say.mock.calls[0] as [string, string, { title: string; text: string }[], unknown[]];
    expect(mot).toBe("@Bob à revoir");
    expect(contexte[0].title).toBe("d/r.pdf p.3");
    expect(contexte[0].text).toContain(x.id);
    expect(images).toEqual([{ id: "i1" }]);
    expect(m.dire).toHaveBeenCalledWith("Envoyé à Bob, dans le fil.");

    m.say.mockReturnValue(false);
    await expect(m.a.envoyer(x, { id: "g", name: "Bob" })).rejects.toThrow("Pas envoyé");
    expect(m.dire).toHaveBeenCalledTimes(1);
    m.fin();
  });

  it("cite un endroit dans le fil, avec ou sans image", async () => {
    const m = monter({ etendue: () => ({}), image: async (ou) => (ou.page ? image : null) });
    const citer = vi.fn();
    liaisonDe(m.sync).brancher({ citer } as never);
    await m.a.citer({ page: 2 }, "le texte");
    await m.a.citer({ instant: 84 }, "");
    expect(citer.mock.calls[0][0]).toMatchObject({ kind: "code", title: "d/r.pdf p.2", text: "le texte" });
    expect(citer.mock.calls[0][1][0].name).toBe("r.pdf p.2.png");
    expect(citer.mock.calls[1]).toMatchObject([{ title: "d/r.pdf 1:24", text: "1:24 de r.pdf" }, []]);
    m.fin();
  });

  it("choisir mène à l'endroit ; un appui sur la zone y est déjà", async () => {
    const m = monter();
    await m.a.commencer({ page: 4 }, "x");
    await m.a.garder("un");
    m.a.setOuvert(false);
    m.a.choisir(m.a.liste()[0], false);
    expect(m.a.ouvert()).toBe(true);
    expect(m.aller).not.toHaveBeenCalled();
    m.a.choisir(m.a.liste()[0]);
    expect(m.aller).toHaveBeenCalledWith({ page: 4 });
    m.fin();
  });

  it("une vue partie ne retire pas celle qui l'a remplacée", () => {
    const m = monter({ etendue: () => ({ pages: 1 }) });
    const retirer = m.a.poserVue({ etendue: () => ({ pages: 2 }) });
    m.retirer!();
    expect(m.a.vue()!.etendue()).toEqual({ pages: 2 });
    retirer();
    expect(m.a.vue()).toBeNull();
    m.fin();
  });

  it("au départ, rien n'est ouvert ni en train de se tracer", () => {
    const m = monter();
    expect([m.a.ouvert(), m.a.trace(), m.a.choisie()]).toEqual([false, false, null]);
    m.fin();
  });

  it("désigner un endroit finit le tracé et lâche l'annotation choisie", async () => {
    const m = monter({ etendue: () => ({}) });
    await m.a.commencer({ page: 1 }, "x");
    await m.a.garder("un");
    m.a.commencer({ page: 9 }, "y");
    expect(m.a.choisie()).toBeNull();
    m.a.choisir(m.a.liste()[0], false);
    expect(m.a.choisie()).toBe(m.a.liste()[0].id);
    m.a.setTrace(true);
    // Une vue qui ne sait pas lire : l'extrait reste vide.
    await m.a.commencer({ zone: [0, 0, 1, 1] });
    expect(m.a.trace()).toBe(false);
    expect(m.a.brouillon()!.extrait).toBe("");
    m.fin();
  });

  it("sans vue, on annote quand même, et on envoie sans image", async () => {
    const m = monter();
    await m.a.commencer({ page: 1 });
    expect(m.a.brouillon()!.extrait).toBe("");
    await m.a.garder("un");
    const ajouter = vi.spyOn(imagesApi, "ajouter");
    await m.a.envoyer(m.a.liste()[0], { id: "g", name: "Bob" });
    expect(ajouter).not.toHaveBeenCalled();
    expect(m.say.mock.calls[0][3]).toEqual([]);
    m.fin();
  });

  it("une vue sans image n'en donne pas", async () => {
    const m = monter({ etendue: () => ({}) });
    const citer = vi.fn();
    liaisonDe(m.sync).brancher({ citer } as never);
    await m.a.citer({ page: 2 }, "x");
    expect(citer.mock.calls[0][1]).toEqual([]);
    m.fin();
  });

  it("l'extrait lu trop tard ne revient pas sur un brouillon abandonné", async () => {
    let lire = (_: string) => {};
    const m = monter({ etendue: () => ({}), extrait: () => new Promise((ok) => (lire = ok)) });
    const fini = m.a.commencer({ page: 1 });
    expect(m.a.brouillon()!.extrait).toBe("");
    m.a.abandonner();
    lire("trop tard");
    await fini;
    expect(m.a.brouillon()).toBeNull();
    m.fin();
  });

  it("garder relit le passage s'il n'est pas encore là", async () => {
    const m = monter({ etendue: () => ({}), extrait: async () => "relu" });
    await m.a.commencer({ page: 1 }, "");
    await m.a.garder("un");
    expect(m.a.liste()[0].extrait).toBe("relu");
    m.fin();
  });

  it("chaque geste a son nom dans l'historique", async () => {
    const m = monter();
    await m.a.commencer({ page: 1 }, "x");
    await m.a.garder("un");
    const [x] = m.a.liste();
    m.a.modifier(x.id, "deux");
    m.a.resoudre(x.id, true);
    m.a.resoudre(x.id, false);
    m.a.effacer(m.a.liste()[0]);
    const [texte, geste] = m.dire.mock.calls[0];
    expect([texte, geste.libelle]).toEqual(["Annotation effacée.", "Annuler"]);
    geste.agir();
    expect(m.messages).toEqual([
      "annotation posée",
      "annotation modifiée",
      "annotation résolue",
      "annotation rouverte",
      "annotation effacée",
      "annotation remise",
    ]);
    m.fin();
  });

  it("l'image jointe est celle de la zone, et la citation la nomme", async () => {
    const m = monter({ etendue: () => ({}), image: async () => image });
    const citer = vi.fn();
    liaisonDe(m.sync).brancher({ citer } as never);
    await m.a.citer({ page: 2, zone: [0, 0, 1, 1] }, "");
    await m.a.citer({ page: 2 }, "");
    const [{ id, text }, [f]] = citer.mock.calls[0];
    expect(text).toBe("p.2 de r.pdf, sur l'image jointe");
    expect(id).toBe("d/r.pdf p.2 0,0,1,1");
    expect(citer.mock.calls[1][0].id).toBe("d/r.pdf p.2 ");
    expect([f.size, f.type]).toEqual([3, "image/png"]);
    m.fin();
  });
});
