// Une méthode ouverte : la lire, la changer, la couper, la copier, revoir ses
// versions, la retirer. Venue d'ailleurs, elle se montre telle qu'elle est
// écrite, avant d'être acceptée (docs/methodes.md § 2 et 6).

import { For, Match, Show, Switch, createEffect, createSignal, on } from "solid-js";

import { champGarde } from "../../brouillons";
import { dejaPris, introuvable } from "../../codeApi";
import { liaisonDe } from "../../liaisonCode";
import {
  type EtatMethodes,
  type Methode,
  type MethodeEntiere,
  SOURCES,
  brouillonDe,
  cheminDe,
  cleBrouillon,
  cleDe,
  copiesPossibles,
  lireBrouillon,
  parCle,
  phraseUsage,
  phraseVersion,
  remplacante,
} from "../../methodes";
import type { MethodesApi } from "../../methodesApi";
import type { ProjectSync } from "../../sync";
import { Echec } from "../CodeDifference";
import Icone from "../Icone";
import Markdown from "../Markdown";
import { Rien } from "../fichier/Outils";
import Depliant from "./Depliant";
import Editeur from "./Editeur";
import { Marques } from "./Liste";

export default function Detail(props: {
  sync: ProjectSync;
  api: MethodesApi;
  cle: string;
  etat: EtatMethodes;
  /** Change quand il faut relire. */
  annonce: number;
  edition: boolean;
  onEdition: (oui: boolean) => void;
  onRetour: () => void;
  onOuvrir: (cle: string) => void;
  onEnregistree: (m: MethodeEntiere) => void;
  onVoir: (m: MethodeEntiere) => void;
  faire: (f: () => Promise<unknown>) => Promise<void>;
  onRetirer: (m: Methode) => void;
  onRemettre: (m: Methode, version: string) => void;
}) {
  const { api, cle } = props;
  const { source, nom } = parCle(cle)!;
  const seule = () => props.sync.readOnly();
  const [methode, setMethode] = createSignal<MethodeEntiere | null>(null);
  /** Elle a changé pendant qu'on la relisait : rien ne s'accepte sans être lu. */
  const [changee, setChangee] = createSignal<MethodeEntiere | null>(null);
  const [panne, setPanne] = createSignal<{ texte: string; partie: boolean } | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const montrer = (m: MethodeEntiere) => {
    setChangee(null);
    setPanne(null);
    setMethode(m);
  };
  let demande = 0;
  const lire = async () => {
    const n = ++demande;
    try {
      const m = await api.lire(source, nom);
      if (n !== demande) return;
      const avant = methode();
      if (avant?.aRelire && avant.empreinte !== m.empreinte) {
        setPanne(null);
        setChangee(m);
      } else montrer(m);
    } catch (e) {
      if (n === demande) setPanne({ texte: (e as Error).message, partie: introuvable(e) });
    }
  };
  createEffect(on(() => props.annonce, () => void lire()));

  const faire = async (f: () => Promise<unknown>) => {
    setOccupe(true);
    await props.faire(f);
    setOccupe(false);
  };
  const accepter = (m: MethodeEntiere) =>
    faire(async () => {
      try {
        montrer(await api.accepter(source, nom, m.empreinte));
      } catch (e) {
        // Changée à l'instant : la relecture qui suit le dit, et la montre.
        if (!dejaPris(e)) throw e;
      }
    });
  const copier = (vers: "projet" | "commun") =>
    faire(async () => {
      const copie = await api.copier(source, nom, vers);
      props.onOuvrir(cleDe(copie));
    });

  // Un texte pas enregistré se retrouve, même si la méthode est partie depuis.
  const depart = () => {
    const m = methode();
    if (m && !m.aRelire && !m.probleme) return brouillonDe(m);
    const [garde] = champGarde(cleBrouillon(props.sync.projectId, cle));
    return lireBrouillon(garde());
  };

  return (
    <Show
      when={props.edition && depart()}
      fallback={
        <>
          <header class="code-tete">
            <button class="icon" aria-label="Toutes les méthodes" title="Toutes les méthodes" onClick={props.onRetour}>
              <Icone nom="retour" taille={16} />
            </button>
            <span class="code-titre">
              <strong>{nom}</strong>
              <span class="muted small">{SOURCES.find((s) => s.source === source)!.une}</span>
            </span>
            <Show when={methode()}>{(m) => <Marques m={m()} />}</Show>
          </header>
          <Switch fallback={<p class="code-attente">Chargement…</p>}>
            <Match when={panne()}>
              {(p) => (
                <Show when={p().partie} fallback={<Echec texte={p().texte} onReessayer={() => void lire()} />}>
                  <Rien icone="journal" titre="Cette méthode n'est plus là.">
                    <p>Elle a été retirée, ou a changé de nom.</p>
                    <button class="court" onClick={props.onRetour}>
                      Toutes les méthodes
                    </button>
                  </Rien>
                </Show>
              )}
            </Match>
            <Match when={methode()}>{(m) => <Corps m={m()} />}</Match>
          </Switch>
        </>
      }
    >
      <Editeur
        api={api}
        projet={props.sync.projectId}
        cle={cle}
        depart={depart()!}
        etat={props.etat}
        onEnregistree={props.onEnregistree}
        onVoir={props.onVoir}
        onAbandon={() => (props.onEdition(false), void lire())}
      />
    </Show>
  );

  function Corps(p: { m: MethodeEntiere }) {
    const m = () => p.m;
    const autre = () => remplacante(m(), props.etat.methodes);
    const aAccepter = () => m().aRelire && !m().probleme;
    return (
      <div class="meth-page">
        <Show when={m().probleme}>
          {(raison) => (
            <div class="meth-encart" data-ton="danger">
              <p>
                <strong>Binome n'arrive pas à la lire.</strong> {raison()}
              </p>
              <Show when={source === "projet"}>
                <button class="court" onClick={() => liaisonDe(props.sync).ouvrir(cheminDe(nom, "SKILL.md"))}>
                  Ouvrir son fichier
                </button>
              </Show>
            </div>
          )}
        </Show>
        <Show when={aAccepter()}>
          <div class="meth-encart" data-ton="attention">
            <p>
              <strong>Écrite sans passer par Binome.</strong> Lis-la en entier, et chacun de ses fichiers : une fois acceptée, les agents la suivront.
            </p>
            <Show
              when={!changee()}
              fallback={
                <>
                  <p role="alert">Elle a changé pendant que tu lisais.</p>
                  <button class="court primary" onClick={() => montrer(changee()!)}>
                    Lire la nouvelle
                  </button>
                </>
              }
            >
              <Show when={!seule()}>
                <button class="court primary" disabled={occupe()} onClick={() => void accepter(m())}>
                  Accepter
                </button>
              </Show>
            </Show>
          </div>
        </Show>
        <Show when={autre()}>
          {(a) => (
            <div class="meth-encart">
              <p>Les agents reçoivent à sa place celle du même nom, plus proche de ce projet.</p>
              <button class="court" onClick={() => props.onOuvrir(cleDe(a()))}>
                Voir l'autre
              </button>
            </div>
          )}
        </Show>
        <Show when={!seule()}>
          <div class="meth-gestes">
            <Show when={!m().aRelire && !m().probleme && !(source === "livree" && m().remplacee)}>
              <button
                class="court"
                title={source === "livree" ? "Ta version vaudra pour ce projet ; celle de Binome reste" : source === "commun" ? "Elle change pour tous les projets" : undefined}
                onClick={() => props.onEdition(true)}
              >
                <Icone nom="crayon" taille={14} />
                {source === "livree" ? "Modifier pour ce projet" : "Modifier"}
              </button>
            </Show>
            <Show when={m().coupee || (!m().aRelire && !m().probleme)}>
              <button
                class="court"
                disabled={occupe()}
                title={m().coupee ? "Les agents de ce projet la recevront de nouveau" : "Les agents de ce projet ne la recevront plus ; elle reste ici"}
                onClick={() => void faire(() => api.couper(source, nom, !m().coupee))}
              >
                {m().coupee ? "Rallumer" : "Couper"}
              </button>
            </Show>
            <For each={copiesPossibles(m(), props.etat.methodes)}>
              {(vers) => (
                <button class="court" disabled={occupe()} onClick={() => void copier(vers)}>
                  {vers === "projet" ? "Copier dans ce projet" : "Copier pour tous les projets"}
                </button>
              )}
            </For>
            <Show when={source !== "livree"}>
              <button class="court" disabled={occupe()} onClick={() => props.onRetirer(m())}>
                {source === "commun" ? "Retirer de tous les projets" : "Retirer"}
              </button>
            </Show>
          </div>
        </Show>
        <Show when={!m().probleme}>
          <p class="meth-description">{m().description}</p>
          <dl class="meth-infos">
            <Show when={m().mots.length > 0}>
              <dt>Quand on dit</dt>
              <dd>{m().mots.join(", ")}</dd>
            </Show>
            <Show when={m().outils.length > 0}>
              <dt>Avec l'outil</dt>
              <dd>
                {m().outils.map((o) => props.etat.outils.find((x) => x.nom === o)?.libelle ?? o).join(", ")}
                {m().rigueur === "rappeler" ? " : son texte suit la réponse" : " : son nom est proposé"}
              </dd>
            </Show>
            <dt>Usage</dt>
            <dd>{phraseUsage(m(), Date.now())}</dd>
          </dl>
        </Show>
        {/* Pas encore relue : le fichier tel qu'il est écrit, en-tête, liens et balises compris. */}
        <Show
          when={m().aRelire || m().probleme}
          fallback={
            <div class="meth-texte">
              <Markdown text={m().texte} />
            </div>
          }
        >
          <Show when={m().brut}>
            <pre class="meth-brut" tabindex="0" aria-label="Son fichier SKILL.md">{m().brut}</pre>
          </Show>
        </Show>
        <Show when={m().fichiers.length > 0}>
          <section aria-label="Ses fichiers">
            <h4 class="etiquette">Ses fichiers</h4>
            <ul class="meth-depliants" role="list">
              {/* Le dossier a changé : ce qu'on en avait lu ne vaut plus. */}
              <Show when={m().empreinte} keyed>
                <For each={m().fichiers}>{(f) => <Depliant titre={f} mono lire={() => api.fichier(source, nom, f)} />}</For>
              </Show>
            </ul>
          </section>
        </Show>
        {/* Remettre un texte ne dit rien des fichiers changés ailleurs : relire d'abord. */}
        <Show when={!m().aRelire && m().versions.length > 0}>
          <section aria-label="Versions d'avant">
            <h4 class="etiquette">Versions d'avant</h4>
            <ul class="meth-depliants" role="list">
              <For each={m().versions.map((v) => v.id)}>
                {(id) => {
                  const dit = phraseVersion(m().versions.find((v) => v.id === id)!, Date.now());
                  return (
                    <Depliant titre={dit} lire={() => api.version(source, nom, id)}>
                      <Show when={!seule()}>
                        <button class="court" aria-label={`Remettre la version de ${dit}`} onClick={() => props.onRemettre(m(), id)}>
                          Remettre
                        </button>
                      </Show>
                    </Depliant>
                  );
                }}
              </For>
            </ul>
          </section>
        </Show>
      </div>
    );
  }
}
