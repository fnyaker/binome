// L'onglet « Changements » de la carte Code (docs/code.md § 1 et 2) : qui a
// changé quoi, le plus récent en haut, et ce que l'humain a proposé aux agents.

import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";

import {
  type Changement,
  GENRES,
  type Proposition,
  type Version,
  auteurDe,
  bilan,
  nomDe,
  parJour,
  recentes,
} from "../code";
import { PAGE_VERSIONS } from "../codeApi";
import type { Brouillon } from "../brouillons";
import { Bilan } from "./CodeDiff";
import { Echec, type SourceDiff } from "./CodeDifference";
import { motPropose } from "./CodeFichier";
import { Nom } from "./CodeFichiers";
import type { ContexteCode } from "./CodeVue";
import Icone from "./Icone";
import { region, tr, trn } from "../langues/langue";

const heure = (iso: string) => new Date(iso).toLocaleTimeString(region(), { hour: "2-digit", minute: "2-digit" });

/** Remet l'avant d'une version, pour ces fichiers ou tous ; dit ce qui n'a pas pu. */
async function annuler(ctx: ContexteCode, id: number, chemins: string[] | null) {
  const { faits, refuses } = await ctx.api.annuler(id, chemins);
  faits.forEach(ctx.aMoi);
  if (refuses.length > 0) {
    const detail = refuses.map((r) => tr("{fichier} : {raison}", { fichier: nomDe(r.chemin), raison: r.raison })).join(" ");
    throw new Error(
      faits.length > 0
        ? trn(faits.length, "{n} fichier remis. Le reste n'a pas bougé. {detail}", "{n} fichiers remis. Le reste n'a pas bougé. {detail}", { detail })
        : detail,
    );
  }
  ctx.dire(
    faits.length === 1
      ? tr("{fichier} : l'état d'avant est remis.", { fichier: nomDe(faits[0]) })
      : trn(faits.length, "{n} fichier : l'état d'avant est remis.", "{n} fichiers : l'état d'avant est remis."),
  );
}

function sourceVersion(ctx: ContexteCode, v: Version, c: Changement): SourceDiff {
  return {
    cle: `v${v.id}`,
    titre: `${auteurDe(v.auteur)}, ${heure(v.quand)}`,
    lire: () => ctx.api.paireVersion(v.id, c.chemin),
    parBloc: c.garde,
    remettre: c.garde
      ? {
          libelle: { cree: tr("Retirer le fichier"), modifie: tr("Remettre l'avant"), supprime: tr("Remettre le fichier") }[c.genre],
          agir: () => annuler(ctx, v.id, [c.chemin]),
        }
      : undefined,
  };
}

