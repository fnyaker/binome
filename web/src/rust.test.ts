import { describe, expect, it } from "vitest";

import {
  type EtatRust,
  autresCrates,
  basculerCrate,
  crateDuManifeste,
  cratesDuManifeste,
  DEPART_PROGRAMME,
  DEPART_RUST,
  lieuRust,
  marqueRust,
  nomCrate,
  rechargeRust,
} from "./rust";

const etat = (phase: EtatRust["phase"], ancien = false, plus: Partial<EtatRust> = {}): EtatRust => ({ phase, ancien, ...plus });
const faute = { message: "types", ligne: 3, colonne: 5 };

describe("où en est un module", () => {
  it("se dit dans l'en-tête, sauf quand tout va bien", () => {
    expect(marqueRust(null)).toBeNull();
    expect(marqueRust(etat("prete"))).toBeNull();
    expect(marqueRust(etat("compile"))).toBe("Rust : compilation…");
    expect(marqueRust(etat("echec", true, { erreurs: [faute, faute] }))).toBe("Rust : 2 erreurs");
    expect(marqueRust(etat("echec", true, { erreurs: [faute] }))).toBe("Rust : 1 erreur");
    expect(marqueRust(etat("echec"))).toBe("Rust : 0 erreur");
    expect(marqueRust(etat("impossible"))).toBe("Rust : pas compilé");
  });

  it("une erreur dit son fichier et sa place", () => {
    expect(lieuRust(faute)).toBe("lib.rs, ligne 3, colonne 5");
    expect(lieuRust({ ...faute, colonne: null })).toBe("lib.rs, ligne 3");
    expect(lieuRust({ ...faute, ligne: null })).toBe("lib.rs");
  });

  it("la carte se recharge pour un module neuf, ou pour dire qu'il manque", () => {
    const neuf = etat("prete", false, { module: "b" });
    const vieux = etat("prete", false, { module: "a" });
    expect(rechargeRust(neuf, etat("compile"))).toBe(true);
    expect(rechargeRust(neuf, vieux)).toBe(true);
    expect(rechargeRust(neuf, { ...neuf })).toBe(false);
    expect(rechargeRust(etat("compile", true, { module: "a" }), etat("compile"))).toBe(false);
    // Elle garde son ancien module : seul l'en-tête change.
    expect(rechargeRust(etat("echec", true, { module: "a" }), vieux)).toBe(false);
    // Sans module, la page dit pourquoi il manque.
    expect(rechargeRust(etat("echec"), etat("compile"))).toBe(true);
    expect(rechargeRust(etat("echec"), etat("echec"))).toBe(false);
    expect(rechargeRust(etat("impossible", false, { raison: "x" }), etat("impossible", false, { raison: "y" }))).toBe(true);
    // Sa page ne s'est pas encore chargée : elle aura le bon module.
    expect(rechargeRust(neuf, null)).toBe(false);
  });
});

describe("les crates permises", () => {
  it("se cochent par leur nom, quelle que soit la version", () => {
    expect(nomCrate("serde@1+derive")).toBe("serde");
    expect(basculerCrate([], "glam@0.34")).toEqual(["glam@0.34"]);
    expect(basculerCrate(["a@1", "glam@0.30"], "glam@0.34")).toEqual(["a@1"]);
  });

  it("celles de l'humain restent à part", () => {
    const connues = [{ crate: "glam@0.34", role: "", licence: "" }];
    expect(autresCrates(["glam@0.30", "rand@0.9"], connues)).toEqual(["rand@0.9"]);
  });

  it("le manifeste les demande par leur nom", () => {
    expect(cratesDuManifeste('{"crates":["glam",3]}')).toEqual(["glam"]);
    for (const faux of ["", "{", "[]", "null", "3", '{"crates":"glam"}']) expect(cratesDuManifeste(faux)).toEqual([]);
    const avec = crateDuManifeste('{"lit":["a"]}', "glam")!;
    expect(JSON.parse(avec)).toEqual({ lit: ["a"], crates: ["glam"] });
    expect(avec).toContain('\n  "lit"');
    expect(crateDuManifeste(avec, "glam")).toBe('{\n  "lit": [\n    "a"\n  ]\n}');
    expect(JSON.parse(crateDuManifeste(avec, "regex")!).crates).toEqual(["glam", "regex"]);
    expect(JSON.parse(crateDuManifeste(crateDuManifeste(avec, "regex")!, "glam")!).crates).toEqual(["regex"]);
    expect(crateDuManifeste("", "glam")).toContain("glam");
    expect(crateDuManifeste("{", "glam")).toBeNull();
    for (const faux of ["[]", "null", "3", '"glam"']) expect(crateDuManifeste(faux, "glam")).toBeNull();
  });
});

it("les départs rendent et lisent par la crate binome", () => {
  expect(DEPART_RUST).toContain("binome::exporter!(calculer);");
  expect(DEPART_PROGRAMME).toContain("binome::rendre(");
  expect(DEPART_RUST).toContain("// Dans l'onglet JS : const module");
  expect(DEPART_PROGRAMME).toContain("// Ce que reçoit l'étape : entree, precedent,");
});
