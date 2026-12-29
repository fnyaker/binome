// Poser, modifier, résoudre, effacer et envoyer des annotations (docs/fichier.md
// § 3). La vue du fichier donne ce qu'elle seule connaît : le texte et l'image
// d'une zone, et jusqu'où va le fichier.

import { createMemo, createSignal } from "solid-js";

import {
  type Annotation,
  type AnnotationLue,
  type Lieu,
  annotationsDe,
  cleAnnotation,
  couper,
  etiquette,
  lieuDe,
  versAgent,
  versEndroit,
} from "../../annotations";
import { imagesApi } from "../../api";
import { FIL } from "../../chat";
import { nomDe } from "../../code";
import type { Endroit } from "../../fichier";
import { liaisonDe } from "../../liaisonCode";
import type { AgentNomme } from "../../notifier";
import * as S from "../../schema";
import type { ProjectSync } from "../../sync";
import { tr } from "../../langues/langue";

export interface VueAnnotable {
  etendue: () => { pages?: number; lignes?: number; duree?: number };
  extrait?: (ou: Lieu) => Promise<string>;
  /** L'image découpée ; `null` : il n'y a rien à voir. */
  image?: (ou: Lieu) => Promise<Blob | null>;
}

interface Brouillon {
  ou: Lieu;
  extrait: string;
}

export function creerAnnoter(p: {
  sync: ProjectSync;
  id: string;
  chemin: string;
  agents: () => AgentNomme[];
  dire: (texte: string, geste?: { libelle: string; agir: () => void }) => void;
  aller: (e: Endroit) => void;
}) {
  const { sync, id, chemin } = p;
  const liste = createMemo(() => annotationsDe(sync.state.elements[id]?.etat, chemin));
  const [ouvert, setOuvert] = createSignal(false);
  const [choisie, setChoisie] = createSignal<string | null>(null);
  const [trace, setTrace] = createSignal(false);
  const [brouillon, setBrouillon] = createSignal<Brouillon | null>(null);
  const [vue, setVue] = createSignal<VueAnnotable | null>(null);

  const ecrire = (cle: string, a: Annotation | null, message: string) =>
    sync.edit((d) => S.ecrireEtatCarte(d, id, cleAnnotation(cle), a), message);
  /** Une copie nue : le document ne prend pas ce qui sort du magasin de Solid. */
  const valeur = ({ id: _, ...a }: AnnotationLue): Annotation => JSON.parse(JSON.stringify(a));
  /** Change ce qu'elle vaut à présent : un agent a pu y répondre entre-temps. */
  const changer = (cle: string, plus: Partial<Annotation>, message: string) => {
    const a = liste().find((x) => x.id === cle);
    if (a) ecrire(cle, { ...valeur(a), ...plus }, message);
  };
  const extraitDe = async (ou: Lieu) => couper((await vue()?.extrait?.(ou).catch(() => "")) ?? "");
  const image = async (ou: Lieu): Promise<File | null> => {
    const b = await vue()?.image?.(ou);
    return b ? new File([b], `${nomDe(etiquette(chemin, ou))}.png`, { type: b.type }) : null;
  };

  return {
    liste,
    ouvert,
    setOuvert,
    choisie,
    trace,
    setTrace,
    brouillon,
    vue,
    /** Rend de quoi la retirer. */
    poserVue(v: VueAnnotable) {
      setVue(v);
      return () => setVue((x) => (x === v ? null : x));
    },
    agents: p.agents,
    /** Montre une annotation, dans la liste et sur le fichier. */
    choisir(a: AnnotationLue, yAller = true) {
      setChoisie(a.id);
      setOuvert(true);
      if (yAller) p.aller(versEndroit(a.ou));
    },
    /** L'humain a désigné un endroit : il reste à écrire. */
    async commencer(ou: Lieu, extrait?: string) {
      setTrace(false);
      setChoisie(null);
      setOuvert(true);
      const b = { ou, extrait: couper(extrait ?? "") };
      setBrouillon(b);
      if (extrait !== undefined) return;
      const lu = await extraitDe(ou);
      setBrouillon((x) => (x === b ? { ou, extrait: lu } : x));
    },
    abandonner: () => setBrouillon(null),
    async garder(texte: string) {
      const { ou, extrait } = brouillon()!;
      const cle = crypto.randomUUID().slice(0, 8);
      ecrire(
        cle,
        {
          chemin,
          auteur: sync.actor.name,
          quand: new Date().toISOString(),
          texte,
          ou,
          extrait: extrait || (await extraitDe(ou)),
          etat: "ouverte",
          reponses: [],
        },
        tr("annotation posée"),
      );
      setBrouillon(null);
      setChoisie(cle);
    },
    modifier: (cle: string, texte: string) => changer(cle, { texte }, tr("annotation modifiée")),
    resoudre: (cle: string, oui: boolean) =>
      changer(cle, { etat: oui ? "resolue" : "ouverte" }, oui ? tr("annotation résolue") : tr("annotation rouverte")),
    effacer(a: AnnotationLue) {
      ecrire(a.id, null, tr("annotation effacée"));
      p.dire(tr("Annotation effacée."), { libelle: tr("Annuler||un geste"), agir: () => ecrire(a.id, valeur(a), tr("annotation remise")) });
    },
    async envoyer(a: AnnotationLue, agent: AgentNomme) {
      const f = await image(a.ou);
      const images = f ? [await imagesApi.ajouter(sync.projectId, f, f.name)] : [];
      if (!sync.say(`@${agent.name} ${a.texte}`, FIL, [versAgent(a.id, a)], images))
        throw new Error(tr("Pas envoyé : la connexion est coupée."));
      p.dire(tr("Envoyé à {name}, dans le fil.", { name: agent.name }));
    },
    async citer(ou: Lieu, extrait: string) {
      const titre = etiquette(chemin, ou);
      const f = await image(ou);
      const ici = { lieu: lieuDe(ou), fichier: nomDe(chemin) };
      const text = extrait || (f ? tr("{lieu} de {fichier}, sur l'image jointe", ici) : tr("{lieu} de {fichier}", ici));
      liaisonDe(sync).citer({ id: `${titre} ${ou.zone ?? ""}`, kind: "code", title: titre, text }, f ? [f] : []);
    },
  };
}

export type Annoter = ReturnType<typeof creerAnnoter>;
