// La carte Terminal (docs/terminal.md) : un shell pour l'humain, dans le
// conteneur du projet, celui d'un agent, ou sur le PC s'il l'a permis. Le moteur
// garde le terminal : recharger la page le retrouve.

import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { For, type JSX, Match, Show, Switch, createEffect, createResource, createSignal, on, onCleanup, onMount } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";
import { doigt } from "../ecran";
import type { ProjectSync } from "../sync";
import {
  COULEURS,
  type EtatTerminal,
  type Lieu,
  TOUCHES,
  direTerminal,
  estReponse,
  gesteTouche,
  redresser,
  suivreTerminal,
  urlTerminal,
} from "../terminal";
import ActionsCarte, { type PropsActions } from "./ActionsCarte";
import { Confirmer } from "./Champs";
import Icone from "./Icone";
import "../terminal.css";

/** Le temps que la carte se montre, et dise sa vraie taille. */
const DEPART = { cols: 80, rows: 24 };

/** Les couleurs du thème courant, résolues : xterm ne lit pas les variables. */
function couleurs(racine: HTMLElement) {
  const sonde = racine.appendChild(document.createElement("i"));
  const lire = (jeton: string) => {
    sonde.style.color = `var(${jeton})`;
    return getComputedStyle(sonde).color;
  };
  const lues = Object.fromEntries(Object.entries(COULEURS).map(([nom, jeton]) => [nom, lire(jeton)]));
  sonde.style.color = "var(--accent-wash)";
  const choix = getComputedStyle(sonde).color;
  sonde.remove();
  return { ...lues, selectionBackground: choix };
}

