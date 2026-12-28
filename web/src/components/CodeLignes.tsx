// Le pied d'un fichier ou d'une différence (docs/code.md § 3) : les lignes
// choisies se citent dans le fil ou se commentent à un agent.

import { Show, createSignal, onMount } from "solid-js";

import { champGarde } from "../brouillons";
import { type Auteur, auteurDe, citer, compteLignes, destinataire } from "../code";
import { FIL } from "../chat";
import { type Plage, liaisonDe } from "../liaisonCode";
import { Choix } from "./Champs";
import type { ContexteEdition } from "./CodeVue";
import Icone from "./Icone";
import { tr } from "../langues/langue";

export default function CodeLignes(props: {
  ctx: ContexteEdition;
  chemin: string;
  /** Le texte dont viennent les lignes. */
  texte: string;
  choix: Plage | null;
  /** Le dernier à avoir changé le fichier. */
  dernier: Auteur | null;
}) {
  const { ctx } = props;
  /** Les lignes que l'humain commente : elles ne bougent plus tant qu'il écrit. */
  const [commente, setCommente] = createSignal<Plage | null>(null);
  const parler = () => !ctx.seule() && ctx.agents().length > 0;
  const citerIci = () => {
    const p = props.choix!;
    liaisonDe(ctx.sync).citer(citer(props.chemin, props.texte, p.de, p.a));
  };
  return (
    <footer class="code-pied small">
      <Show
        when={commente()}
        keyed
        fallback={
          <Show
            when={props.choix}
            fallback={
              <>
                <Show when={props.dernier}>
                  {(d) => <span class="code-dernier">{tr("Dernier changement : {auteur}", { auteur: auteurDe(d()) })}</span>}
                </Show>
                <Show when={ctx.habit ? !ctx.seule() : parler()}>
                  <span class="code-indice">
                    {ctx.habit ? tr("Choisis un passage pour l'annoter ou le citer.") : tr("Choisis des lignes pour les citer ou les commenter.")}
                  </span>
                </Show>
              </>
            }
          >
            {(p) => (
              <>
                <span class="mono">{compteLignes(p().de, p().a)}</span>
                <span class="code-pied-gestes">
                  <Show when={parler()}>
                    <button class="court" onClick={citerIci}>
                      <Icone nom="citer" taille={14} />
                      {tr("Citer dans le fil")}
                    </button>
                  </Show>
                  <Show
                    when={ctx.habit}
                    fallback={
                      <Show when={parler()}>
                        <button class="court" onClick={() => setCommente({ ...p() })}>
                          <Icone nom="fil" taille={14} />
                          {tr("Commenter")}
                        </button>
                      </Show>
                    }
                  >
                    {(h) => (
                      <Show when={!ctx.seule()}>
                        <button class="court" onClick={() => h().annoter({ ...p() }, citer(props.chemin, props.texte, p().de, p().a).text)}>
                          <Icone nom="crayon" taille={14} />
                          {tr("Annoter")}
                        </button>
                      </Show>
                    )}
                  </Show>
                </span>
              </>
            )}
          </Show>
        }
      >
        {(p) => (
          <MotAUnAgent
            ctx={ctx}
            nom={`commentaire.${ctx.sync.projectId}.${props.chemin}`}
            titre={compteLignes(p.de, p.a)}
            invite={tr("Pourquoi pas une boucle ici ?")}
            envoyer={tr("Commenter")}
            obligatoire
            agent={destinataire(props.dernier, ctx.agents())}
            onFermer={() => setCommente(null)}
            onEnvoyer={async (mot, agent) => {
              const nom = ctx.agents().find((a) => a.id === agent)!.name;
              if (!ctx.sync.say(`@${nom} ${mot}`, FIL, [citer(props.chemin, props.texte, p.de, p.a)]))
                throw new Error(tr("Pas envoyé : la connexion est coupée. Ton mot reste ici."));
              ctx.dire(tr("Envoyé à {nom}, dans le fil.", { nom }));
            }}
          />
        )}
      </Show>
    </footer>
  );
}

/** Un mot pour un agent : le texte, à qui, envoyer. */
export function MotAUnAgent(props: {
  ctx: ContexteEdition;
  /** Sous quel nom garder le mot en cours. */
  nom: string;
  titre: string;
  invite: string;
  envoyer: string;
  /** Sans mot, il n'y a rien à envoyer. */
  obligatoire?: boolean;
  agent: string;
  onEnvoyer: (mot: string, agent: string) => Promise<void>;
  onFermer: () => void;
}) {
  const [mot, setMot] = champGarde(props.nom);
  const [agent, setAgent] = createSignal(props.agent);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  let champ!: HTMLTextAreaElement;
  onMount(() => champ.focus({ preventScroll: true }));
  const pret = () => !occupe() && (!props.obligatoire || !!mot().trim());
  const envoyer = async () => {
    if (!pret()) return;
    setOccupe(true);
    setErreur(null);
    try {
      await props.onEnvoyer(mot().trim(), agent());
      setMot("");
      props.onFermer();
    } catch (e) {
      setErreur((e as Error).message);
    }
    setOccupe(false);
  };
  return (
    <form class="code-mot" aria-label={props.titre} onSubmit={(e) => (e.preventDefault(), void envoyer())}>
      <span class="mono">{props.titre}</span>
      <textarea
        ref={champ}
        aria-label={tr("Ton mot")}
        rows={2}
        placeholder={props.invite}
        value={mot()}
        onInput={(e) => setMot(e.currentTarget.value)}
        on:keydown={(e: KeyboardEvent) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            props.onFermer();
          } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            void envoyer();
          }
        }}
      />
      <div class="code-mot-pied">
        <Show
          when={props.ctx.agents().length > 1}
          fallback={<span>{tr("à {nom}||destinataire", { nom: props.ctx.agents().find((a) => a.id === agent())?.name })}</span>}
        >
          <Choix
            label={tr("À quel agent")}
            valeur={agent()}
            options={props.ctx.agents().map((a) => ({ valeur: a.id, libelle: tr("à {nom}||destinataire", { nom: a.name }) }))}
            onChange={setAgent}
          />
        </Show>
        <span class="code-pied-gestes">
          <button class="court" type="button" onClick={props.onFermer}>{tr("Annuler")}</button>
          <button class="court primary" type="submit" disabled={!pret()}>
            {props.envoyer}
          </button>
        </span>
      </div>
      <Show when={erreur()}>
        <p class="error" role="alert">
          {erreur()}
        </p>
      </Show>
    </form>
  );
}
