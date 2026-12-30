// L'onglet « Copies » de la carte Code (docs/copies.md) : ce que chaque agent
// a changé dans sa copie de travail, et de quoi le faire entrer dans le projet.

import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { Portal } from "solid-js/web";

import { agentDe, filDe } from "../chat";
import { type Changement, bilan, nomDe } from "../code";
import type { CodeApi } from "../codeApi";
import { type Copie, bilanMiseAJour, etatDe, suiteMiseAJour } from "../copies";
import type { ProjectSync } from "../sync";
import { LignesChangees } from "./CodeChangements";
import { Bilan } from "./CodeDiff";
import { Echec, type SourceDiff } from "./CodeDifference";
import type { ContexteCode } from "./CodeVue";
import Icone from "./Icone";
import Modal from "./Modal";
import { tr, trn } from "../langues/langue";

/** Le réglage qui donne sa copie à un agent, tel qu'il s'appelle. */
const REGLAGE = tr("Dossier de travail des agents");

/** « La copie d'Ada » : devant une voyelle, une autre phrase. */
const elide = (nom: string) => /^[aeiouyàâäéèêëîïôöùûü]/i.test(nom);

/** Les copies du projet, relues quand l'une change ou qu'un agent commence ou finit. */
export function suivreCopies(sync: ProjectSync, api: CodeApi) {
  const [liste, setListe] = createSignal<Copie[] | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  let demande = 0;
  const lire = async () => {
    const n = ++demande;
    try {
      const l = await api.copies();
      if (n === demande) (setListe(l), setErreur(null));
    } catch (e) {
      if (n === demande) setErreur((e as Error).message);
    }
  };
  onCleanup(sync.surCode((e) => (e.copies || !e.fichiers || e.fichiers.length > 0) && void lire()));
  const etats = createMemo(() => JSON.stringify(Object.entries(sync.chat().agents).map(([id, a]) => [id, a.state])));
  createEffect(on(etats, () => void lire()));
  return { liste, erreur, lire };
}
export type SuiviCopies = ReturnType<typeof suivreCopies>;