export default function TerminalVue(
  props: PropsActions & { sync: ProjectSync; id: string; entete: (actions: JSX.Element) => JSX.Element },
) {
  const { sync } = props;
  const [terminal, setTerminal] = createSignal<EtatTerminal | null | undefined>(undefined);
  const [liee, setLiee] = createSignal(true);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const [accord, setAccord] = createSignal(false);
  let racine!: HTMLDivElement;
  let cadre!: HTMLDivElement;

  const xterm = new Terminal({
    cursorBlink: !matchMedia("(prefers-reduced-motion: reduce)").matches,
    fontFamily: "'JetBrains Mono Variable', ui-monospace, monospace",
    fontSize: 13,
    lineHeight: 1.2,
    scrollback: 5000,
    minimumContrastRatio: 4.5,
    screenReaderMode: true,
  });
  const ajuster = new FitAddon();
  xterm.loadAddon(ajuster);

  // Un passé rejoué contient les questions des vieux programmes : y répondre
  // taperait du charabia dans le shell. Ce que l'humain tape attend, lui.
  let passe = true;
  let attente: string[] = [];
  const lien = suivreTerminal(urlTerminal(sync.projectId, props.id), {
    etat: setTerminal,
    rejoue: () => {
      passe = true;
      xterm.reset();
    },
    direct: () =>
      xterm.write("", () => {
        passe = false;
        lien.tailler(xterm);
        if (attente.length > 0) lien.taper(attente.join(""));
        attente = [];
      }),
    sortie: (octets) => xterm.write(octets),
    liee: setLiee,
  });
  xterm.onData((texte) => {
    if (!passe) lien.taper(texte);
    else if (!estReponse(texte)) attente.push(texte);
  });
  xterm.onBinary((texte) => !passe && lien.octets(texte));
  xterm.onResize((t) => lien.tailler(t));

  const montre = () => !!terminal() && terminal()!.phase !== "fini";
  const caler = () => cadre.clientWidth > 0 && cadre.clientHeight > 0 && ajuster.fit();
  const copier = async () => {
    try {
      await navigator.clipboard.writeText(xterm.getSelection());
    } catch {
      setErreur("Le navigateur refuse l'accès au presse-papiers.");
    }
  };
  const coller = async () => {
    try {
      xterm.paste(await navigator.clipboard.readText());
      xterm.focus();
    } catch {
      setErreur("Le navigateur refuse l'accès au presse-papiers : appuie longuement sur le terminal, ou Ctrl+V.");
    }
  };

  xterm.attachCustomKeyEventHandler((e) => {
    if (e.type !== "keydown") return true;
    const geste = gesteTouche(e, xterm.hasSelection());
    if (geste === "shell") return true;
    if (geste === "copier") {
      e.preventDefault();
      if (xterm.hasSelection()) void copier();
    }
    if (geste === "sortir") {
      e.preventDefault();
      racine.focus({ preventScroll: true });
    }
    // « coller » : le navigateur colle lui-même dans le champ du terminal.
    return false;
  });

  /** xterm compte en pixels à lui : sur un canevas réduit ou grossi, la souris
   * tomberait à côté. Le geste est refait à la place qu'il attend. */
  const refaits = new WeakSet<Event>();
  let tenue = false;
  const refaire = (e: MouseEvent) => {
    if (refaits.has(e)) return;
    const dedans = e.target instanceof Node && cadre.contains(e.target);
    if (e.type === "mousedown") tenue = dedans;
    if (!dedans && !tenue) return;
    const ecran = cadre.querySelector<HTMLElement>(".xterm-screen");
    const boite = ecran?.getBoundingClientRect();
    const echelle = boite && ecran!.offsetWidth ? boite.width / ecran!.offsetWidth : 1;
    if (e.type === "mouseup") tenue = false;
    if (Math.abs(echelle - 1) < 0.01) return;
    e.stopImmediatePropagation();
    const refait = new MouseEvent(e.type, {
      bubbles: true,
      cancelable: true,
      view: window,
      detail: e.detail,
      button: e.button,
      buttons: e.buttons,
      ctrlKey: e.ctrlKey,
      shiftKey: e.shiftKey,
      altKey: e.altKey,
      metaKey: e.metaKey,
      clientX: redresser(e.clientX, boite!.left, echelle),
      clientY: redresser(e.clientY, boite!.top, echelle),
    });
    refaits.add(refait);
    if (!(e.target ?? document).dispatchEvent(refait)) e.preventDefault();
  };
  const SOURIS = ["mousedown", "mousemove", "mouseup"] as const;

  onMount(() => {
    xterm.options.theme = couleurs(racine);
    xterm.open(cadre);
    xterm.textarea?.setAttribute("aria-label", "Terminal ; Maj+Échap rend le clavier");
    const taille = new ResizeObserver(caler);
    taille.observe(cadre);
    // La police arrive après : les colonnes se comptent avec elle.
    void document.fonts?.load("13px 'JetBrains Mono Variable'").then(() => {
      xterm.options.fontFamily = "'JetBrains Mono Variable', monospace";
      caler();
    });
    const theme = new MutationObserver(() => (xterm.options.theme = couleurs(racine)));
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-accent", "style"] });
    const sombre = matchMedia("(prefers-color-scheme: dark)");
    const surSombre = () => (xterm.options.theme = couleurs(racine));
    sombre.addEventListener("change", surSombre);
    for (const s of SOURIS) window.addEventListener(s, refaire, true);
    onCleanup(() => {
      taille.disconnect();
      theme.disconnect();
      sombre.removeEventListener("change", surSombre);
      for (const s of SOURIS) window.removeEventListener(s, refaire, true);
    });
  });
  onCleanup(() => {
    lien.fermer();
    xterm.dispose();
  });

  // ---- Ouvrir et fermer ---------------------------------------------------------

  const ferme = () => terminal() !== undefined && !montre();
  const [lieux, { refetch }] = createResource(ferme, (oui) => (oui ? api.terminal.lieux(sync.projectId, props.id) : undefined));
  const faire = async (geste: () => Promise<unknown>) => {
    setOccupe(true);
    setErreur(null);
    try {
      await geste();
    } catch (e) {
      setErreur(errorText(e));
    }
    setOccupe(false);
  };
  // Prêt à écrire dès qu'il se montre ; au doigt, le clavier couvrirait tout.
  let prendre = false;
  const ouvrir = (lieu: Lieu) =>
    faire(async () => {
      prendre = !doigt();
      await api.terminal.ouvrir(sync.projectId, props.id, { lieu, accord: lieu.sorte === "pc", ...DEPART });
      setAccord(false);
    });
  const paraitre = () => {
    caler();
    if (prendre) xterm.focus();
    prendre = false;
  };
  createEffect(on(montre, (oui) => oui && queueMicrotask(paraitre)));

  const Choix = () => (
    <div class="terminal-choix">
      <Show when={!sync.readOnly()} fallback={<p>Le projet est en lecture seule : aucun terminal ne s'y ouvre.</p>}>
        <Switch>
          <Match when={lieux.error}>
            <p>{errorText(lieux.error)}</p>
            <button class="petit" onClick={() => void refetch()}>
              Réessayer
            </button>
          </Match>
          <Match when={accord()}>
            <p>
              <strong>Ouvrir un terminal sur ce PC ?</strong>
            </p>
            <p class="small">Ce que tu y tapes a tous tes droits : tes fichiers, tes comptes, tes programmes. Aucun conteneur ne le retient.</p>
            <div class="terminal-gestes">
              <button class="danger" disabled={occupe()} onClick={() => void ouvrir({ sorte: "pc" })}>
                Ouvrir sur ce PC
              </button>
              <button onClick={() => setAccord(false)}>Annuler</button>
            </div>
          </Match>
          <Match when={lieux.latest}>
            {(l) => (
              <>
                <p>{l().conteneur || l().agents.length > 0 || l().pc ? "Où ouvrir un terminal ?" : "Aucun endroit où ouvrir un terminal."}</p>
                <div class="terminal-gestes">
                  <Show when={l().conteneur}>
                    <button class="primary" disabled={occupe()} onClick={() => void ouvrir({ sorte: "projet" })}>
                      Conteneur du projet
                    </button>
                  </Show>
                  <For each={l().agents}>
                    {(a) => (
                      <button disabled={occupe()} onClick={() => void ouvrir({ sorte: "agent", id: a.id })}>
                        Conteneur de {a.nom}
                      </button>
                    )}
                  </For>
                  <Show when={l().pc}>
                    <button disabled={occupe()} onClick={() => setAccord(true)}>
                      Sur ce PC…
                    </button>
                  </Show>
                </div>
                <Show when={!l().conteneur}>
                  <p class="small">{l().raison ?? "Les conteneurs sont coupés dans les réglages de ce projet."}</p>
                </Show>
                <Show when={!l().pc}>
                  <p class="small">Pour un terminal hors conteneur : Réglages, « Code et terminal ».</p>
                </Show>
              </>
            )}
          </Match>
        </Switch>
      </Show>
    </div>
  );

  const sans = (e: Event) => e.stopPropagation();
  return (
    <>
      {props.entete(
        <ActionsCarte
          onReglages={props.onReglages}
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div class="carte-corps terminal-carte" ref={racine} tabindex="-1" onPointerDown={sans}>
        <Show when={terminal() || !liee()}>
          <div class="terminal-barre">
            <span class="terminal-ou" classList={{ pc: montre() && terminal()?.lieu.sorte === "pc", fini: !montre() }} role="status">
              {liee() ? direTerminal(terminal()!) : "Reconnexion…"}
            </span>
            <Show when={montre()}>
              <button class="icon" aria-label="Copier le texte choisi" title="Copier le texte choisi (Ctrl+C)" onClick={() => void copier()}>
                <Icone nom="copier" taille={16} />
              </button>
              <button class="petit discret" onClick={() => void coller()}>
                Coller
              </button>
              <Confirmer
                nom="Fermer"
                titre="Fermer ce terminal"
                confirme="Fermer et tout arrêter"
                disabled={occupe()}
                onOui={() => void faire(() => api.terminal.fermer(sync.projectId, props.id))}
              />
            </Show>
          </div>
        </Show>
        <Show when={erreur()}>
          <p class="carte-erreurs small" role="alert">
            {erreur()}
          </p>
        </Show>
        <div
          class="terminal-cadre"
          classList={{ repos: terminal()?.phase === "fini" }}
          hidden={!terminal()}
          ref={cadre}
          on:keydown={sans}
          on:wheel={(e) => !e.ctrlKey && e.stopPropagation()}
        />
        <Show when={ferme()}>
          <Choix />
        </Show>
        <Show when={doigt() && terminal()?.phase === "ouvert"}>
          <div class="terminal-touches" role="group" aria-label="Touches du terminal">
            <For each={TOUCHES}>
              {(t) => (
                <button
                  aria-label={t.titre}
                  onPointerDown={(e) => e.preventDefault()}
                  onClick={() => lien.taper(t.envoi)}
                >
                  {t.nom}
                </button>
              )}
            </For>
          </div>
        </Show>
      </div>
    </>
  );
}
