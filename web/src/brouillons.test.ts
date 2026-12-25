import { createEffect, createRoot } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { brouillonsDe, champGarde, creerBrouillons } from "./brouillons";

const base = { texte: "avant", empreinte: "e1" };
const CLE = "binome.brouillon.p.";
const garde = (chemin: string) => JSON.parse(localStorage.getItem(CLE + chemin)!);

let fermer: (() => void)[] = [];
const neuf = (projet = "p") => {
  const b = creerBrouillons(projet);
  fermer.push(b.arreter);
  return b;
};

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
});
afterEach(() => {
  for (const f of fermer) f();
  fermer = [];
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("textes pas encore enregistrés", () => {
  it("garde le texte et ce dont il part, et le rend après un rechargement", () => {
    const b = neuf();
    b.ecrire("src/a.rs", "après", base);
    expect(b.lire("src/a.rs")).toEqual({ texte: "après", base });
    expect(b.lire("autre")).toBeUndefined();
    vi.advanceTimersByTime(300);
    expect(neuf().lire("src/a.rs")).toEqual({ texte: "après", base });
    // Un autre projet n'en sait rien.
    expect(neuf("q").liste()).toEqual([]);
  });

  it("écrit au calme, et tout de suite quand la page s'en va", () => {
    const b = neuf();
    b.ecrire("a", "1", base);
    b.ecrire("a", "12", base);
    expect(localStorage.length).toBe(0);
    vi.advanceTimersByTime(299);
    expect(localStorage.length).toBe(0);
    vi.advanceTimersByTime(1);
    expect(garde("a").texte).toBe("12");
    b.ecrire("a", "123", base);
    window.dispatchEvent(new Event("pagehide"));
    expect(garde("a").texte).toBe("123");
    b.ecrire("a", "1234", base);
    // Un téléphone peut tuer la page cachée sans prévenir.
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(garde("a").texte).toBe("1234");
  });

  it("n'écrit pas quand la page revient", () => {
    const b = neuf();
    b.ecrire("a", "1", base);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(localStorage.length).toBe(0);
  });

  it("oublie un texte enregistré, même pas encore écrit", () => {
    const b = neuf();
    b.ecrire("a", "1", base);
    b.effacer("a");
    vi.advanceTimersByTime(1000);
    expect(localStorage.length).toBe(0);
    b.ecrire("a", "1", base);
    vi.advanceTimersByTime(300);
    b.effacer("a");
    expect(localStorage.length).toBe(0);
    expect(b.lire("a")).toBeUndefined();
  });

  it("suit un fichier renommé, et ceux d'un dossier renommé", () => {
    const b = neuf();
    b.ecrire("src/a", "1", base);
    b.ecrire("src/b", "2", null);
    b.ecrire("srcs", "3", null);
    b.renommer("src/a", "z");
    b.renommer("src", "lib");
    expect(b.liste()).toEqual(["lib/b", "srcs", "z"]);
    expect(b.lire("z")).toEqual({ texte: "1", base });
    vi.advanceTimersByTime(300);
    expect(neuf().liste()).toEqual(["lib/b", "srcs", "z"]);
  });

  it("dit ce qui change à qui le regarde", () => {
    const b = neuf();
    const vus: (string | undefined)[] = [];
    createRoot((d) => {
      createEffect(() => vus.push(b.lire("a")?.texte));
      fermer.push(d);
    });
    b.ecrire("a", "1", base);
    b.effacer("a");
    expect(vus).toEqual([undefined, "1", undefined]);
  });

  it("un autre onglet du même navigateur écrit : le texte arrive ici", () => {
    const b = neuf();
    const dire = (key: string | null, newValue: string | null) => window.dispatchEvent(new StorageEvent("storage", { key, newValue }));
    dire(`${CLE}a`, JSON.stringify({ texte: "là-bas", base }));
    expect(b.lire("a")?.texte).toBe("là-bas");
    dire(`${CLE}a`, null);
    expect(b.lire("a")).toBeUndefined();
    dire("binome.brouillon.q.a", JSON.stringify({ texte: "x", base }));
    dire(null, null);
    dire(`${CLE}b`, "{");
    expect(b.liste()).toEqual([]);
  });

  it("mais pas par-dessus ce qui s'écrit ici", () => {
    const b = neuf();
    b.ecrire("a", "ici", base);
    window.dispatchEvent(new StorageEvent("storage", { key: `${CLE}a`, newValue: null }));
    expect(b.lire("a")?.texte).toBe("ici");
  });

  it("ignore ce qui est illisible", () => {
    localStorage.setItem(`${CLE}a`, "{");
    localStorage.setItem(`${CLE}b`, '{"texte":3}');
    localStorage.setItem(`${CLE}d`, "null");
    localStorage.setItem(`${CLE}c`, '{"texte":"bon","base":null}');
    expect(neuf().liste()).toEqual(["c"]);
  });

  it("stockage plein : le texte reste ici, et la page prévient avant de partir", () => {
    const b = neuf();
    const quitter = () => window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    const plein = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    expect(b.enDanger()).toBe(false);
    b.ecrire("a", "1", base);
    vi.advanceTimersByTime(300);
    expect(b.enDanger()).toBe(true);
    expect(b.lire("a")?.texte).toBe("1");
    expect(quitter()).toBe(false);
    // De la place revient : tout est à l'abri.
    plein.mockRestore();
    b.ecrire("b", "2", base);
    vi.advanceTimersByTime(300);
    expect([garde("a").texte, garde("b").texte, b.enDanger()]).toEqual(["1", "2", false]);
    expect(quitter()).toBe(true);
  });

  it("un texte enregistré n'est plus en danger", () => {
    const b = neuf();
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    b.ecrire("a", "1", base);
    vi.advanceTimersByTime(300);
    b.effacer("a");
    expect(b.enDanger()).toBe(false);
  });

  it("arrêté, il a tout écrit et n'écoute plus", () => {
    const b = neuf();
    b.ecrire("a", "1", base);
    b.arreter();
    expect(garde("a").texte).toBe("1");
    window.dispatchEvent(new StorageEvent("storage", { key: `${CLE}a`, newValue: null }));
    expect(b.lire("a")?.texte).toBe("1");
  });
});

it("les cartes d'un projet partagent leurs textes", () => {
  const b = brouillonsDe("partage");
  expect(brouillonsDe("partage")).toBe(b);
  expect(brouillonsDe("autre")).not.toBe(b);
  fermer.push(b.arreter, brouillonsDe("autre").arreter);
});

describe("un mot en cours", () => {
  it("se retrouve en revenant, et s'oublie une fois vide", () => {
    const [mot, ecrire] = champGarde("commit.p");
    expect(mot()).toBe("");
    ecrire("Corrige");
    expect(mot()).toBe("Corrige");
    expect(champGarde("commit.p")[0]()).toBe("Corrige");
    expect(champGarde("commit.q")[0]()).toBe("");
    ecrire("");
    expect(mot()).toBe("");
    expect(localStorage.length).toBe(0);
  });

  it("un stockage plein ne l'empêche pas de s'écrire", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    const [mot, ecrire] = champGarde("commit.p");
    ecrire("x");
    expect(mot()).toBe("x");
  });
});

describe("aux bords", () => {
  it("un seul des textes en danger s'enregistre : l'autre l'est toujours", () => {
    const b = neuf();
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    b.ecrire("a", "1", base);
    b.ecrire("b", "2", base);
    vi.advanceTimersByTime(300);
    b.effacer("a");
    expect(b.enDanger()).toBe(true);
    b.effacer("b");
    expect(b.enDanger()).toBe(false);
  });

  it("un autre onglet écrit n'importe quoi : le texte d'ici reste", () => {
    const b = neuf();
    b.ecrire("a", "1", base);
    vi.advanceTimersByTime(300);
    window.dispatchEvent(new StorageEvent("storage", { key: `${CLE}a`, newValue: "{" }));
    expect(b.lire("a")?.texte).toBe("1");
  });

  it("arrêté, il écrit aussitôt, puis ne réagit plus à la page", () => {
    const b = neuf();
    b.ecrire("a", "1", base);
    b.arreter();
    expect(garde("a").texte).toBe("1");
    b.ecrire("a", "2", base);
    window.dispatchEvent(new Event("pagehide"));
    window.dispatchEvent(new Event("beforeunload"));
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(garde("a").texte).toBe("1");
  });
});