export default function CodeCopies(props: { ctx: ContexteCode }) {
  const { ctx } = props;
  const { liste, erreur, lire } = ctx.copies;
  const parId = createMemo(() => new Map((liste() ?? []).map((c) => [c.id, c])));
  const [occupe, setOccupe] = createSignal(false);
  const [aEffacer, setAEffacer] = createSignal<Copie | null>(null);
  const [fermees, setFermees] = createSignal<ReadonlySet<string>>(new Set());
  const basculer = (id: string) =>
    setFermees((f) => {
      const s = new Set(f);
      if (!s.delete(id)) s.add(id);
      return s;
    });

  const faire = async (f: () => Promise<void>) => {
    setOccupe(true);
    await f().catch(ctx.echouer);
    await lire();
    setOccupe(false);
  };
  /** Reprend dans le projet ce qu'on a vu, et propose de l'annuler. */
  const reprendre = async (c: Copie, chemins: string[] | null, sceau: string) => {
    const faits = await ctx.api.reprendreCopie(c.id, chemins, sceau);
    faits.forEach(ctx.aMoi);
    const version = (await ctx.api.versions({}).catch(() => [])).find((v) => v.auteur.id === agentDe(c.id));
    ctx.dire(
      faits.length === 1
        ? tr("{fichier} est repris dans le projet.", { fichier: nomDe(faits[0]) })
        : trn(faits.length, "{n} fichier repris dans le projet.", "{n} fichiers repris dans le projet."),
      version && {
        libelle: tr("Annuler||un geste"),
        agir: () =>
          void faire(async () => {
            const { refuses } = await ctx.api.annuler(version.id, null);
            if (refuses.length > 0) throw new Error(refuses.map((r) => tr("{fichier} : {raison}", { fichier: nomDe(r.chemin), raison: r.raison })).join(" "));
          }),
      },
    );
  };
  const mettreAJour = (c: Copie) =>
    faire(async () => {
      const fait = await ctx.api.mettreAJourCopie(c.id);
      const suite = suiteMiseAJour(c, fait);
      ctx.dire(
        bilanMiseAJour(c.nom, fait),
        suite === null
          ? undefined
          : {
              libelle: tr("Les confier à {nom}", { nom: c.nom }),
              agir: () => !ctx.sync.say(suite, filDe(c.id)) && ctx.echouer(new Error(tr("Binome ne répond pas : rien n'est parti."))),
            },
      );
    });
  const effacer = (c: Copie) =>
    faire(async () => {
      await ctx.api.effacerCopie(c.id);
      if (ctx.contenu()?.t === "diff") ctx.fermerContenu();
      ctx.dire(elide(c.nom) ? tr("La copie d'{nom} est effacée.", { nom: c.nom }) : tr("La copie de {nom} est effacée.", { nom: c.nom }));
    });

  const montrer = (c: Copie, f: Changement) => {
    // Le sceau se lit avant le contenu : ce qui change entre les deux est refusé.
    let sceau = c.sceau;
    const source: SourceDiff = {
      cle: `copie ${c.id}`,
      titre: elide(c.nom) ? tr("Copie d'{nom}", { nom: c.nom }) : tr("Copie de {nom}", { nom: c.nom }),
      vivante: true,
      auteur: { sorte: "agent", id: c.id, nom: c.nom },
      lire: async () => {
        sceau = (await ctx.api.copies()).find((x) => x.id === c.id)?.sceau ?? sceau;
        return ctx.api.paireCopie(c.id, f.chemin);
      },
      reprendre: async () => {
        await reprendre(c, [f.chemin], sceau);
        await lire();
      },
    };
    ctx.ouvrirDiff(f.chemin, source);
  };
  const affiche = (id: string, chemin: string) => {
    const x = ctx.contenu();
    return x?.t === "diff" && x.source.cle === `copie ${id}` && x.chemin === chemin;
  };

  return (
    <div class="code-liste">
      <Show when={erreur()}>{(e) => <Echec texte={e()} onReessayer={lire} />}</Show>
      <Show when={liste()} fallback={<Show when={!erreur()}>{<p class="code-attente">{tr("Chargement…")}</p>}</Show>}>
        <For
          each={liste()!.map((c) => c.id)}
          fallback={
            <div class="code-vide vide">
              <p>{ctx.enCopie() ? tr("Aucune copie pour l'instant.") : tr("Aucun agent n'a de copie à relire.")}</p>
              <p class="small muted">
                {ctx.enCopie()
                  ? tr("Elle se crée au prochain message envoyé à un agent réglé sur sa propre copie. Ce qu'il y change se relit ici.")
                  : tr("Donne à chacun sa copie : ils avancent en même temps sans se gêner, et leur travail n'entre dans le projet qu'une fois relu.")}
              </p>
              <Show when={!ctx.seule()}>
                <button class="court" classList={{ primary: !ctx.enCopie() }} onClick={() => ctx.regler(REGLAGE)}>{tr("Régler les copies")}</button>
              </Show>
            </div>
          }
        >
          {(id) => {
            // Relue, une copie garde sa place et ce qu'elle déplie.
            let connue = parId().get(id)!;
            const c = () => (connue = parId().get(id) ?? connue);
            const ouverte = () => !fermees().has(id);
            const bloque = () => occupe() || c().occupe;
            return (
              <div class="code-version" classList={{ ouverte: ouverte() }}>
                <button class="code-ligne haute" aria-expanded={ouverte()} onClick={() => basculer(id)}>
                  <span class="code-auteur">{c().nom}</span>
                  <span class="code-mention" data-copie={etatDe(c())}>
                    {etatDe(c())}
                  </span>
                  <Show when={c().fichiers.length > 0}>
                    <span class="code-version-quoi small">
                      <span class="code-nom">{bilan(c().fichiers).fichiers}</span>
                      <Bilan {...bilan(c().fichiers)} />
                    </span>
                  </Show>
                </button>
                <Show when={ouverte()}>
                  <Show when={c().probleme}>{(p) => <p class="code-copie-dit small probleme">{p()}</p>}</Show>
                  <LignesChangees l={c().fichiers} actif={(f) => affiche(id, f)} onOuvrir={(f) => montrer(c(), f)} />
                  <Show when={c().retard > 0}>
                    <p class="code-copie-dit small">
                      {trn(c().retard, "{n} fichier du projet a changé depuis.", "{n} fichiers du projet ont changé depuis.")}
                    </p>
                  </Show>
                  <Show when={c().occupe}>
                    <p class="code-copie-dit small" role="status">{tr("{nom} y travaille : attends la fin de son tour pour agir.", { nom: c().nom })}</p>
                  </Show>
                  <Show when={!ctx.seule()}>
                    <div class="code-copie-gestes">
                      <Show when={c().fichiers.length > 0}>
                        <button
                          class="court primary"
                          disabled={bloque()}
                          title={tr("Fait entrer tout ce travail dans le projet")}
                          onClick={() => faire(() => reprendre(c(), null, c().sceau))}
                        >{tr("Tout reprendre")}</button>
                      </Show>
                      <Show when={c().retard > 0}>
                        <button
                          class="court"
                          disabled={bloque()}
                          title={tr("Apporte dans la copie ce qui a changé dans le projet")}
                          onClick={() => mettreAJour(c())}
                        >{tr("Mettre à jour")}</button>
                      </Show>
                      <button
                        class="icon"
                        aria-label={tr("Effacer la copie")}
                        title={tr("Effacer la copie")}
                        disabled={bloque()}
                        onClick={() => (c().fichiers.length > 0 || c().probleme ? setAEffacer(c()) : void effacer(c()))}
                      >
                        <Icone nom="supprimer" taille={16} />
                      </button>
                    </div>
                  </Show>
                </Show>
              </div>
            );
          }}
        </For>
      </Show>
      <Show when={aEffacer()} keyed>
        {(c) => (
          <Portal>
            <Modal
              title={elide(c.nom) ? tr("Effacer la copie d'{nom} ?", { nom: c.nom }) : tr("Effacer la copie de {nom} ?", { nom: c.nom })}
              onClose={() => setAEffacer(null)}
              pied={
                <>
                  <button autofocus onClick={() => setAEffacer(null)}>{tr("Annuler")}</button>
                  <button class="danger" onClick={() => (setAEffacer(null), void effacer(c))}>{tr("Effacer")}</button>
                </>
              }
            >
              <p class="doc-suppression">
                {tr("Son travail qui n'est pas repris dans le projet est perdu.")}{" "}
                {c.vivant && tr("Au prochain message, l'agent repart d'une copie neuve.")}
              </p>
            </Modal>
          </Portal>
        )}
      </Show>
    </div>
  );
}
