import { beforeEach, expect, it } from "vitest";

import { dernierProjet, lireArrivee } from "./arrivee";

const RIEN = { projet: null, ou: null, raccourci: null, partageRate: false };

it("une notification touchée mène à ce qui attend dans son projet", () => {
  expect(lireArrivee("")).toEqual(RIEN);
  expect(lireArrivee("?projet=p1")).toEqual({ ...RIEN, projet: "p1" });
  expect(lireArrivee("?projet=p1&voir=message%3Am1")).toEqual({ ...RIEN, projet: "p1", ou: { t: "message", id: "m1" } });
  expect(lireArrivee("?projet=p1&voir=apercu%3Aa%26b+c%3Ad")).toEqual({ ...RIEN, projet: "p1", ou: { t: "apercu", id: "a&b c:d" } });
  for (const t of ["message", "agent", "flux", "carte", "apercu", "code", "reglage"])
    expect(lireArrivee(`?projet=p1&voir=${t}:x`).ou).toEqual({ t, id: "x" });
});

it("une adresse abîmée ouvre le projet, sans plus", () => {
  for (const voir of ["message", "message:", ":m1", "ailleurs:x", "xmessage:m1:"])
    expect(lireArrivee(`?projet=p1&voir=${voir}`).ou, voir).toBeNull();
  expect(lireArrivee("?voir=message:m1")).toEqual(RIEN);
});

it("lit les raccourcis de l'icône et un partage raté", () => {
  expect(lireArrivee("?raccourci=dicter").raccourci).toBe("dicter");
  expect(lireArrivee("?raccourci=notifications").raccourci).toBe("notifications");
  expect(lireArrivee("?raccourci=autre").raccourci).toBeNull();
  expect(lireArrivee("?partage=rate").partageRate).toBe(true);
  expect(lireArrivee("?partage=1").partageRate).toBe(false);
});

beforeEach(() => localStorage.clear());

it("retrouve le dernier projet visité sur cet appareil", () => {
  expect(dernierProjet()).toBeNull();
  localStorage.setItem("autre.visite:z", JSON.stringify({ vu: 99 }));
  localStorage.setItem("binome.visite:casse", "{");
  expect(dernierProjet()).toBeNull();
  for (const [id, vu] of [["a", 1], ["b", 3], ["c", 2]]) localStorage.setItem(`binome.visite:${id}`, JSON.stringify({ vu }));
  expect(dernierProjet()).toBe("b");
});
