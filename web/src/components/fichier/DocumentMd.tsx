// Un document Markdown mis en forme (docs/fichier.md § 1), à partir de l'arbre
// de documentMd.ts : des éléments, jamais de HTML venu du fichier. Une image
// du projet s'y charge avec le jeton ; une image du web, jamais.

import { For, Index, Match, Show, Switch, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount } from "solid-js";

import { lignesDuDocument } from "../../annotations";
import { langueDe } from "../../code";
import { type BlocDoc, type BlocSimple, lireDocument } from "../../documentMd";
import { lienDe } from "../../fichier";
import type { Plage } from "../../liaisonCode";
import type { Inline } from "../../markdown";
import { type Jeton, colorer } from "../editeurCode";
import { type ContexteFichier, creerPlace } from "./contexte";
import { defilerVers } from "./defiler";
import { DessinDansDocument } from "./Mermaid";
import { tr } from "../../langues/langue";

export default function DocumentMd(props: { f: ContexteFichier; texte: string; onChoix?: (p: Plage | null) => void }) {
  const { f } = props;
  const blocs = createMemo(() => lireDocument(props.texte));
  let scene!: HTMLDivElement;
  const lignes = () => [...scene.querySelectorAll<HTMLElement>("[data-ligne]")];
  // Un passage choisi vaut pour les lignes de ses blocs : elles se citent et s'annotent.
  const surChoix = () => {
    const s = document.getSelection();
    if (!props.onChoix || !s?.anchorNode || !s.focusNode || !scene.contains(s.anchorNode)) return;
    const debut = (n: Node) => Number((n instanceof Element ? n : n.parentElement)?.closest<HTMLElement>("[data-ligne]")?.dataset.ligne ?? 0);
    const [un, autre] = [debut(s.anchorNode), debut(s.focusNode)];
    props.onChoix(s.isCollapsed || !un || !autre ? null : lignesDuDocument(lignes().map((e) => Number(e.dataset.ligne)), un, autre, props.texte));
  };
  document.addEventListener("selectionchange", surChoix);
  onCleanup(() => {
    document.removeEventListener("selectionchange", surChoix);
    props.onChoix?.(null);
  });
  createEffect(() => {
    blocs();
    const la = f.source() ? [] : f.annoter.liste().flatMap((a) => (a.etat === "ouverte" && a.ou.lignes ? [a.ou.lignes] : []));
    queueMicrotask(() => {
      const l = lignes();
      l.forEach((e, i) => {
        const [de, a] = [Number(e.dataset.ligne), Number(l[i + 1]?.dataset.ligne ?? Infinity)];
        e.classList.toggle("annotee", la.some(([x, y]) => x < a && y >= de));
      });
    });
  });
  const allerAncre = (ancre: string) => {
    const e = [...scene.querySelectorAll<HTMLElement>("[data-ancre]")].find((x) => x.dataset.ancre === ancre);
    if (e) defilerVers(scene, e, "debut");
  };
  const allerLigne = (ligne: number) => {
    const b = [...scene.querySelectorAll<HTMLElement>("[data-ligne]")].findLast((e) => Number(e.dataset.ligne) <= ligne);
    if (b) defilerVers(scene, b, "milieu");
    b?.classList.add("montre");
    setTimeout(() => b?.classList.remove("montre"), 3000);
  };
  createEffect(
    on(
      () => f.endroit()?.n,
      () => {
        const l = f.endroit()?.endroit.lignes;
        if (l) queueMicrotask(() => allerLigne(l.de));
      },
    ),
  );
  onMount(() => {
    const { y } = f.gardee();
    if (y && !f.endroit()?.endroit.lignes) requestAnimationFrame(() => scene.scrollTo(0, y));
  });
  const retenir = creerPlace(f);
  const suivre = (cible: string) => {
    const l = lienDe(f.chemin, cible);
    if (!l) return;
    if (l.chemin) f.ouvrir(l.chemin, l.lignes);
    else if (l.ancre) allerAncre(l.ancre);
  };
  return (
    <div
      ref={scene}
      class="fichier-scene fichier-document"
      role="region"
      aria-label={tr("Document")}
      tabindex="0"
      onScroll={() => retenir({ y: scene.scrollTop })}
    >
      <article class="md-document">
        <Index each={blocs()}>{(b) => <Bloc f={f} b={b()} ligne={(b() as BlocDoc).ligne} suivre={suivre} />}</Index>
        <Show when={blocs().length === 0}>
          <p class="muted">{tr("Ce document est vide.")}</p>
        </Show>
      </article>
    </div>
  );
}