export default function CodeChangements(props: { ctx: ContexteCode; onTous: () => void; travaille: boolean }) {
  const { ctx } = props;
  const [versions, setVersions] = createSignal<Version[] | null>(null);
  const [fini, setFini] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [propositions, setPropositions] = createSignal<Proposition[]>([]);
  const [occupe, setOccupe] = createSignal(false);
  let demande = 0;
  const lire = async () => {
    const n = ++demande;
    setErreur(null);
    try {
      const l = await ctx.api.versions({ chemin: ctx.changementsDe() ?? undefined });
      if (n !== demande) return;
      const suite = recentes(l, versions() ?? []);
      if (suite.length === l.length) setFini(l.length < PAGE_VERSIONS);
      setVersions(suite);
    } catch (e) {
      if (n === demande) setErreur((e as Error).message);
    }
  };
  const lirePropositions = async () => setPropositions(await ctx.api.propositions().catch(() => propositions()));
  createEffect(on(ctx.changementsDe, () => (setVersions(null), setFini(false), void lire())));
  void lirePropositions();
  onCleanup(
    ctx.sync.surCode((e) => {
      if (e.versions) void lire();
      if (e.propositions) void lirePropositions();
    }),
  );
  const plusAnciennes = async () => {
    const connues = versions()!;
    const n = demande;
    setOccupe(true);
    try {
      const l = await ctx.api.versions({ chemin: ctx.changementsDe() ?? undefined, avant: connues.at(-1)!.id });
      if (n === demande) {
        setVersions([...connues, ...l]);
        setFini(l.length < PAGE_VERSIONS);
      }
    } catch (e) {
      ctx.echouer(e);
    }
    setOccupe(false);
  };

  const [ouvertes, setOuvertes] = createSignal<ReadonlySet<number>>(new Set());
  const basculer = (v: Version) => {
    // Un seul fichier : il s'ouvre tout de suite.
    if (v.fichiers.length === 1) return montrer(v, v.fichiers[0]);
    setOuvertes((o) => {
      const s = new Set(o);
      if (!s.delete(v.id)) s.add(v.id);
      return s;
    });
  };
  const montrer = (v: Version, c: Changement) => ctx.ouvrirDiff(c.chemin, sourceVersion(ctx, v, c));
  const affiche = (v: Version, chemin?: string) => {
    const c = ctx.contenu();
    return c?.t === "diff" && c.source.cle === `v${v.id}` && (!chemin || c.chemin === chemin);
  };
  const jours = createMemo(() => parJour(versions() ?? [], Date.now()));
  const parId = createMemo(() => new Map((versions() ?? []).map((v) => [v.id, v])));
  const defaire = async (v: Version) => {
    setOccupe(true);
    await annuler(ctx, v.id, null).catch(ctx.echouer);
    setOccupe(false);
  };

  return (
    <div class="code-liste">
      <Show when={propositions().length > 0 && !ctx.changementsDe()}>
        <h4 class="etiquette">{tr("Tes propositions")}</h4>
        <For each={propositions()}>{(p) => <UneProposition ctx={ctx} p={p} />}</For>
      </Show>
      <Show when={ctx.changementsDe()}>
        {(c) => (
          <div class="code-filtre small">
            <span class="code-nom" title={c()}>
              {nomDe(c())}
            </span>
            <button class="court" onClick={() => props.onTous()}>{tr("Tout voir")}</button>
          </div>
        )}
      </Show>
      <Show when={props.travaille}>
        <p class="code-travaille small" role="status">
          <span class="code-point" aria-hidden="true" />
          {tr("Un agent travaille : ses changements se rangent ici à la fin de son tour.")}
        </p>
      </Show>
      <Show when={erreur()}>
        <Echec texte={erreur()!} onReessayer={lire} />
      </Show>
      <Show when={versions()} fallback={<Show when={!erreur()}>{<p class="code-attente">{tr("Chargement…")}</p>}</Show>}>
        <Show
          when={versions()!.length > 0}
          fallback={
            <div class="code-vide vide">
              <p>
                {ctx.changementsDe()
                  ? tr("Aucun changement gardé pour ce fichier.")
                  : ctx.sansHistorique()
                    ? tr("Binome ne garde pas les versions de ce projet.")
                    : tr("Aucun changement pour l'instant.")}
              </p>
              <Show when={!ctx.changementsDe()}>
                <p class="small muted">
                  {ctx.sansHistorique()
                    ? tr("Donne-leur de la place dans les réglages, à « Versions des fichiers ».")
                    : tr("Ce que les agents et toi changez dans les fichiers se range ici, et se remet comme avant d'un clic.")}
                </p>
              </Show>
            </div>
          }
        >
          <For each={jours().map((j) => j.jour)}>
            {(jour) => (
              <>
                <h4 class="etiquette">{jour}</h4>
                <For each={jours().find((j) => j.jour === jour)?.versions.map((v) => v.id)}>
                  {(id) => {
                    // Relue, une version garde sa place et ce qu'elle déplie.
                    let connue = parId().get(id)!;
                    const v = () => (connue = parId().get(id) ?? connue);
                    const plusieurs = () => v().fichiers.length > 1;
                    const ouverte = () => plusieurs() && ouvertes().has(id);
                    return (
                      <div class="code-version" classList={{ ouverte: ouverte() }}>
                        <button
                          class="code-ligne haute"
                          classList={{ actif: affiche(v()) && !ouverte() }}
                          aria-expanded={plusieurs() ? ouverte() : undefined}
                          onClick={() => basculer(v())}
                        >
                          <span class="code-auteur" data-sorte={v().auteur.sorte}>
                            {auteurDe(v().auteur)}
                          </span>
                          <time class="code-mention" datetime={v().quand}>
                            {heure(v().quand)}
                          </time>
                          <span class="code-version-quoi small">
                            <span class="code-nom">{bilan(v().fichiers).fichiers}</span>
                            <Bilan {...bilan(v().fichiers)} />
                          </span>
                          {/* « Modifie a.txt » sous « a.txt » ne dirait rien de plus. */}
                          <Show when={v().titre && !(v().auteur.sorte === "humain" && !plusieurs() && v().titre.endsWith(bilan(v().fichiers).fichiers))}>
                            <span class="code-version-titre small">{v().titre}</span>
                          </Show>
                        </button>
                        <Show when={ouverte()}>
                          <LignesChangees
                            l={v().fichiers}
                            actif={(c) => affiche(v(), c)}
                            onOuvrir={(c) => montrer(v(), c)}
                          />
                          <Show when={!ctx.seule()}>
                            <button class="court code-defaire" disabled={occupe()} onClick={() => defaire(v())}>
                              <Icone nom="annuler" taille={14} />
                              {tr("Annuler cette version")}
                            </button>
                          </Show>
                        </Show>
                      </div>
                    );
                  }}
                </For>
              </>
            )}
          </For>
          <Show when={!fini()}>
            <button class="court code-suite" disabled={occupe()} onClick={plusAnciennes}>{tr("Plus anciennes")}</button>
          </Show>
        </Show>
      </Show>
    </div>
  );
}

