import { afterEach, describe, expect, it } from "vitest";

import { traduirePage } from "./page-traduite";

const DITS: Record<string, string> = { Ajouter: "Add", Notes: "Remarks", Remarks: "FAUX", "Un texte long": "A long text", Nom: "Name" };
const texte = (t: string) => DITS[t] ?? t;
const tour = () => new Promise((ok) => setTimeout(ok));
let arreter = () => {};

/** Ajoute à la page comme l'analyseur : par morceaux. */
async function lire(...morceaux: string[]) {
  for (const m of morceaux) {
    document.body.append(document.createRange().createContextualFragment(m));
    await tour();
  }
}

afterEach(() => {
  arreter();
  document.body.replaceChildren();
});

describe("la page d'une carte dans une autre langue", () => {
  it("traduit ses textes et ses infobulles, pas ses champs ni son code", async () => {
    arreter = traduirePage(window, texte);
    await lire(
      `<label>\n  Nom <input placeholder="Nom" title="Ajouter" value="Nom"></label>`,
      `<b aria-label="Notes" data-x="Notes">Notes</b><p>Un\n   texte long</p><textarea>Nom</textarea><style>Nom</style>`,
    );
    expect(document.body.innerHTML).toBe(
      `<label>\n  Name <input placeholder="Name" title="Add" value="Nom"></label>` +
        `<b aria-label="Remarks" data-x="Notes">Remarks</b><p>A long text</p><textarea>Nom</textarea><style>Nom</style>`,
    );
  });

  it("s'arrête au code de la carte, dont les textes sont à lui", async () => {
    arreter = traduirePage(window, texte);
    await lire("<p>Nom</p><script type='x' data-code>Nom</script>");
    await lire("<p>Nom</p>");
    expect([...document.querySelectorAll("p")].map((p) => p.textContent)).toEqual(["Name", "Nom"]);
  });

  it("s'arrête aussi sur demande", async () => {
    traduirePage(window, texte)();
    await lire("<p>Nom</p>");
    expect(document.body.textContent).toBe("Nom");
  });
});
