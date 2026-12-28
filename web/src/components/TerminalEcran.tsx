// Un terminal du moteur dans la page : la barre, l'écran et, au doigt, les
// touches qui manquent au clavier. La carte Terminal (TerminalVue.tsx) et la
// connexion d'un harness (HarnessConnexion.tsx) s'en servent (docs/terminal.md).

import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { For, type JSX, Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";

import { doigt } from "../ecran";
import { COULEURS, type EtatTerminal, TOUCHES, direTerminal, estReponse, gesteTouche, redresser, suivreTerminal } from "../terminal";
import { Confirmer } from "./Champs";
import Icone from "./Icone";
import "../terminal.css";
import { tr } from "../langues/langue";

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

export default function TerminalEcran(props: {
  /** Où le joindre (`urlTerminal`…). */
  url: string;
  /** Son état à chaque changement ; `null` : il n'y en a pas. */
  onEtat: (t: EtatTerminal | null) => void;
  occupe: boolean;
  onFermer: () => void;
  erreur: string | null;
  onErreur: (texte: string) => void;
  /** Vrai une fois : il prend le clavier dès qu'il se montre. */
  prendre?: () => boolean;
  /** À l'ouverture, puis après chaque sortie affichée. */
  onSortie?: (xterm: Terminal) => void;
  class?: string;
  /** Sous l'écran : quoi faire quand il est fermé. */
  children?: JSX.Element;
}) {
  const [terminal, setTerminal] = createSignal<EtatTerminal | null | undefined>(undefined);
  const [liee, setLiee] = createSignal(true);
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
  const lien = suivreTerminal(props.url, {
    etat: (t) => {
      setTerminal(t);
      props.onEtat(t);
    },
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
    sortie: (octets) => xterm.write(octets, () => props.onSortie?.(xterm)),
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
      props.onErreur(tr("Le navigateur refuse l'accès au presse-papiers."));
    }
  };
  const coller = async () => {
    try {
      xterm.paste(await navigator.clipboard.readText());
      xterm.focus();
    } catch {
      props.onErreur(tr("Le navigateur refuse l'accès au presse-papiers : appuie longuement sur le terminal, ou Ctrl+V."));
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
    xterm.textarea?.setAttribute("aria-label", tr("Terminal ; Maj+Échap rend le clavier"));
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

  const paraitre = () => {
    caler();
    if (props.prendre?.()) xterm.focus();
  };
  createEffect(on(montre, (oui) => oui && queueMicrotask(paraitre)));

  const sans = (e: Event) => e.stopPropagation();
  return (
    <div class={`terminal-carte ${props.class ?? ""}`} ref={racine} tabindex="-1" onPointerDown={sans}>
      <Show when={terminal() || !liee()}>
        <div class="terminal-barre">
          <span class="terminal-ou" classList={{ pc: montre() && terminal()?.lieu.sorte === "pc", fini: !montre() }} role="status">
            {liee() ? direTerminal(terminal()!) : tr("Reconnexion…")}
          </span>
          <Show when={montre()}>
            <button class="icon" aria-label={tr("Copier le texte choisi")} title={tr("Copier le texte choisi (Ctrl+C)")} onClick={() => void copier()}>
              <Icone nom="copier" taille={16} />
            </button>
            <button class="petit discret" onClick={() => void coller()}>{tr("Coller")}</button>
            <Confirmer
              nom={tr("Fermer")}
              titre={tr("Fermer ce terminal")}
              confirme={tr("Fermer et tout arrêter")}
              disabled={props.occupe}
              onOui={props.onFermer}
            />
          </Show>
        </div>
      </Show>
      <Show when={props.erreur}>
        <p class="carte-erreurs small" role="alert">
          {props.erreur}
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
      {props.children}
      <Show when={doigt() && terminal()?.phase === "ouvert"}>
        <div class="terminal-touches" role="group" aria-label={tr("Touches du terminal")}>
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
  );
}
