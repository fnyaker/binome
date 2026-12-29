// La carte Hublot (docs/hublot.md, § 5 et 6) : l'écran d'un bureau en conteneur,
// une image fixe ou en direct. L'humain peut prendre la main, puis la rendre.

import { type JSX, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";

import { api } from "../api";
import { type EtatBackend, backendEnDefaut, faireSigne, marqueBackend, suivreBackend } from "../backend";
import { errorText } from "../dossiers";
import { doigt } from "../ecran";
import { FERME, type Situation, direErreur, direMain, fautDirect, lireReglages, occupant, relierHublot, situation, urlHublot } from "../hublot/carte";
import { creerFlux } from "../hublot/flux";
import { creerMain } from "../hublot/gestes";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import ActionsCarte, { type PropsActions } from "./ActionsCarte";
import BackendCarte from "./BackendCarte";
import HublotReglages from "./HublotReglages";
import Icone from "./Icone";
import "../hublot.css";
import { tr } from "../langues/langue";

export default function HublotVue(
  props: PropsActions & { sync: ProjectSync; id: string; agents: AgentNomme[]; entete: (actions: JSX.Element) => JSX.Element },
) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  const reglages = createMemo(() => lireReglages(el()?.etat), undefined, {
    equals: (a, b) => JSON.stringify(a) === JSON.stringify(b),
  });

  const [backend, setBackend] = createSignal<EtatBackend | null>(null);
  const [etat, setEtat] = createSignal(FERME);
  const [liee, setLiee] = createSignal(true);
  const [flux, setFlux] = createSignal<ReturnType<typeof creerFlux> | null>(null);
  /** La toile montre une image de ce flux. */
  const [vue, setVue] = createSignal(false);
  const [clic, setClic] = createSignal<boolean | null>(null);
  const [visible, setVisible] = createSignal(false);
  const [occupe, setOccupe] = createSignal(false);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [voirBackend, setVoirBackend] = createSignal(false);
  const [voirReglages, setVoirReglages] = createSignal(false);
  /** Le clavier va au bureau. */
  const [tape, setTape] = createSignal(false);
  let toile!: HTMLCanvasElement;
  let clavier!: HTMLTextAreaElement;
  let scene!: HTMLDivElement;
  let boutonMain: HTMLButtonElement | undefined;

  const nomDe = (id: string) => props.agents.find((a) => a.id === id)?.name ?? tr("Un agent");
  const moi = createMemo(() => {
    const m = etat().main;
    return m?.sorte === "humain" && m.moi;
  });
  const agent = createMemo(() => occupant(etat()) !== null);
  const direct = createMemo(() =>
    fautDirect({ direct: reglages().direct, clic: clic(), visible: visible(), agent: agent(), main: moi() }),
  );
  // Ce que l'humain a arrêté ne vaut que pour ce passage de l'agent, et pour ce réglage.
  createEffect(on(agent, (oui) => !oui && reglages().direct === "agent" && setClic((c) => c || null), { defer: true }));
  createEffect(on(() => reglages().direct, () => setClic(null), { defer: true }));

  // ---- Le back-end : la carte ne le garde allumé que pendant le direct ou la main

  const suivi = suivreBackend(setBackend);
  onCleanup(sync.surBackend((carte, e) => carte === props.id && suivi.message(e)));
  void suivi.reponse(api.carte.backend(sync.projectId, props.id));
  createEffect(() => {
    if (!direct()) return;
    const signe = () => void suivi.reponse(api.carte.gesteBackend(sync.projectId, props.id, "vue"));
    onCleanup(faireSigne(signe, () => document.visibilityState === "visible"));
  });
  const allumer = async (geste: "vue" | "relancer") => {
    setErreur(null);
    setOccupe(true);
    const demande = api.carte.gesteBackend(sync.projectId, props.id, geste);
    await Promise.all([suivi.reponse(demande), demande.catch((e) => setErreur(errorText(e)))]);
    setOccupe(false);
  };

  // ---- L'image

  const actualiser = async () => {
    const f = flux();
    if (!f) return;
    setErreur(null);
    setOccupe(true);
    try {
      const image = await createImageBitmap(new Blob([await f.capturer()], { type: "image/png" }));
      if (f === flux() && !direct()) {
        [toile.width, toile.height] = [image.width, image.height];
        toile.getContext("2d", { alpha: false })?.drawImage(image, 0, 0);
        setVue(true);
      }
      image.close();
    } catch (e) {
      if (f === flux()) setErreur(direErreur(e));
    }
    setOccupe(false);
  };

  onMount(() => {
    const lien = relierHublot(urlHublot(sync.projectId, props.id), {
      etat: setEtat,
      liee: setLiee,
      erreur: setErreur,
      transport(transport) {
        setVue(false);
        setFlux(
          transport &&
            creerFlux({
              transport,
              toile,
              surImage: () => setVue(true),
              surErreur: (e) => setErreur(direErreur(e)),
              // L'écran a changé de taille : l'image fixe n'est plus la bonne.
              surEtat: (e) => {
                if (vue() && !direct() && (e.largeur !== toile.width || e.hauteur !== toile.height)) void actualiser();
              },
            }),
        );
      },
    });

    createEffect(() => (direct() ? flux()?.regarder(reglages().qualite) : flux()?.arreter()));
    // Direct coupé, une seule image, la première fois que la carte se voit.
    let essaye: unknown = null;
    createEffect(() => {
      const f = flux();
      if (!f || f === essaye || direct() || vue() || !visible()) return;
      essaye = f;
      void actualiser();
    });

    const main = creerMain({
      toile,
      clavier,
      envoyer: (d) => flux()?.envoyer(d),
      sortie: (e) => {
        if (e.key !== "Escape" || !e.shiftKey) return false;
        // Le clavier revient à la page ; la souris garde la main.
        e.preventDefault();
        e.stopPropagation();
        boutonMain?.focus();
        return true;
      },
    });
    createEffect(() => {
      // Sans image, la toile n'a pas encore la taille du bureau.
      if (!moi() || !vue()) return main.detacher();
      main.attacher();
      // Au doigt, le clavier couvrirait l'image : un bouton l'ouvre.
      if (!doigt()) clavier.focus({ preventScroll: true });
    });
    rendre = () => {
      main.detacher();
      clavier.blur();
      lien.main(false, sync.actor.name);
    };
    prendre = () => {
      setErreur(null);
      setVoirReglages(false);
      lien.main(true, sync.actor.name);
    };

    // Avec la main, la molette et le pincement vont au bureau, pas au canevas.
    const molette = (e: WheelEvent) => {
      if (!moi()) return;
      e.preventDefault();
      e.stopPropagation();
    };
    toile.addEventListener("wheel", molette, { passive: false });

    let dansLaVue = false;
    const voir = () => setVisible(dansLaVue && !document.hidden);
    const vuDe = new IntersectionObserver((l) => {
      dansLaVue = l.at(-1)!.isIntersecting;
      voir();
    });
    vuDe.observe(scene);
    document.addEventListener("visibilitychange", voir);
    const partir = () => moi() && rendre();
    window.addEventListener("pagehide", partir);
    onCleanup(() => {
      partir();
      vuDe.disconnect();
      document.removeEventListener("visibilitychange", voir);
      window.removeEventListener("pagehide", partir);
      flux()?.fermer();
      lien.fermer();
    });
  });
  let prendre = () => {};
  let rendre = () => {};

  const empeche = createMemo(() => situation(etat().ouvert, backend()));
  const pasDImage = (): Situation | null =>
    vue() ? null : { titre: direct() || occupe() ? tr("L'image arrive…") : tr("Aucune image pour l'instant.") };
  const sorte = () => {
    if (!liee()) return tr("Reconnexion…");
    if (!etat().ouvert) return tr("Fermé");
    return direct() ? tr("En direct") : tr("Image fixe");
  };
  const sans = (e: Event) => e.stopPropagation();

  return (
    <>
      {props.entete(
        <ActionsCarte
          onReglages={() => setVoirReglages(!voirReglages())}
          agrandie={props.agrandie}
          onAgrandir={props.onAgrandir}
          onPleinEcran={props.onPleinEcran}
          onSupprimer={props.onSupprimer}
          repliees={props.repliees}
        />,
      )}
      <div class="carte-corps hublot" classList={{ humain: moi() }}>
        <div class="carte-marques" onPointerDown={sans}>
          <span role="status" class="hublot-etat">
            <span class="carte-marque" classList={{ danger: !liee(), marche: liee() && etat().ouvert && direct() }}>
              {sorte()}
            </span>
            <Show when={direMain(etat(), nomDe)}>{(texte) => <span class="carte-marque hublot-qui">{texte()}</span>}</Show>
          </span>
          <Show when={marqueBackend(backend())}>
            {(texte) => (
              <button
                class="carte-marque"
                classList={{ danger: backendEnDefaut(backend()!) }}
                aria-expanded={voirBackend() ? "true" : "false"}
                onClick={() => setVoirBackend(!voirBackend())}
              >
                {texte()}
              </button>
            )}
          </Show>
          <Show when={etat().ouvert}>
            <span class="hublot-commandes">
              <Show when={!direct()}>
                <button class="carte-marque" disabled={occupe()} onClick={() => void actualiser()}>{tr("Actualiser l'image")}</button>
              </Show>
              <Show when={!moi()}>
                <button class="carte-marque" onClick={() => setClic(!direct())}>
                  {direct() ? tr("Arrêter le direct") : tr("En direct")}
                </button>
              </Show>
              <Show when={moi() && doigt()}>
                <button
                  class="carte-marque"
                  aria-pressed={tape() ? "true" : "false"}
                  // Le champ garde le focus : sinon le clavier se fermerait avant l'appui.
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => (tape() ? clavier.blur() : clavier.focus({ preventScroll: true }))}
                >
                  <Icone nom="clavier" taille={16} />
                  {tr("Clavier")}
                </button>
              </Show>
              <Show when={!sync.readOnly()}>
                <button
                  ref={boutonMain}
                  class="carte-marque"
                  aria-pressed={moi() ? "true" : "false"}
                  title={moi() ? tr("Maj+Échap te rend le clavier sans rendre la main") : undefined}
                  onClick={() => (moi() ? rendre() : prendre())}
                >
                  {moi() ? tr("Rendre la main") : tr("Prendre la main")}
                </button>
              </Show>
            </span>
          </Show>
        </div>
        <Show when={moi() && etat().attend}>
          <p class="hublot-avis small" role="status">
            <Icone nom="agent" taille={16} />
            {tr("Un agent attend que tu rendes la main.")}
          </p>
        </Show>
        <Show when={erreur()}>
          <p class="hublot-avis hublot-erreur small" role="alert">
            <span>{erreur()}</span>
            <button class="icon" aria-label={tr("Fermer ce message")} title={tr("Fermer ce message")} onClick={() => setErreur(null)}>
              <Icone nom="fermer" taille={16} />
            </button>
          </p>
        </Show>
        <Show when={voirBackend() && marqueBackend(backend())}>
          <BackendCarte class="carte-erreurs" projet={sync.projectId} carte={props.id} etat={backend()!} />
        </Show>
        <div class="hublot-milieu">
          {/* `data-main` : ses gestes ne sont pas pour le canevas (Canvas.tsx). */}
          <div ref={scene} class="hublot-scene" classList={{ tape: tape() }} data-main={moi() ? "" : undefined}>
            <Show when={empeche() ?? pasDImage()}>
              {(s) => (
                <div class="carte-figee">
                  <p>{s().titre}</p>
                  <Show when={s().detail}>
                    <p class="small">{s().detail}</p>
                  </Show>
                  <Show when={!sync.readOnly() && s().bouton}>
                    {(b) => (
                      <button disabled={occupe()} onClick={() => void allumer(b().geste)}>
                        {b().libelle}
                      </button>
                    )}
                  </Show>
                </div>
              )}
            </Show>
            <canvas ref={toile} hidden={!vue()} role="img" aria-label={tr("Écran du bureau « {nom} »", { nom: el()?.text || tr("Hublot") })} />
            <textarea
              ref={clavier}
              class="hublot-clavier"
              tabIndex={moi() ? 0 : -1}
              readOnly={!moi()}
              autocapitalize="off"
              autocomplete="off"
              spellcheck={false}
              aria-label={tr("Clavier du bureau (Maj+Échap pour en sortir)")}
              onFocus={() => setTape(true)}
              onBlur={() => setTape(false)}
            />
          </div>
          <Show when={voirReglages()}>
            <HublotReglages
              sync={sync}
              id={props.id}
              reglages={reglages()}
              onCarte={props.onReglages}
              onFermer={() => setVoirReglages(false)}
            />
          </Show>
        </div>
      </div>
    </>
  );
}
