// Le module Rust d'une carte, côté page (docs/rust.md § 3) : le charge, appelle
// ses fonctions et répond à ce qu'il demande. Le contrat est celui de la crate
// `binome` (crates/binome-carte) : chacun écrit dans une place du module, des
// textes en JSON, ou des nombres tels quels.

import { texte } from "./textes-pont";

/** Les fonctions rendues par `binome::exporter!`. */
export type ModuleRust = Record<string, (argument?: unknown) => any>;

/** Ce que le moteur donne à la page : le module, ou pourquoi il manque. */
export interface RustDeLaPage {
  /** En base64. */
  module?: string;
  raison?: string;
  /** Il se compile : la carte se rechargera. */
  attente?: boolean;
}

/** Ce que le module demande à la page : le pont `binome`, en plus étroit. */
export interface HoteRust {
  journal(message: string): void;
  etat: { lire(cle: string): unknown; ecrire(cle: string, valeur: unknown): Promise<unknown> };
  parametres: { lire(nom: string): unknown };
  emettre(sujet: string, donnees: unknown): Promise<unknown>;
  ecouter(sujet: string, f: (donnees: unknown, evenement: unknown) => void): Promise<unknown>;
  fichiers: { lire(chemin: string): Promise<unknown>; ecrire(chemin: string, contenu: string): Promise<unknown> };
}

/** Ce que tout module exporte. */
interface Exports {
  memory: WebAssembly.Memory;
  binome_place(n: number): number;
  binome_adresse(): number;
  binome_longueur(): number;
  binome_appeler(nom: number): number;
  binome_noms(): void;
}

type Demander = (d: number, a: number, la: number, b: number, lb: number) => number;
export type Instancier = (octets: Uint8Array<ArrayBuffer>, demander: Demander) => Promise<Exports>;

const instancier: Instancier = async (octets, demander) =>
  (await WebAssembly.instantiate(octets, { binome: { demander } })).instance.exports as unknown as Exports;

/** Les réponses d'une fonction : sa sorte, et comment la lire. */
const LECTURES: Record<number, (octets: ArrayBuffer) => unknown> = {
  0: (o) => JSON.parse(new TextDecoder().decode(o)),
  1: (o) => new Float64Array(o),
  2: (o) => new Float32Array(o),
  3: (o) => new Uint8Array(o),
};
const ILLISIBLE = 5;

export async function chargerModule(octets: Uint8Array<ArrayBuffer>, hote: HoteRust, lancer = instancier): Promise<ModuleRust> {
  const versTexte = new TextDecoder();
  const versOctets = new TextEncoder();
  let panique: string | undefined;
  /** Une panique laisse le module dans un état inconnu : il ne sert plus. */
  let arrete: string | undefined;
  const lu = (a: number, n: number) => versTexte.decode(new Uint8Array(m.memory.buffer, a, n));
  const poser = (contenu: string): number => {
    const o = versOctets.encode(contenu);
    const place = m.binome_place(o.length);
    // La mémoire a pu grandir en faisant de la place : on la relit après.
    new Uint8Array(m.memory.buffer, place, o.length).set(o);
    return o.length;
  };
  /** Une valeur pour le module ; 0 : il n'y en a pas. */
  const repondre = (v: unknown) => (v === undefined ? 0 : poser(JSON.stringify(v)));
  const rappeler = (fonction: string, argument: unknown) => module[fonction](argument);
  const suivre = (p: Promise<unknown>, chemin: string, fonction: string, reussi: (v: unknown) => object) =>
    void p.then(
      (v) => rappeler(fonction, { chemin, ...reussi(v) }),
      (e: unknown) => rappeler(fonction, { chemin, erreur: (e as Error).message }),
    );
  const demandes: ((a: string, b: string) => number | void)[] = [
    (message) => hote.journal(message),
    (message, lieu) => {
      panique = `${message} (${lieu})`;
    },
    (cle) => repondre(hote.etat.lire(cle)),
    (cle, valeur) => void hote.etat.ecrire(cle, JSON.parse(valeur)),
    (nom) => repondre(hote.parametres.lire(nom)),
    (sujet, donnees) => void hote.emettre(sujet, JSON.parse(donnees)),
    (sujet, fonction) => void hote.ecouter(sujet, (_, evenement) => rappeler(fonction, evenement)),
    (chemin, fonction) =>
      suivre(hote.fichiers.lire(chemin), chemin, fonction, (contenu) =>
        typeof contenu === "string" ? { contenu } : { erreur: texte("Ce fichier n'est pas un texte.") },
      ),
    (chemin, reste) => {
      const [contenu, fonction] = JSON.parse(reste) as [string, string];
      suivre(hote.fichiers.ecrire(chemin, contenu), chemin, fonction, () => ({}));
    },
  ];
  const m = await lancer(octets, (d, a, la, b, lb) => demandes[d]?.(lu(a, la), lu(b, lb)) || 0);
  const reponse = () => m.memory.buffer.slice(m.binome_adresse(), m.binome_adresse() + m.binome_longueur());

  const appeler = (nom: string, argument: unknown) => {
    if (arrete) throw new Error(arrete);
    poser(nom + JSON.stringify(argument ?? null));
    let sorte: number;
    try {
      sorte = m.binome_appeler(versOctets.encode(nom).length);
    } catch (e) {
      arrete = texte("Le module Rust s'est arrêté : {raison}.", { raison: panique ?? (e as Error).message });
      throw new Error(arrete);
    }
    if (sorte === ILLISIBLE) throw new Error(texte("« {nom} » : l'argument ne se lit pas en JSON.", { nom }));
    return LECTURES[sorte](reponse());
  };
  m.binome_noms();
  const noms = LECTURES[0](reponse()) as string[];
  const module: ModuleRust = Object.fromEntries(noms.map((n) => [n, (argument?: unknown) => appeler(n, argument)]));
  return module;
}

/** Ce que rend `binome.rust()` : une promesse, la même à chaque appel. */
export function creerRust(donne: RustDeLaPage | undefined, hote: HoteRust, lancer = instancier): () => Promise<ModuleRust> {
  let promesse: Promise<ModuleRust> | undefined;
  const demarrer = (): Promise<ModuleRust> => {
    if (donne?.attente) return new Promise(() => {});
    if (donne?.module) return chargerModule(Uint8Array.from(atob(donne.module), (c) => c.charCodeAt(0)), hote, lancer);
    const p = Promise.reject<ModuleRust>(new Error(donne?.raison ?? texte("Cette carte n'a pas de module Rust.")));
    // L'en-tête de la carte dit déjà ce qui manque : une seule fois suffit.
    if (donne) p.catch(() => {});
    return p;
  };
  return () => (promesse ??= demarrer());
}
