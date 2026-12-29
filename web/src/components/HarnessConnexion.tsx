// Le compte d'un harness, dans sa fiche : son état, et le parcours normal du
// harness, ouvert dans un terminal du serveur (docs/harness-serveur.md § 4).

import type { Terminal } from "@xterm/xterm";
import { For, Match, Show, Suspense, Switch, createSignal, createUniqueId, lazy } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";
import { doigt } from "../ecran";
import { type HarnessConnu, adresses, codeMontre, direCompte, direFin, site, texteEcran, urlConnexion } from "../harness";
import type { EtatTerminal } from "../terminal";
import BoutonCopier from "./BoutonCopier";
import "../harness.css";
import { fragments, tr } from "../langues/langue";

// xterm pèse lourd : il ne se charge qu'avec la première connexion.
const TerminalEcran = lazy(() => import("./TerminalEcran"));

/** Avant que la page dise sa vraie taille. */
const DEPART = { cols: 80, rows: 24 };

/** L'état du compte, et de quoi se connecter. `peut` : cet appareil en a le droit. */
export default function CompteHarness(props: { h: HarnessConnu; peut: boolean; relire: () => unknown }) {
  const [demande, setDemande] = createSignal(false);
  // Une connexion ouverte se retrouve, page rechargée comprise.
  const ouvert = () => props.peut && (demande() || props.h.connexion);
  const connecte = () => props.h.compte === "connecte";
  return (
    <div class="fiche-compte">
      <div class="compte-ligne">
        <span class="compte-etat" classList={{ connecte: connecte() }} role="status">
          {direCompte(props.h)}
        </span>
        <Show when={props.peut && !ouvert()}>
          <button
            class="petit"
            classList={{ primary: props.h.compte === "nonConnecte", discret: connecte() }}
            aria-label={`${connecte() ? tr("Changer de compte") : tr("Se connecter")} : ${props.h.nom}`}
            onClick={() => setDemande(true)}
          >
            {connecte() ? tr("Changer de compte") : tr("Se connecter")}
          </button>
        </Show>
      </div>
      <Show when={props.h.masqueePar}>
        {(chemin) => (
          <p class="groupe-avertissement">
            {fragments(
              tr("Une autre copie passe avant celle que Binome vient d'installer : <code>{chemin}</code>. C'est elle qui sera lancée ; la retirer pour employer la nouvelle.", { chemin: chemin() }),
            ).map((f) => (f.balise ? <span class="mono">{f.texte}</span> : f.texte))}
          </p>
        )}
      </Show>
      <Show when={ouvert()}>
        <Connexion h={props.h} relire={props.relire} onFini={() => setDemande(false)} />
      </Show>
    </div>
  );
}

