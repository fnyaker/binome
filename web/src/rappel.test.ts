import { describe, expect, it } from "vitest";

import type { ChatMessage } from "./chat";
import { mesMessages, rappeler } from "./rappel";

const m = (authorId: string, text: string) => ({ authorId, text }) as ChatMessage;

describe("mes messages", () => {
  it("les miens, du plus récent au plus ancien, sans vide ni répétition", () => {
    const l = [m("moi", "a"), m("moi", "b"), m("agent", "x"), m("moi", "b"), m("moi", " "), m("moi", "c")];
    expect(mesMessages(l, "moi")).toEqual(["c", "b", "a"]);
    expect(mesMessages(l, "autre")).toEqual([]);
  });
});

describe("rappeler", () => {
  const l = ["dernier", "avant", "premier"];
  it("champ vide : remonte, s'arrête au plus ancien", () => {
    expect(rappeler(l, "", null, "ArrowUp")).toEqual({ texte: "dernier", rang: 0 });
    expect(rappeler(l, "dernier", 0, "ArrowUp")).toEqual({ texte: "avant", rang: 1 });
    expect(rappeler(l, "premier", 2, "ArrowUp")).toBeNull();
    expect(rappeler([], "", null, "ArrowUp")).toBeNull();
  });
  it("redescend, et finit par un champ vide", () => {
    expect(rappeler(l, "avant", 1, "ArrowDown")).toEqual({ texte: "dernier", rang: 0 });
    expect(rappeler(l, "dernier", 0, "ArrowDown")).toEqual({ texte: "", rang: null });
    expect(rappeler(l, "", null, "ArrowDown")).toBeNull();
  });
  it("un texte commencé ou retouché ne se remplace jamais", () => {
    expect(rappeler(l, "bonjour", null, "ArrowUp")).toBeNull();
    // Même s'il est par hasard celui d'un ancien message.
    expect(rappeler(l, "avant", null, "ArrowUp")).toBeNull();
    expect(rappeler(l, "dernier !", 0, "ArrowUp")).toBeNull();
    expect(rappeler(l, "dernier !", 0, "ArrowDown")).toBeNull();
  });
  it("un champ vidé à la main repart du dernier message", () => {
    expect(rappeler(l, "", 1, "ArrowUp")).toEqual({ texte: "dernier", rang: 0 });
    expect(rappeler(l, "", 1, "ArrowDown")).toBeNull();
  });
});
