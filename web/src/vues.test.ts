import { afterEach, describe, expect, it, vi } from "vitest";

import { garderLieu, garderVue, lieuGarde, vueGardee } from "./vues";

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

describe("la vue gardée", () => {
  it("se retrouve par projet et par canevas", () => {
    expect(vueGardee("p", "root")).toBeNull();
    garderVue("p", "root", { x: 1, y: 2, z: 0.5 });
    garderVue("p", "sous", { x: 3, y: 4, z: 1 });
    expect(vueGardee("p", "root")).toEqual({ x: 1, y: 2, z: 0.5 });
    expect(vueGardee("p", "sous")).toEqual({ x: 3, y: 4, z: 1 });
    expect(vueGardee("autre", "root")).toBeNull();
  });

  it("ignore une valeur abîmée", () => {
    for (const v of ["{", "3", '{"root":{"x":1,"y":2}}', '{"root":{"x":1,"y":2,"z":0}}', '{"root":{"x":"1","y":2,"z":1}}']) {
      localStorage.setItem("binome.vues.p", v);
      expect(vueGardee("p", "root")).toBeNull();
    }
  });

  it("se passe d'un stockage refusé", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    expect(() => garderVue("p", "root", { x: 0, y: 0, z: 1 })).not.toThrow();
    expect(vueGardee("p", "root")).toBeNull();
  });
});

describe("le lieu gardé", () => {
  it("se retrouve par projet, document fermé compris", () => {
    expect(lieuGarde("p")).toEqual({ canevas: null, doc: null });
    garderLieu("p", { canevas: "sous", doc: "d1" });
    expect(lieuGarde("p")).toEqual({ canevas: "sous", doc: "d1" });
    garderLieu("p", { canevas: "sous", doc: null });
    expect(lieuGarde("p")).toEqual({ canevas: "sous", doc: null });
    expect(lieuGarde("q")).toEqual({ canevas: null, doc: null });
  });

  it("ignore une valeur abîmée", () => {
    for (const v of ["{", "3", "null", '{"canevas":1,"doc":{}}']) {
      localStorage.setItem("binome.lieu.p", v);
      expect(lieuGarde("p")).toEqual({ canevas: null, doc: null });
    }
  });

  it("se passe d'un stockage refusé", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("plein");
    });
    expect(() => garderLieu("p", { canevas: "x", doc: null })).not.toThrow();
  });
});
