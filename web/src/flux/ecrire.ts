// Écrire un flux dans le document du projet : mêmes conteneurs que
// `binome_flux::doc`. Chaque geste ne touche qu'à ce qu'il change, pour que
// deux personnes (ou un agent) dessinent le même flux en même temps.

import { type LoroDoc, LoroMap } from "loro-crdt";

import { newId } from "../schema";
import { type Fiche, type Flux, type FluxJSON, type Noeud, type Params, type Sorte, renommerCitations, sansAgent } from "./modele";
import type { Point } from "../gestes";
import { tr } from "../langues/langue";

const table = (doc: LoroDoc) => doc.getMap("flux");

function sous(m: LoroMap, cle: string): LoroMap {
  const c = m.get(cle);
  return c instanceof LoroMap ? c : m.setContainer(cle, new LoroMap());
}

function flux(doc: LoroDoc, id: string): LoroMap {
  const f = table(doc).get(id);
  if (!(f instanceof LoroMap)) throw new Error(tr("Ce flux n'existe plus."));
  return f;
}

/** L'étape, si personne ne l'a retirée entre-temps. */
function etape(doc: LoroDoc, id: string, noeud: string): LoroMap | null {
  const n = sous(flux(doc, id), "noeuds").get(noeud);
  return n instanceof LoroMap ? n : null;
}

/** Un réglage lu dans l'état de la page porte une marque de Solid, que Loro refuse. */
const brut = (v: unknown) => JSON.parse(JSON.stringify(v)) as never;

function poserEtape(noeuds: LoroMap, n: Noeud) {
  const c = noeuds.setContainer(n.id, new LoroMap());
  c.set("sorte", n.sorte);
  c.set("nom", n.nom);
  c.set("x", Math.round(n.x));
  c.set("y", Math.round(n.y));
  const p = c.setContainer("params", new LoroMap());
  for (const [cle, v] of Object.entries(n.params)) p.set(cle, brut(v));
}

function poserLien(liens: LoroMap, de: string, sortie: string, vers: string) {
  const l = liens.setContainer(newId(), new LoroMap());
  l.set("de", de);
  l.set("sortie", sortie);
  l.set("vers", vers);
}

/** Range un flux neuf ; ses étapes reçoivent de nouveaux ids. Rend le sien. */
export function creerFlux(doc: LoroDoc, f: Flux): string {
  const id = newId();
  const m = table(doc).setContainer(id, new LoroMap());
  m.set("nom", f.nom);
  m.set("description", f.description);
  const noeuds = sous(m, "noeuds");
  const ids = new Map(f.noeuds.map((n) => [n.id, newId()]));
  for (const n of f.noeuds) poserEtape(noeuds, { ...n, id: ids.get(n.id)! });
  const liens = sous(m, "liens");
  for (const l of f.liens) poserLien(liens, ids.get(l.de)!, l.sortie, ids.get(l.vers)!);
  return id;
}

export const supprimerFlux = (doc: LoroDoc, id: string) => table(doc).delete(id);

export function reglerFlux(doc: LoroDoc, id: string, cle: "nom" | "description" | "actif", valeur: string | boolean) {
  flux(doc, id).set(cle, valeur);
}

export function ajouterEtape(
  doc: LoroDoc,
  id: string,
  e: { sorte: Sorte; nom: string; params: Params } & Point,
  /** La sortie d'une étape à laquelle la relier. */
  depuis?: { de: string; sortie: string },
): string {
  const f = flux(doc, id);
  const n = { ...e, id: newId() };
  poserEtape(sous(f, "noeuds"), n);
  if (depuis) poserLien(sous(f, "liens"), depuis.de, depuis.sortie, n.id);
  return n.id;
}

export function deplacerEtape(doc: LoroDoc, id: string, noeud: string, p: Point) {
  const n = etape(doc, id, noeud);
  n?.set("x", Math.round(p.x));
  n?.set("y", Math.round(p.y));
}

/** Retire une étape et ses liens. */
export function supprimerEtape(doc: LoroDoc, id: string, noeud: string) {
  const f = flux(doc, id);
  sous(f, "noeuds").delete(noeud);
  const liens = sous(f, "liens");
  for (const [cle, l] of Object.entries((f.toJSON() as FluxJSON).liens!)) if (l.de === noeud || l.vers === noeud) liens.delete(cle);
}

/** Règle un paramètre ; vide, il est retiré. */
export function reglerEtape(doc: LoroDoc, id: string, noeud: string, params: Params) {
  const n = etape(doc, id, noeud);
  if (!n) return;
  const m = sous(n, "params");
  for (const [cle, v] of Object.entries(params)) {
    if (v === undefined || v === null || v === "" || v === false) m.delete(cle);
    else m.set(cle, brut(v));
  }
}

/** Renomme une étape : ce qui la cite suit. */
/** Confie à `agent` les étapes qui n'en ont pas dans le projet. */
export function confierEtapes(doc: LoroDoc, f: Fiche, agents: string[], agent: string) {
  for (const n of sansAgent(f, agents)) reglerEtape(doc, f.id, n.id, { agent });
}

export function renommerEtape(doc: LoroDoc, id: string, noeud: string, nom: string) {
  const f = flux(doc, id);
  const n = etape(doc, id, noeud);
  if (!n) return;
  const vieux = n.get("nom") as string;
  n.set("nom", nom);
  // Sans nom, plus rien ne peut la citer : les citations attendent le suivant.
  if (!nom.trim() || !vieux) return;
  for (const [cle, autre] of Object.entries((f.toJSON() as FluxJSON).noeuds!)) {
    for (const [p, v] of Object.entries(autre.params ?? {})) {
      // Le code d'un script n'est pas un gabarit.
      const neuf = p === "code" ? v : renommerCitations(v, vieux, nom);
      if (JSON.stringify(neuf) !== JSON.stringify(v)) reglerEtape(doc, id, cle, { [p]: neuf });
    }
  }
}

/** Relie deux étapes, une seule fois. */
export function relier(doc: LoroDoc, id: string, de: string, sortie: string, vers: string) {
  const f = flux(doc, id);
  const deja = Object.values((f.toJSON() as FluxJSON).liens ?? {});
  if (deja.some((l) => l.de === de && l.sortie === sortie && l.vers === vers)) return;
  poserLien(sous(f, "liens"), de, sortie, vers);
}

export function delier(doc: LoroDoc, id: string, lien: string) {
  sous(flux(doc, id), "liens").delete(lien);
}

/** Range les étapes aux places que donne le moteur. */
export function ranger(doc: LoroDoc, id: string, places: Record<string, [number, number]>) {
  for (const [noeud, [x, y]] of Object.entries(places)) deplacerEtape(doc, id, noeud, { x, y });
}