function Connexion(props: { h: HarnessConnu; relire: () => unknown; onFini: () => void }) {
  const groupe = createUniqueId();
  // Les mêmes tant que la fiche est là : relire l'état ne refait pas le choix.
  const { voies } = props.h;
  const [voie, setVoie] = createSignal(voies[0]);
  const [lancee, setLancee] = createSignal(props.h.connexion);
  const [terminal, setTerminal] = createSignal<EtatTerminal | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const [montre, setMontre] = createSignal<{ adresses: string[]; code: string | null }>({ adresses: [], code: null });
  const avant = props.h.compte;
  const vientDeSeConnecter = () => avant !== "connecte" && props.h.compte === "connecte";
  const fini = () => terminal()?.phase === "fini";
  let cadre!: HTMLDivElement;

  const faire = async (geste: () => Promise<unknown>) => {
    setOccupe(true);
    setErreur(null);
    try {
      await geste();
    } catch (e) {
      setErreur(errorText(e));
    }
    setOccupe(false);
    void props.relire();
  };
  let prendre = false;
  const ouvrir = () =>
    faire(async () => {
      prendre = !doigt();
      setMontre({ adresses: [], code: null });
      await api.harness.connecter(props.h.id, { voie: voie().id, ...DEPART });
      setLancee(true);
      cadre.scrollIntoView({ block: "nearest" });
    });
  const fermer = () => faire(() => api.harness.fermer(props.h.id));

  const etat = (t: EtatTerminal | null) => {
    const partie = terminal() && !t;
    setTerminal(t);
    void props.relire();
    // Fermée, ou le compte est connecté : il n'y a plus rien à faire ici.
    if (partie) props.onFini();
  };
  const lire = (xterm: Terminal) => {
    const texte = texteEcran(xterm.buffer.active, xterm.cols);
    setMontre({ adresses: adresses(texte), code: codeMontre(texte) });
  };

  return (
    <div class="connexion" ref={cadre}>
      <Show when={!lancee() || fini()}>
        <Show when={voies.length > 1}>
          <fieldset class="connexion-voies">
            <legend>{tr("Avec quel compte ?")}</legend>
            <For each={voies}>
              {(v) => (
                <label>
                  <input type="radio" name={groupe} checked={voie().id === v.id} onChange={() => setVoie(v)} />
                  {v.nom}
                </label>
              )}
            </For>
          </fieldset>
        </Show>
      </Show>
      <Show when={!fini()}>
        <p>{voie().explication}</p>
      </Show>
      <Show when={!lancee()}>
        <Show when={props.h.avis || props.h.note || props.h.abonnement || voie().retour}>
          <div class="connexion-savoir" classList={{ prudence: props.h.prudence }}>
            <strong>{tr("À savoir avant")}</strong>
            <For each={[props.h.avis, props.h.note, props.h.abonnement, voie().retour]}>{(t) => <Show when={t}>{<p>{t}</p>}</Show>}</For>
          </div>
        </Show>
        <p class="small muted">{tr("Le terminal est celui de {nom} : Binome n'enregistre ni ce que tu y tapes, ni ce qui s'y affiche.", { nom: props.h.nom })}</p>
      </Show>
      <Show when={lancee() && !fini()}>
        <div class="connexion-acces">
          <For each={montre().adresses}>
            {(adresse) => (
              <span>
                <a class="connexion-lien" href={adresse} target="_blank" rel="noopener noreferrer">{tr("Ouvrir {site}", { site: site(adresse) })}</a>
                <BoutonCopier texte={() => adresse} libelle={tr("Copier l'adresse")} />
              </span>
            )}
          </For>
          <Show when={voie().parcours !== "codeAColler" && montre().code}>
            {(code) => (
              <span>
                {tr("Code")} <strong class="mono">{code()}</strong>
                <BoutonCopier texte={code} libelle={tr("Copier le code")} />
              </span>
            )}
          </Show>
        </div>
      </Show>
      <Show when={lancee()}>
        <Suspense fallback={<p class="muted small">{tr("Ouverture du terminal…")}</p>}>
          <TerminalEcran
            class="connexion-terminal"
            url={urlConnexion(props.h.id)}
            onEtat={etat}
            occupe={occupe()}
            onFermer={() => void fermer()}
            erreur={erreur()}
            onErreur={setErreur}
            onSortie={lire}
            prendre={() => prendre}
          />
        </Suspense>
      </Show>
      <Show when={!lancee() && erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
      <Switch>
        <Match when={!lancee()}>
          <div class="connexion-gestes">
            <button class="primary" disabled={occupe()} onClick={() => void ouvrir()}>{tr("Ouvrir la connexion")}</button>
            <button onClick={props.onFini}>{tr("Annuler")}</button>
          </div>
        </Match>
        <Match when={fini()}>
          <p role="status">{direFin(props.h)}</p>
          <div class="connexion-gestes">
            <button class="primary" disabled={occupe()} onClick={() => void ouvrir()}>{tr("Recommencer")}</button>
            <button disabled={occupe()} onClick={() => void fermer()}>{tr("Fermer")}</button>
          </div>
        </Match>
        <Match when={vientDeSeConnecter()}>
          <p class="compte-etat connecte">{tr("Le compte est connecté : ce terminal peut se fermer.")}</p>
        </Match>
      </Switch>
    </div>
  );
}
