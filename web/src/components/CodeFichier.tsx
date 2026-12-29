// Un fichier ouvert dans la carte Code (docs/code.md § 3) : il suit le disque,
// se modifie, s'enregistre ou se propose à un agent. Tant qu'il n'est pas
// enregistré, le texte de l'humain vit dans brouillons.ts.

import type { EditorView } from "@codemirror/view";
import { type JSX, Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";

import {
  type Base,
  type Fichier,
  PROJET_REGLE,
  depuisEditeur,
  destinataire,
  empreinteBloc,
  nomDe,
  versEditeur,
} from "../code";
import { type RapportCode, suivreConstats } from "../constats";
import { champGarde } from "../brouillons";
import { enregistrer, introuvable } from "../codeApi";
import { fusionner, resoudre } from "../differences";
import { type Plage, liaisonDe } from "../liaisonCode";
import { REGLAGES_CHANGES } from "../securite";
import CodeConflit from "./CodeConflit";
import CodeConstats from "./CodeConstats";
import { Echec, type SourceDiff, TeteContenu } from "./CodeDifference";
import CodeEditeur from "./CodeEditeur";
import CodeLignes, { MotAUnAgent } from "./CodeLignes";
import type { ContexteEdition } from "./CodeVue";
import Icone from "./Icone";
import MenuBouton, { GesteMenu } from "./MenuBouton";
import { tr } from "../langues/langue";

/** Le texte envoyé avec une proposition : le moteur ne le rend pas. */
export const motPropose = (projet: string, id: number) => champGarde(`proposition.${projet}.${id}`);

const DISPARU = "";

export default function CodeFichier(props: {
  ctx: ContexteEdition;
  chemin: string;
  viser: { n: number; lignes?: Plage } | null | undefined;
}) {
  const { ctx, chemin } = props;
  const disque = () => ctx.disque(chemin);
  const brouillon = () => ctx.brouillons.lire(chemin);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [absent, setAbsent] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  const [propose, setPropose] = createSignal(false);
  /** L'humain départage les deux versions ; il peut y revenir plus tard. */
  const [reunit, setReunit] = createSignal(false);
  const [choix, setChoix] = createSignal<Plage | null>(null);
  let vue: EditorView | null = null;

  const lire = async () => {
    setErreur(null);
    try {
      await ctx.relire(chemin);
      setAbsent(false);
    } catch (e) {
      if (introuvable(e)) setAbsent(true);
      else setErreur((e as Error).message);
    }
  };
  onMount(lire);
  createEffect(on(disque, (f, avant) => setAbsent(!f && !!avant)));

  const ouvert = () => (disque()?.sorte === "texte" ? disque()! : null);
  const seule = () => ctx.seule() || (!!disque() && !disque()!.ecriture);
  /** Le texte dont part ce que l'humain écrit. */
  const depart = (): Base | null => brouillon()?.base ?? disqueBase(ouvert());
  const texte = () => versEditeur(brouillon()?.texte ?? ouvert()?.texte ?? "");
  /** Le disque n'est plus celui dont l'humain est parti. */
  const depasse = () => !!brouillon() && !!ouvert() && brouillon()!.base?.texte !== ouvert()!.texte;

  const changer = (t: string) => {
    const base = depart();
    const reel = depuisEditeur(t, base?.texte ?? DISPARU);
    if (reel === base?.texte && !depasse()) ctx.brouillons.effacer(chemin);
    else ctx.brouillons.ecrire(chemin, reel, base);
  };

  // ---- Enregistrer ---------------------------------------------------------------

  const poser = async (envoye: string, base: Base | null) => {
    setOccupe(true);
    ctx.aMoi(chemin);
    try {
      const r = await enregistrer(ctx.api, chemin, envoye, base);
      if ("conflit" in r) {
        ctx.poserDisque(r.conflit);
        setReunit(true);
        return;
      }
      // Ce que l'humain a tapé pendant l'envoi reste à enregistrer.
      const present = brouillon();
      if (present && present.texte !== envoye) {
        const meme = r.fichier.texte === envoye;
        ctx.brouillons.ecrire(chemin, present.texte, { texte: envoye, empreinte: meme ? r.fichier.empreinte : "" });
      } else ctx.brouillons.effacer(chemin);
      ctx.poserDisque(r.fichier);
      setAbsent(false);
      setReunit(false);
    } catch (e) {
      ctx.echouer(e);
    } finally {
      setOccupe(false);
    }
  };
  const garder = () => {
    const b = brouillon();
    if (b && !occupe() && !ctx.seule()) void poser(b.texte, absent() ? null : b.base);
  };
  const abandonner = () => {
    const b = brouillon();
    if (!b) return;
    ctx.brouillons.effacer(chemin);
    setReunit(false);
    ctx.dire(tr("Tes changements sont écartés."), {
      libelle: tr("Les reprendre"),
      agir: () => {
        ctx.brouillons.ecrire(chemin, b.texte, b.base);
        ctx.ouvrirFichier(chemin);
      },
    });
  };

  // ---- Le disque a changé pendant que l'humain écrivait ----------------------------

  const fusion = () => fusionner(versEditeur(brouillon()?.base?.texte ?? ""), texte(), versEditeur(ouvert()?.texte ?? ""));
  const reunir = () => {
    const f = fusion();
    if (f.conflits > 0) return setReunit(true);
    const d = ouvert()!;
    const reuni = depuisEditeur(resoudre(f, [])!, d.texte!);
    if (reuni === d.texte) ctx.brouillons.effacer(chemin);
    else ctx.brouillons.ecrire(chemin, reuni, disqueBase(d));
    ctx.dire(tr("Les deux versions sont réunies : relis, puis enregistre."));
  };

  // ---- Ce que le serveur de langage en dit --------------------------------------------

  const [rapport, setRapport] = createSignal<RapportCode | null>(null);
  const [relance, setRelance] = createSignal(0);
  const relancer = () => setRelance((n) => n + 1);
  for (const regle of [REGLAGES_CHANGES, PROJET_REGLE]) {
    onMount(() => window.addEventListener(regle, relancer));
    onCleanup(() => window.removeEventListener(regle, relancer));
  }
  createEffect(
    on([() => ouvert()?.empreinte, relance], ([empreinte]) => {
      if (!empreinte) return setRapport(null);
      onCleanup(suivreConstats(() => ctx.api.diagnostics(chemin), setRapport));
    }),
  );
  /** À montrer : le réglage est allumé et le langage connu. */
  const constats = () => {
    const r = rapport();
    return r && r.etat !== "coupe" && r.etat !== "sans" ? r : null;
  };
  // Ce qui se souligne vaut pour le texte enregistré : dès que l'humain écrit,
  // les marques suivent son texte sans se reposer.
  const marques = createMemo((avant: RapportCode["constats"] | undefined) => (brouillon() ? avant : constats()?.constats));
  const [saut, setSaut] = createSignal<{ n: number; lignes: Plage } | null>(null);
  createEffect(on(() => props.viser?.n, () => setSaut(null)));

  const Editeur = () => (
    <CodeEditeur
      chemin={chemin}
      texte={texte()}
      lectureSeule={seule()}
      onChange={changer}
      onChoix={setChoix}
      viser={saut() ?? props.viser}
      constats={marques()}
      reperes={ctx.habit?.annotees()}
      ref={(v) => (vue = v)}
    />
  );
  const Pied = () => (
    <>
      <Show when={constats()}>
        {(r) => (
          <CodeConstats
            rapport={r()}
            change={!!brouillon()}
            onAller={(c) => setSaut((s) => ({ n: Math.min(s?.n ?? 0, 0) - 1, lignes: { de: c.ligne, a: c.ligne } }))}
            onReessayer={relancer}
          />
        )}
      </Show>
      <Lignes />
    </>
  );
  const Lignes = () => <CodeLignes ctx={ctx} chemin={chemin} texte={texte()} choix={choix()} dernier={disque()?.dernier ?? null} />;

  // ---- Au clavier -------------------------------------------------------------------

  let racine!: HTMLDivElement;
  const surTouche = async (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
    const k = e.key.toLowerCase();
    if (k === "s") {
      e.preventDefault();
      e.stopPropagation();
      garder();
    } else if (k === "f" && vue && !e.defaultPrevented) {
      e.preventDefault();
      vue.focus();
      const { runScopeHandlers } = await import("@codemirror/view");
      if (vue) runScopeHandlers(vue, e, "editor");
    }
  };
  // Depuis la liste aussi : la touche vaut pour le fichier affiché.
  onMount(() => {
    const carte = racine.closest<HTMLElement>(".code");
    carte?.addEventListener("keydown", surTouche);
    onCleanup(() => carte?.removeEventListener("keydown", surTouche));
  });

  const mesChangements = (): SourceDiff => {
    const b = brouillon()!;
    return {
      cle: `moi${empreinteBloc("", chemin, [], [b.texte])}`,
      titre: tr("Tes changements, pas enregistrés"),
      lire: async () => ({ avant: b.base?.texte ?? null, apres: b.texte, garde: true }),
    };
  };
  const menu = (fermer: () => void) => (
    <>
      <Show when={brouillon()}>
        <GesteMenu fermer={fermer} nom={tr("Voir mes changements")} agir={() => ctx.ouvrirDiff(chemin, mesChangements())} />
      </Show>
      <GesteMenu fermer={fermer} nom={tr("Depuis le dernier commit")} agir={() => ctx.ouvrirDiff(chemin, sourceGit(ctx, chemin))} />
      {ctx.menu(chemin, fermer)}
      <Show when={brouillon()}>
        <GesteMenu fermer={fermer} nom={tr("Abandonner mes changements")} danger agir={abandonner} />
      </Show>
    </>
  );

  return (
    <div class="code-fichier" ref={racine}>
      <TeteContenu
        ctx={ctx}
        chemin={chemin}
        detail={brouillon() ? <span class="code-etat">{tr("Pas enregistré")}</span> : seule() && ouvert() ? tr("Lecture seule") : undefined}
      >
        <Show when={brouillon() && !ctx.seule() && !reunit()}>
          <Show when={ctx.agents().length > 0 && !absent()}>
            <button class="court" aria-expanded={propose()} onClick={() => setPropose((p) => !p)}>{tr("Proposer")}</button>
          </Show>
          <button class="court primary" title={tr("Enregistrer (Ctrl+S)")} disabled={occupe()} onClick={garder}>
            {occupe() ? tr("Un instant…") : tr("Enregistrer")}
          </button>
        </Show>
        <Show when={disque() || brouillon()}>
          <MenuBouton icone="points" libelle={tr("Autres gestes sur ce fichier")} taille={16}>
            {menu}
          </MenuBouton>
        </Show>
      </TeteContenu>

      <Show when={!reunit()}>
        <Show when={absent() && brouillon()}>
          <Bandeau texte={tr("Ce fichier n'est plus sur le disque. Ton texte est ici.")}>
            <button class="court" onClick={abandonner}>{tr("Laisser tomber")}</button>
            <button class="court" onClick={garder}>{tr("Le recréer")}</button>
          </Bandeau>
        </Show>
        <Show when={depasse() && !absent()}>
          <Bandeau texte={tr("Le fichier a changé sur le disque pendant que tu écrivais.")}>
            <button class="court" onClick={abandonner}>{tr("Prendre le disque")}</button>
            <button class="court" onClick={reunir}>{tr("Réunir les deux")}</button>
          </Bandeau>
        </Show>
      </Show>

      <Show when={propose() && brouillon() && !absent()}>
        <div class="code-proposer">
          <MotAUnAgent
            ctx={ctx}
            nom={`proposer.${ctx.sync.projectId}.${chemin}`}
            titre={tr("Proposer tes changements")}
            invite={tr("Un mot, si tu veux : pourquoi, ce qu'il faut vérifier…")}
            envoyer={tr("Proposer")}
            agent={destinataire(disque()?.dernier ?? null, ctx.agents())}
            onFermer={() => setPropose(false)}
            onEnvoyer={async (commentaire, agent) => {
              const b = brouillon()!;
              const p = await ctx.api.proposer({ chemin, base: b.base, texte: b.texte, commentaire, agent });
              motPropose(ctx.sync.projectId, p.id)[1](JSON.stringify(b));
              if (brouillon()?.texte === b.texte) ctx.brouillons.effacer(chemin);
              const nom = ctx.agents().find((a) => a.id === agent)?.name;
              ctx.dire(tr("Proposé à {nom}. Sa réponse s'affichera dans « Changements ».", { nom }));
            }}
          />
        </div>
      </Show>

      <Switch fallback={<p class="code-attente">{tr("Chargement…")}</p>}>
        <Match when={reunit() && ouvert() && brouillon()}>
          <CodeConflit
            fusion={fusion()}
            occupe={occupe()}
            onPlusTard={() => setReunit(false)}
            onEnregistrer={(t) => {
              const d = ouvert()!;
              const reuni = depuisEditeur(t, d.texte!);
              // Gardé avant l'envoi : un refus ne ferait pas refaire les choix.
              ctx.brouillons.ecrire(chemin, reuni, disqueBase(d));
              void poser(reuni, disqueBase(d));
            }}
          />
        </Match>
        <Match when={ouvert() || (absent() && brouillon())}>
          {ctx.habit?.corps({ editeur: Editeur, texte, onChoix: setChoix, pied: Pied }) ?? (
            <>
              <Editeur />
              <Pied />
            </>
          )}
        </Match>
        <Match when={disque()}>{(f) => ctx.habit?.sansTexte() ?? <SansTexte ctx={ctx} fichier={f()} />}</Match>
        <Match when={absent()}>
          <div class="code-rien">
            <Icone nom="document" taille={22} />
            <p>{tr("« {nomDe} » n'est plus là.", { nomDe: nomDe(chemin) })}</p>
            <Show when={ctx.voirChangements}>
              {(voir) => (
                <button class="court" onClick={() => voir()(chemin)}>{tr("Voir qui l'a changé")}</button>
              )}
            </Show>
          </div>
        </Match>
        <Match when={erreur()}>
          <Echec texte={erreur()!} onReessayer={lire} />
        </Match>
      </Switch>
    </div>
  );
}

const disqueBase = (f: Fichier | null): Base | null => f && { texte: f.texte ?? "", empreinte: f.empreinte };

export const sourceGit = (ctx: ContexteEdition, chemin: string): SourceDiff => ({
  cle: "git",
  titre: tr("Depuis le dernier commit"),
  vivante: true,
  lire: () => ctx.api.paireGit(chemin),
  parBloc: true,
});

function Bandeau(props: { texte: string; children: JSX.Element }) {
  return (
    <div class="code-avis attention" role="alert">
      <span>{props.texte}</span>
      <span class="code-avis-gestes">{props.children}</span>
    </div>
  );
}

function SansTexte(props: { ctx: ContexteEdition; fichier: Fichier }) {
  const [image, setImage] = createSignal<string | null>(null);
  // Relue quand elle change sur le disque ; l'ancienne reste en attendant.
  createEffect(
    on(
      () => props.fichier.sorte === "image" && props.fichier.empreinte,
      (empreinte) => {
        if (!empreinte) return;
        let adresse: string | undefined;
        let perime = false;
        onCleanup(() => {
          perime = true;
          if (adresse) URL.revokeObjectURL(adresse);
        });
        props.ctx.api.image(props.fichier.chemin).then(
          (b) => !perime && setImage((adresse = URL.createObjectURL(b))),
          () => !perime && setImage(null),
        );
      },
    ),
  );
  const mot = () =>
    ({
      gros: tr("Ce fichier est trop gros pour s'ouvrir ici."),
      binaire: tr("Ce fichier n'est pas du texte."),
      image: tr("Cette image ne se lit pas."),
      texte: "",
    })[props.fichier.sorte ?? "binaire"];
  return (
    <Show
      when={image()}
      fallback={
        <div class="code-rien">
          <Icone nom={props.fichier.sorte === "image" ? "image" : "document"} taille={22} />
          <p>{mot()}</p>
          <button class="court" onClick={() => liaisonDe(props.ctx.sync).enCarte(props.fichier.chemin)}>{tr("Ouvrir en carte")}</button>
        </div>
      }
    >
      {(src) => (
        <div class="code-image">
          <img src={src()} alt={nomDe(props.fichier.chemin)} onError={() => setImage(null)} />
        </div>
      )}
    </Show>
  );
}
