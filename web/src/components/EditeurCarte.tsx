// L'éditeur du code d'une carte (docs/cartes.md § 10 et 11) : CodeMirror 6,
// chargé à la demande, onglets HTML, CSS, JS et Manifeste, « Appliquer » (une
// seule modification, donc une seule version) et l'historique du code.

import { For, Show, createEffect, createResource, createSignal, onCleanup, onMount } from "solid-js";

import { type VersionCarte, api, localActor } from "../api";
import aidePont from "../cartes/sdk/binome.d.ts?raw";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import Modal from "./Modal";
import { chargerEditeur, chargerLangue } from "./editeurCode";

type Onglet = "html" | "css" | "js" | "manifeste";
const ONGLETS: { id: Onglet; libelle: string }[] = [
  { id: "html", libelle: "HTML" },
  { id: "css", libelle: "CSS" },
  { id: "js", libelle: "JS" },
  { id: "manifeste", libelle: "Manifeste" },
];

/** Une zone CodeMirror : chargée à la première ouverture d'un éditeur. */
function ZoneCode(props: { langue: Onglet; valeur: string; onChange: (v: string) => void }) {
  let hote!: HTMLDivElement;
  let detruire = () => {};
  onMount(async () => {
    const [{ EditorView, basicSetup, commun }, langue] = await Promise.all([
      chargerEditeur(),
      chargerLangue(props.langue === "manifeste" ? "json" : props.langue),
    ]);
    const vue = new EditorView({
      doc: props.valeur,
      parent: hote,
      extensions: [
        basicSetup,
        langue!,
        commun,
        EditorView.updateListener.of((u) => u.docChanged && props.onChange(u.state.doc.toString())),
      ],
    });
    hote.dataset.pret = "";
    detruire = () => vue.destroy();
  });
  onCleanup(() => detruire());
  return <div ref={hote} class="zone-code" data-langue={props.langue} />;
}

export default function EditeurCarte(props: { sync: ProjectSync; id: string; onClose: () => void }) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  // Le code au moment de l'ouverture : « Appliquer » l'écrit en une fois.
  const lire = () => ({
    html: el()?.html ?? "",
    css: el()?.css ?? "",
    js: el()?.js ?? "",
    manifeste: JSON.stringify(el()?.manifeste ?? {}, null, 2),
  });
  const [code, setCode] = createSignal(lire());
  // Le dernier code lu ou écrit : ce qui en diffère n'est pas encore appliqué.
  const [applique, setApplique] = createSignal(code());
  const enAttente = (o: Onglet) => code()[o] !== applique()[o];
  /** Un agent, ou un autre onglet, a changé le code depuis. */
  const differe = () => (["html", "css", "js"] as const).some((o) => lire()[o] !== applique()[o]);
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
  const [versions, { refetch }] = createResource(() =>
    api.carte.versions(sync.projectId, props.id).catch(() => [] as VersionCarte[]),
  );

  const appliquer = async () => {
    setErreur(null);
    setMessage(null);
    let brut: unknown;
    try {
      brut = JSON.parse(code().manifeste || "{}");
    } catch {
      setErreur("Le manifeste n'est pas du JSON valide.");
      return;
    }
    try {
      const { manifeste } = await api.carte.verifierManifeste(brut);
      const c = code();
      sync.edit((d) => S.appliquerCode(d, props.id, c, manifeste), "code de la carte");
      setCode({ ...c, manifeste: JSON.stringify(manifeste, null, 2) });
      setApplique(code());
      setAbandon(false);
      setMessage("Appliqué.");
      setTimeout(() => void refetch(), 300);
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
      setCode({ html: v.html, css: v.css, js: v.js, manifeste: JSON.stringify(JSON.parse(v.manifest), null, 2) });
      setApplique(code());
      setAbandon(false);
      setGeneration((g) => g + 1);
      setMessage(`Revenue à la version ${n}.`);
      if (!differe()) setRetour(false);
      void refetch();
    } catch (e) {
      setRetour(false);
      setErreur((e as Error).message);
    }
  };

  return (
    <Modal
      title={`Code de la carte « ${el()?.text ?? ""} »`}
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
            <p class="editeur-message error" role="alert">
              Du code n'est pas appliqué : fermer maintenant le perd.
            </p>
          </Show>
          <button onClick={fermer}>{abandon() && modifie() ? "Fermer sans appliquer" : "Fermer"}</button>
          <button class="primary" disabled={!modifie()} onClick={appliquer}>
            Appliquer
          </button>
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
                  title={enAttente(o.id) ? "Modifié, pas encore appliqué" : undefined}
                  onClick={() => setOnglet(o.id)}
                >
                  {o.libelle}
                  {enAttente(o.id) ? " •" : ""}
                </button>
              )}
            </For>
            <button role="tab" aria-selected={onglet() === "aide"} onClick={() => setOnglet("aide")}>
              Aide
            </button>
          </div>
          <Show when={onglet() === "aide"}>
            <pre class="aide-pont" role="tabpanel" aria-label="Aide : ce que « binome » offre à une carte" tabindex="0">
              {aidePont}
            </pre>
          </Show>
          <Show when={generation()} keyed>
            {(_g) => (
              <For each={ONGLETS}>
                {(o) => (
                  <div class="onglet-code" hidden={onglet() !== o.id}>
                    <ZoneCode
                      langue={o.id}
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
              Le code de la carte a changé depuis l'ouverture : « Appliquer » remplacerait ce changement.
              <button class="small" onClick={reprendre}>
                Reprendre le nouveau code
              </button>
            </p>
          </Show>
        </div>
        <aside class="editeur-historique">
          <h3 class="etiquette">Historique</h3>
          <Show when={(versions() ?? []).length > 0} fallback={<p class="muted small">Aucune version : l'historique est peut-être désactivé dans les réglages.</p>}>
            <ul role="list">
              <For each={versions()}>
                {(v, i) => (
                  <li>
                    <span class="muted small mono">
                      v{v.n} · {new Date(v.at).toLocaleString("fr-FR", { dateStyle: "short", timeStyle: "short" })}
                    </span>
                    <span class="small">
                      {v.actorName} · {v.summary}
                    </span>
                    <Show when={i() > 0} fallback={<span class="muted small">Version actuelle</span>}>
                      <button class="link small" onClick={() => revenir(v.n)}>
                        Revenir à cette version
                      </button>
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
