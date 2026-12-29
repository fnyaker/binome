// Les services reliés : ce qu'on en montre et ce qu'on demande, sans écran
// (voir docs/services-relies.md). Le moteur revérifie tout.

import type { LiaisonVoulue, ServiceRelie } from "./api";
import { tr } from "./langues/langue";

/** Ce que l'humain tape et coche avant d'ouvrir la page du service. */
export interface Saisie {
  /** Vide : un service ajouté par son adresse. */
  id: string;
  nom: string;
  adresse: string;
  parties: string[];
  ecriture: boolean;
  tous: boolean;
  client: string;
  secret: string;
}

export const saisieNeuve = (): Saisie => ({
  id: "",
  nom: "",
  adresse: "",
  parties: [],
  ecriture: false,
  tous: false,
  client: "",
  secret: "",
});

export function saisieDe(s: ServiceRelie): Saisie {
  const parties = s.parties.filter((p) => p.reliee || !s.relie).map((p) => p.id);
  return { ...saisieNeuve(), id: s.id, parties, ecriture: s.ecriture, tous: s.tous };
}

/** Google n'accepte Binome qu'avec un identifiant créé une fois à la main. */
export const identifiantRequis = (s: ServiceRelie | undefined): boolean => s?.id === "google" && !s.client;

/** Ce qui manque à la saisie, ou `null`. */
export function faute(d: Saisie, s: ServiceRelie | undefined): string | null {
  if (!s && (d.nom.trim() === "" || d.adresse.trim() === "")) return tr("Donne un nom et l'adresse du service.");
  if (s && s.parties.length > 0 && d.parties.length === 0) return tr("Coche au moins une partie.");
  if (identifiantRequis(s) && d.client.trim() === "") return tr("Colle l'identifiant créé chez Google.");
  if (s?.id === "google" && d.client.trim() !== "" && d.secret.trim() === "") return tr("Colle aussi le secret créé chez Google.");
  return null;
}

/** La demande au moteur, et l'identifiant du service. */
export function voulu(d: Saisie): { id: string; corps: LiaisonVoulue } {
  const corps: LiaisonVoulue = { parties: d.parties, ecriture: d.ecriture, tous: d.tous };
  if (d.adresse.trim() !== "") corps.adresse = d.adresse.trim();
  if (d.client.trim() !== "") corps.client = { id: d.client, secret: d.secret };
  return { id: d.id || d.nom.trim().toLowerCase().replace(/\s+/g, "-"), corps };
}

export function etat(s: ServiceRelie): string {
  if (s.attend) return tr("En attente de ton accord");
  if (s.aRelier) return tr("À relier de nouveau");
  return s.relie ? tr("Relié") : "";
}

const SERT_A: Record<string, string> = {
  google: tr("Ton mail, ton agenda et tes fichiers."),
  notion: tr("Tes pages et tes bases."),
};

/** À quoi sert un service ; relié : à qui il est, et ce qu'il permet. */
export function detail(s: ServiceRelie): string {
  if (!s.relie) return SERT_A[s.id] ?? tr("Un service ajouté par son adresse.");
  const parties = s.parties.filter((p) => p.reliee).map((p) => p.nom);
  const morceaux = [
    s.compte,
    s.parties.length > 1 && new Intl.ListFormat("fr").format(parties),
    s.ecriture ? tr("lecture et écriture") : tr("lecture seule"),
    s.tous ? tr("à tous les agents") : tr("aux agents choisis"),
  ].filter(Boolean);
  const texte = morceaux.join(", ");
  return s.compte ? texte : texte[0].toUpperCase() + texte.slice(1);
}