/** Les fichiers d'une version ou d'un commit. */
export function LignesChangees(props: {
  l: Changement[];
  actif: (chemin: string) => boolean;
  onOuvrir: (c: Changement) => void;
}) {
  return (
    <For each={props.l}>
      {(c) => (
        <button
          class="code-ligne sous"
          classList={{ actif: props.actif(c.chemin) }}
          title={`${c.chemin} : ${GENRES[c.genre].mot}`}
          onClick={() => props.onOuvrir(c)}
        >
          <Genre genre={c.genre} />
          <Nom chemin={c.chemin} />
          <Bilan plus={c.plus} moins={c.moins} />
        </button>
      )}
    </For>
  );
}

export function Genre(props: { genre: keyof typeof GENRES }) {
  return (
    <span class="code-genre mono" data-genre={props.genre} role="img" aria-label={GENRES[props.genre].mot} title={GENRES[props.genre].mot}>
      {GENRES[props.genre].lettre}
    </span>
  );
}

const ETATS: Record<Proposition["etat"], string> = {
  attente: tr("En attente"),
  appliquee: tr("Appliquée"),
  refusee: tr("Refusée"),
  retiree: tr("Retirée"),
};

function UneProposition(props: { ctx: ContexteCode; p: Proposition }) {
  const { ctx } = props;
  const [garde, garder] = motPropose(ctx.sync.projectId, props.p.id);
  const texte = (): Brouillon | null => (garde() ? JSON.parse(garde()) : null);
  const agent = () => ctx.agents().find((a) => a.id === props.p.agent)?.name ?? tr("un agent retiré");
  const reprendre = async () => {
    const b = texte()!;
    try {
      if (ctx.brouillons.lire(props.p.chemin))
        throw new Error(tr("{fichier} a déjà un texte pas enregistré : enregistre-le ou abandonne-le d'abord.", { fichier: nomDe(props.p.chemin) }));
      if (props.p.etat === "attente") await ctx.api.retirer(props.p.id);
      ctx.brouillons.ecrire(props.p.chemin, b.texte, b.base);
      garder("");
      ctx.ouvrirFichier(props.p.chemin);
    } catch (e) {
      ctx.echouer(e);
    }
  };
  const voir = () => {
    const b = texte();
    if (!b) return ctx.ouvrirFichier(props.p.chemin);
    ctx.ouvrirDiff(props.p.chemin, {
      cle: `p${props.p.id}`,
      titre: tr("Proposé à {agent}, {heure}", { agent: agent(), heure: heure(props.p.quand) }),
      lire: async () => ({ avant: b.base?.texte ?? null, apres: b.texte, garde: true }),
    });
  };
  /** Une proposition finie s'efface de la liste. */
  const effacer = () => ctx.api.retirer(props.p.id).then(() => garder(""), ctx.echouer);
  return (
    <div class="code-proposition">
      <button class="code-ligne haute" title={props.p.chemin} onClick={voir}>
        <span class="code-auteur">{nomDe(props.p.chemin)}</span>
        <span class="code-mention" data-etat={props.p.etat}>
          {ETATS[props.p.etat]}
        </span>
        <span class="code-version-quoi small">
          <span class="code-nom">{tr("à {agent}", { agent: agent() })}</span>
          <Bilan plus={props.p.plus} moins={props.p.moins} />
        </span>
      </button>
      <Show when={props.p.reponse}>
        <p class="code-reponse small">{props.p.reponse}</p>
      </Show>
      <Show when={!ctx.seule()}>
        <Show when={props.p.etat !== "appliquee" && texte()}>
          <button class="court" onClick={reprendre}>
            {props.p.etat === "attente" ? tr("Retirer et reprendre") : tr("Reprendre mon texte")}
          </button>
        </Show>
        <Show when={props.p.etat !== "attente" || !texte()}>
          <button class="court discret" onClick={effacer}>
            {props.p.etat === "attente" ? tr("Retirer") : tr("Effacer")}
          </button>
        </Show>
      </Show>
    </div>
  );
}
