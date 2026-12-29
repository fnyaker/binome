// L'éditeur du code d'une carte (docs/cartes.md § 10 et 11) : CodeMirror 6,
// chargé à la demande, onglets HTML, CSS, JS et Manifeste, « Appliquer » (une
// seule modification, donc une seule version) et l'historique du code.

import { For, Show, createEffect, createResource, createSignal, onCleanup, onMount } from "solid-js";

import { type VersionCarte, api, localActor } from "../api";
import { DEPART_BACKEND, type EtatBackend, type LangageBackend, avecBackend, backendDuManifeste, suivreBackend } from "../backend";
import aidePont from "../cartes/sdk/binome.d.ts?raw";
import { relire } from "../relire";
import { DEPART_RUST, type DiagnosticRust, type EtatRust, crateDuManifeste, cratesDuManifeste, marqueRust } from "../rust";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import BackendCarte from "./BackendCarte";
import { CratesDuModule } from "./CratesRust";
import Modal from "./Modal";
import RustCarte from "./RustCarte";
import { chargerEditeur, chargerLangue } from "./editeurCode";
import { fragments, region, tr } from "../langues/langue";

type Onglet = "html" | "css" | "js" | "backend" | "rust" | "manifeste";
const CODE = ["html", "css", "js", "backend", "rust"] as const;
const ONGLETS: { id: Onglet; libelle: string }[] = [
  { id: "html", libelle: tr("HTML") },
  { id: "css", libelle: tr("CSS") },
  { id: "js", libelle: tr("JS") },
  { id: "backend", libelle: tr("Back-end") },
  { id: "rust", libelle: tr("Rust") },
  { id: "manifeste", libelle: tr("Manifeste") },
];

/** Une zone CodeMirror : chargée à la première ouverture d'un éditeur. */
function ZoneCode(props: {
  champ: Onglet;
  /** Le langage du back-end. */
  langage?: LangageBackend;
  valeur: string;
  onChange: (v: string) => void;
  /** L'erreur où aller ; `null` : rester. */
  aller?: DiagnosticRust | null;
}) {
  let hote!: HTMLDivElement;
  const langue = () => {
    if (props.champ === "backend") return props.langage === "javascript" ? "js" : "python";
    return props.champ === "manifeste" ? "json" : props.champ;
  };
  let detruire = () => {};
  const [aller, setAller] = createSignal<(d: DiagnosticRust) => void>();
  createEffect(() => props.aller && aller()?.(props.aller));
  onMount(async () => {
    const [{ EditorView, basicSetup, commun }, support] = await Promise.all([
      chargerEditeur(),
      chargerLangue(langue()),
    ]);
    const vue = new EditorView({
      doc: props.valeur,
      parent: hote,
      extensions: [
        basicSetup,
        support!,
        commun,
        EditorView.updateListener.of((u) => u.docChanged && props.onChange(u.state.doc.toString())),
      ],
    });
    hote.dataset.pret = "";
    setAller(() => (d: DiagnosticRust) => {
      const ligne = vue.state.doc.line(Math.min(d.ligne ?? 1, vue.state.doc.lines));
      const ici = Math.min(ligne.from + (d.colonne ?? 1) - 1, ligne.to);
      vue.dispatch({ selection: { anchor: ici }, scrollIntoView: true });
      vue.focus();
    });
    detruire = () => vue.destroy();
  });
  onCleanup(() => detruire());
  return <div ref={hote} class="zone-code" data-langue={props.champ} />;
}