interface Partage {
  f: ContexteFichier;
  suivre: (cible: string) => void;
}

function Bloc(props: Partage & { b: BlocSimple; ligne?: number }) {
  const est = <T extends BlocSimple["t"]>(t: T) => (props.b.t === t ? (props.b as Extract<BlocSimple, { t: T }>) : false);
  const Lignes = (p: { inline: Inline[] }) => <EnLigne f={props.f} suivre={props.suivre} noeuds={p.inline} />;
  const Blocs = (p: { blocs: BlocSimple[] }) => <Index each={p.blocs}>{(b) => <Bloc f={props.f} suivre={props.suivre} b={b()} />}</Index>;
  return (
    <Switch>
      <Match when={est("h")}>
        {(h) => (
          // Un titre du document sous ceux de la page.
          <div class={`md-h md-h${h().niveau}`} role="heading" aria-level={Math.min(6, h().niveau + 2)} data-ancre={h().ancre} data-ligne={props.ligne}>
            <Lignes inline={h().inline} />
          </div>
        )}
      </Match>
      <Match when={est("p")}>
        {(p) => (
          <p data-ligne={props.ligne}>
            <Lignes inline={p().inline} />
          </p>
        )}
      </Match>
      <Match when={est("code")}>
        {(c) => (
          <div data-ligne={props.ligne}>
            <Show when={c().lang === "mermaid"} fallback={<CodeColore lang={c().lang} texte={c().text} />}>
              <DessinDansDocument texte={c().text} />
            </Show>
          </div>
        )}
      </Match>
      <Match when={est("citation")}>
        {(c) => (
          <blockquote data-ligne={props.ligne}>
            <Blocs blocs={c().blocs} />
          </blockquote>
        )}
      </Match>
      <Match when={est("liste")}>
        {(l) => {
          const Elements = () => (
            <Index each={l().elements}>
              {(e) => (
                <li classList={{ coche: e().coche !== null }}>
                  <Show when={e().coche !== null}>
                    <input type="checkbox" disabled checked={e().coche!} aria-label={e().coche ? tr("Fait") : tr("À faire")} />
                  </Show>
                  <Blocs blocs={e().blocs} />
                </li>
              )}
            </Index>
          );
          return (
            <Show when={l().debut !== null} fallback={<ul data-ligne={props.ligne}><Elements /></ul>}>
              <ol start={l().debut!} data-ligne={props.ligne}>
                <Elements />
              </ol>
            </Show>
          );
        }}
      </Match>
      <Match when={est("table")}>
        {(t) => (
          <div class="md-table" data-ligne={props.ligne}>
            <table>
              <thead>
                <tr>
                  <Index each={t().entete}>
                    {(c, i) => (
                      <th style={{ "text-align": t().aligne[i] ?? undefined }}>
                        <Lignes inline={c()} />
                      </th>
                    )}
                  </Index>
                </tr>
              </thead>
              <tbody>
                <Index each={t().lignes}>
                  {(l) => (
                    <tr>
                      <Index each={l()}>
                        {(c, i) => (
                          <td style={{ "text-align": t().aligne[i] ?? undefined }}>
                            <Lignes inline={c()} />
                          </td>
                        )}
                      </Index>
                    </tr>
                  )}
                </Index>
              </tbody>
            </table>
          </div>
        )}
      </Match>
      <Match when={est("trait")}>
        <hr data-ligne={props.ligne} />
      </Match>
    </Switch>
  );
}