export default function EditeurCarte(props: { sync: ProjectSync; id: string; onClose: () => void }) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  // Le code au moment de l'ouverture : « Appliquer » l'écrit en une fois.
  const lire = () => ({
    html: el()?.html ?? "",
    css: el()?.css ?? "",
    js: el()?.js ?? "",
    backend: el()?.backend ?? "",
    rust: el()?.rust ?? "",
    manifeste: JSON.stringify(el()?.manifeste ?? {}, null, 2),
  });
  const [code, setCode] = createSignal(lire());
  // Le dernier code lu ou écrit : ce qui en diffère n'est pas encore appliqué.
  const [applique, setApplique] = createSignal(code());
  const enAttente = (o: Onglet) => code()[o] !== applique()[o];
  /** Un agent, ou un autre onglet, a changé le code depuis. */
  const differe = () => CODE.some((o) => lire()[o] !== applique()[o]);
  // Le code d'un retour arrive par deux chemins : entre les deux, ce n'est pas
  // le changement d'un autre.
  const [retour, setRetour] = createSignal(false);
  createEffect(() => !differe() && setRetour(false));
  const change = () => differe() && !retour();
  const reprendre = () => {
    setCode(lire());
    setApplique(code());
    setGeneration((g) => g + 1);
  };
  const modifie = () => ONGLETS.some((o) => enAttente(o.id));
  // Fermer avec du code non appliqué demande une seconde fois.
  const [abandon, setAbandon] = createSignal(false);
  const fermer = () => (modifie() && !abandon() ? setAbandon(true) : props.onClose());
  const [onglet, setOnglet] = createSignal<Onglet | "aide">("html");
  // Un retour à une version recrée les zones avec son code.
  const [generation, setGeneration] = createSignal(1);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [message, setMessage] = createSignal<string | null>(null);
  const lireVersions = () => api.carte.versions(sync.projectId, props.id).catch(() => [] as VersionCarte[]);
  const [versions, { mutate, refetch }] = createResource(lireVersions);

  // Le module Rust : où il en est, et l'erreur où aller (docs/rust.md § 2).
  const [rust, setRust] = createSignal<EtatRust | null>(null);
  const [erreurRust, setErreurRust] = createSignal<DiagnosticRust | null>(null, { equals: false });
  void api.carte.rust(sync.projectId, props.id).then(setRust, () => {});
  onCleanup(sync.surRust((carte, etat) => carte === props.id && setRust(etat)));
  const commencerRust = () => {
    setCode((c) => ({ ...c, rust: DEPART_RUST }));
    setGeneration((g) => g + 1);
  };
  // Son back-end : où il en est, et de quoi en commencer un (docs/back-end.md).
  const [backend, setBackend] = createSignal<EtatBackend | null>(null);
  const suivi = suivreBackend(setBackend);
  void suivi.reponse(api.carte.backend(sync.projectId, props.id));
  onCleanup(sync.surBackend((carte, etat) => carte === props.id && suivi.message(etat)));
  const backendDit = () => backendDuManifeste(code().manifeste);
  const commencerBackend = (langage: LangageBackend) => {
    const manifeste = avecBackend(code().manifeste, langage);
    if (manifeste === null) return setErreur(tr("Le manifeste n'est pas du JSON valide."));
    setCode((c) => ({ ...c, manifeste, backend: c.backend.trim() ? c.backend : DEPART_BACKEND[langage] }));
    setGeneration((g) => g + 1);
  };
  const basculerCrate = (nom: string) => {
    const manifeste = crateDuManifeste(code().manifeste, nom);
    if (manifeste === null) return setErreur(tr("Le manifeste n'est pas du JSON valide."));
    setAbandon(false);
    setCode((c) => ({ ...c, manifeste }));
    setGeneration((g) => g + 1);
  };

  const appliquer = async () => {
    setErreur(null);
    setMessage(null);
    let brut: unknown;
    try {
      brut = JSON.parse(code().manifeste || "{}");
    } catch {
      setErreur(tr("Le manifeste n'est pas du JSON valide."));
      return;
    }
    try {
      const { manifeste } = await api.carte.verifierManifeste(brut);
      const nouveau = modifie();
      const derniere = (await lireVersions())[0]?.n;
      const c = code();
      sync.edit((d) => S.appliquerCode(d, props.id, c, manifeste), tr("code de la carte"));
      setCode({ ...c, manifeste: JSON.stringify(manifeste, null, 2) });
      setApplique(code());
      setAbandon(false);
      setMessage(tr("Appliqué."));
      // Le moteur range la version quand il reçoit le code, pas avant.
      void relire(lireVersions, (l) => !nouveau || l[0]?.n !== derniere).then(mutate);
    } catch (e) {
      setErreur((e as Error).message);
    }
  };

  const revenir = async (n: number) => {
    setErreur(null);
    setMessage(null);
    setRetour(true);
    try {
      await api.carte.retour(sync.projectId, props.id, n, localActor().name);
      const v = await api.carte.version(sync.projectId, props.id, n);
      setCode({ html: v.html, css: v.css, js: v.js, backend: v.backend, rust: v.rust, manifeste: JSON.stringify(JSON.parse(v.manifest), null, 2) });
      setApplique(code());
      setAbandon(false);
      setGeneration((g) => g + 1);
      setMessage(tr("Revenue à la version {n}.", { n }));
      if (!differe()) setRetour(false);
      void refetch();
    } catch (e) {
      setRetour(false);
      setErreur((e as Error).message);
    }
  };

  return (
    <Modal
      title={tr("Code de la carte « {titre} »", { titre: el()?.text ?? "" })}
      wide
      onClose={fermer}
      pied={
        <>
          <Show when={erreur()}>
            <p class="editeur-message error" role="alert">
              {erreur()}
            </p>
          </Show>
          <Show when={message()}>
            <p class="editeur-message muted" role="status">
              {message()}
            </p>
          </Show>
          <Show when={abandon() && modifie()}>
            <p class="editeur-message error" role="alert">{tr("Du code n'est pas appliqué : fermer maintenant le perd.")}</p>
          </Show>
          <button onClick={fermer}>{abandon() && modifie() ? tr("Fermer sans appliquer") : tr("Fermer")}</button>
          <button class="primary" disabled={!modifie()} onClick={appliquer}>{tr("Appliquer")}</button>
        </>
      }
    >
      <div class="editeur-carte">
        <div class="editeur-principal">
          <div class="onglets" role="tablist">
            <For each={ONGLETS}>
              {(o) => (
                <button
                  role="tab"
                  aria-selected={onglet() === o.id}
                  title={enAttente(o.id) ? tr("Modifié, pas encore appliqué") : undefined}
                  onClick={() => setOnglet(o.id)}
                >
                  {o.libelle}
                  {enAttente(o.id) ? " •" : ""}
                </button>
              )}
            </For>
            <button role="tab" aria-selected={onglet() === "aide"} onClick={() => setOnglet("aide")}>{tr("Aide")}</button>
          </div>
          <Show when={onglet() === "aide"}>
            <pre class="aide-pont" role="tabpanel" aria-label={tr("Aide : ce que « binome » offre à une carte")} tabindex="0">
              {aidePont}
            </pre>
          </Show>
          <Show when={generation()} keyed>
            {(_g) => (
              <For each={ONGLETS}>
                {(o) => (
                  <div class="onglet-code" classList={{ "avec-rust": o.id === "rust", "avec-backend": o.id === "backend" }} hidden={onglet() !== o.id}>
                    <Show when={o.id === "backend"}>
                      <Show
                        when={backendDit()}
                        fallback={
                          <div class="backend-depart">
                            <p>
                              {code().backend.trim()
                                ? tr("Ce code ne tournera pas : le manifeste ne dit pas que la carte a un back-end. En quel langage est-il ?")
                                : tr("Pour ce qu'une page ne sait pas faire (calculs longs, bibliothèques, fichiers, réseau) : un programme de la carte, dans son propre conteneur.")}
                            </p>
                            <button class="small" onClick={() => commencerBackend("python")}>{tr("En Python")}</button>
                            <button class="small" onClick={() => commencerBackend("javascript")}>{tr("En JavaScript")}</button>
                          </div>
                        }
                      >
                        {(dit) => (
                          <>
                            <Show when={dit().image}>
                              <p class="muted small">
                                <For each={fragments(tr("Son programme est dans l'image <code>{image}</code>, nommée par le manifeste : le code ci-dessous ne sert pas.", { image: dit().image! }))}>
                                  {(f) => (f.balise ? <span class="mono">{f.texte}</span> : f.texte)}
                                </For>
                              </p>
                            </Show>
                            <Show when={backend()}>
                              {(etat) => <BackendCarte projet={sync.projectId} carte={props.id} etat={etat()} />}
                            </Show>
                          </>
                        )}
                      </Show>
                    </Show>
                    <Show when={o.id === "rust"}>
                      <Show
                        when={code().rust.trim()}
                        fallback={
                          <div class="rust-depart">
                            <p>
                              <For each={fragments(tr("Pour un calcul lourd : du Rust, que Binome compile dans un conteneur et que la page appelle avec <code>await binome.rust()</code>."))}>
                                {(f) => (f.balise ? <span class="mono">{f.texte}</span> : f.texte)}
                              </For>
                            </p>
                            <button class="small" onClick={commencerRust}>{tr("Commencer un module")}</button>
                          </div>
                        }
                      >
                        <CratesDuModule projet={sync.projectId} choisies={cratesDuManifeste(code().manifeste)} onBasculer={basculerCrate} />
                        <Show when={!enAttente("rust") && marqueRust(rust())}>
                          <RustCarte projet={sync.projectId} carte={props.id} etat={rust()!} onAller={setErreurRust} />
                        </Show>
                      </Show>
                    </Show>
                    <ZoneCode
                      aller={o.id === "rust" ? erreurRust() : null}
                      champ={o.id}
                      langage={backendDit()?.langage}
                      valeur={code()[o.id]}
                      onChange={(v) => {
                        setAbandon(false);
                        setCode((c) => ({ ...c, [o.id]: v }));
                      }}
                    />
                  </div>
                )}
              </For>
            )}
          </Show>
          <Show when={change()}>
            <p class="editeur-change small" role="status">
              {tr("Le code de la carte a changé depuis l'ouverture : « Appliquer » remplacerait ce changement.")}
              <button class="small" onClick={reprendre}>{tr("Reprendre le nouveau code")}</button>
            </p>
          </Show>
        </div>
        <aside class="editeur-historique">
          <h3 class="etiquette">{tr("Historique")}</h3>
          <Show when={(versions() ?? []).length > 0} fallback={<p class="muted small">{tr("Aucune version : l'historique est peut-être désactivé dans les réglages.")}</p>}>
            <ul role="list">
              <For each={versions()}>
                {(v, i) => (
                  <li>
                    <span class="muted small mono">{tr("v{n} · {date}", { n: v.n, date: new Date(v.at).toLocaleString(region(), { dateStyle: "short", timeStyle: "short" }) })}</span>
                    <span class="small">
                      {v.actorName} · {v.summary}
                    </span>
                    <Show when={i() > 0} fallback={<span class="muted small">{tr("Version actuelle")}</span>}>
                      <button class="link small" onClick={() => revenir(v.n)}>{tr("Revenir à cette version")}</button>
                    </Show>
                  </li>
                )}
              </For>
            </ul>
          </Show>
        </aside>
      </div>
    </Modal>
  );
}