function EnLigne(props: Partage & { noeuds: Inline[] }) {
  const Enfants = (p: { n: { children: Inline[] } }) => <EnLigne f={props.f} suivre={props.suivre} noeuds={p.n.children} />;
  return (
    <For each={props.noeuds}>
      {(n) => {
        switch (n.t) {
          case "text":
            return <>{n.text}</>;
          case "b":
            return <strong><Enfants n={n} /></strong>;
          case "i":
            return <em><Enfants n={n} /></em>;
          case "s":
            return <s><Enfants n={n} /></s>;
          case "code":
            return <code>{n.text}</code>;
          // Son chemin part de la racine du projet, pas de ce document.
          case "fichier":
            return <Enfants n={n} />;
          case "br":
            return <br />;
          case "img":
            return <ImageDocument f={props.f} src={n.src} alt={n.alt} />;
          case "a": {
            const l = lienDe(props.f.chemin, n.href);
            if (l?.adresse)
              return (
                <a href={l.adresse} target="_blank" rel="noopener noreferrer">
                  <Enfants n={n} />
                </a>
              );
            // Un lien qui ne mène nulle part reste un texte.
            if (!l) return <Enfants n={n} />;
            return (
              <button class="lien-fichier" title={l.chemin ?? undefined} onClick={() => props.suivre(n.href)}>
                <Enfants n={n} />
              </button>
            );
          }
        }
      }}
    </For>
  );
}

function ImageDocument(props: { f: ContexteFichier; src: string; alt: string }) {
  const cible = () => lienDe(props.f.chemin, props.src);
  const [blob] = createResource(
    () => cible()?.chemin,
    (chemin) => props.f.api.octets(chemin),
  );
  const [illisible, setIllisible] = createSignal(false);
  let url: string | undefined;
  onCleanup(() => url && URL.revokeObjectURL(url));
  const adresse = () => {
    const b = blob.error ? undefined : blob();
    return b && (url ??= URL.createObjectURL(b));
  };
  const nom = () => props.alt || props.src;
  return (
    <Show
      when={cible()?.chemin && !blob.error && !illisible()}
      fallback={
        <Show when={cible()?.adresse} fallback={<span class="md-image-absente">{tr("{nom} : introuvable", { nom: nom() })}</span>}>
          {(a) => (
            <a class="md-image-absente" href={a()} target="_blank" rel="noopener noreferrer" title={tr("Une image du web ne se charge pas toute seule")}>{tr("{nom} : image du web", { nom: nom() })}</a>
          )}
        </Show>
      }
    >
      <Show when={adresse()}>{(a) => <img src={a()} alt={props.alt} onError={() => setIllisible(true)} />}</Show>
    </Show>
  );
}

/** Du code, coloré comme dans l'éditeur ; les couleurs arrivent un peu après. */
function CodeColore(props: { lang: string; texte: string }) {
  const [couleurs, setCouleurs] = createSignal<Jeton[][] | null>(null);
  createEffect(
    on([() => props.lang, () => props.texte], ([lang, texte]) => {
      let perime = false;
      onCleanup(() => (perime = true));
      setCouleurs(null);
      // « rust », « js »… : par le nom du langage ou par son extension.
      const langue = NOMS[lang.toLowerCase()] ?? langueDe(`x.${lang}`);
      if (langue) colorer(texte, langue).then((c) => perime || setCouleurs(c), () => {});
    }),
  );
  return (
    <pre class="diff-texte">
      <code>
        <Show when={couleurs()} fallback={props.texte}>
          {(l) => (
            <For each={l()}>
              {(jetons, i) => (
                <>
                  {i() > 0 ? "\n" : ""}
                  <For each={jetons}>{([t, c]) => <span class={c}>{t}</span>}</For>
                </>
              )}
            </For>
          )}
        </Show>
      </code>
    </pre>
  );
}

const NOMS: Record<string, "rust" | "python" | "ts" | "js"> = { rust: "rust", python: "python", typescript: "ts", javascript: "js" };
