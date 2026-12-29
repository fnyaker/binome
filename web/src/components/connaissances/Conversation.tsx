// Une conversation importée, à relire (docs/historique.md) : cent messages à la
// fois, à partir de celui qu'on cherchait.

import { For, Show, createEffect, createSignal, on, onCleanup } from "solid-js";

import { type Fiche, type HistoriqueApi, MESSAGES_PAR_PAGE, type MessageImporte, debutAvant, debutPour, nomService } from "../../historique";
import { ilYA } from "../../quand";
import { Echec } from "../CodeDifference";
import Icone from "../Icone";
import Markdown from "../Markdown";
import { Bouton } from "../fichier/Outils";
import { defilerVers } from "../fichier/defiler";
import { tr } from "../../langues/langue";

export default function Conversation(props: {
  api: HistoriqueApi;
  /** `message` : le rang de celui à montrer. */
  viser: { id: string; message: number };
  onRetour: () => void;
}) {
  const [fiche, setFiche] = createSignal<Fiche | null>(null);
  const [messages, setMessages] = createSignal<MessageImporte[]>([]);
  /** Le rang du premier message montré. */
  const [de, setDe] = createSignal(1);
  const [panne, setPanne] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  let liste!: HTMLOListElement;
  let tour = 0;
  onCleanup(() => tour++);

  /** Lit une page ; la réponse d'une conversation quittée ne compte plus. */
  const lire = async (depuis: number, ranger: (suite: MessageImporte[]) => void) => {
    const mien = tour;
    setOccupe(true);
    setPanne(null);
    try {
      const { suite, ...f } = await props.api.lire(props.viser.id, depuis);
      if (mien !== tour) return;
      setFiche(f);
      ranger(suite);
    } catch (e) {
      if (mien === tour) setPanne((e as Error).message);
    }
    if (mien === tour) setOccupe(false);
  };
  const montrer = (rang: number) => {
    const e = liste.children[rang - de()] as HTMLElement | undefined;
    if (!e) return;
    defilerVers(liste, e, "debut");
    e.classList.add("visee");
    e.focus({ preventScroll: true });
    e.addEventListener("animationend", () => e.classList.remove("visee"), { once: true });
  };
  const ouvrir = () => {
    tour++;
    const { message } = props.viser;
    const depuis = debutPour(message);
    setFiche(null);
    setMessages([]);
    void lire(depuis, (suite) => {
      setDe(depuis);
      setMessages(suite);
      requestAnimationFrame(() => montrer(message));
    });
  };
  createEffect(on(() => props.viser, ouvrir));

  const avant = () => {
    const depuis = debutAvant(de());
    const manque = de() - depuis;
    void lire(depuis, (suite) => {
      const hauteur = liste.scrollHeight;
      setDe(depuis);
      setMessages((m) => [...suite.slice(0, manque), ...m]);
      // Ce qu'on lisait reste sous les yeux.
      liste.scrollTop += liste.scrollHeight - hauteur;
    });
  };
  const apres = () => void lire(de() + messages().length, (suite) => setMessages((m) => [...m, ...suite]));
  const reste = () => (fiche()?.messages ?? 0) - (de() + messages().length - 1);

  return (
    <div class="conn-corps histo-lecture">
      <div class="histo-tete">
        <Bouton nom="retour" libelle={tr("Retour à la liste")} onClick={props.onRetour} />
        <Show when={fiche()}>
          {(f) => (
            <span class="histo-nom">
              <strong>{f().titre || tr("Sans titre")}</strong>
              <span class="muted small">{[nomService(f().service), f().modifie && ilYA(f().modifie, Date.now())].filter(Boolean).join(" · ")}</span>
            </span>
          )}
        </Show>
      </div>
      <Show when={panne()}>{(p) => <Echec texte={p()} onReessayer={ouvrir} />}</Show>
      <Show when={de() > 1 && messages().length > 0}>
        <button class="court histo-page" disabled={occupe()} onClick={avant}>{tr("{min} messages d'avant", { min: Math.min(MESSAGES_PAR_PAGE, de() - 1) })}</button>
      </Show>
      <ol class="histo-messages" ref={liste} aria-busy={occupe()}>
        <For each={messages()}>
          {(m) => (
            <li classList={{ humain: m.humain }} tabindex="-1">
              <span class="histo-qui">
                <strong>{m.humain ? tr("Toi") : nomService(fiche()!.service)}</strong>
                <Show when={m.quand}>{(q) => <span class="muted small">{ilYA(q(), Date.now())}</span>}</Show>
              </span>
              <Markdown text={m.texte} />
              <For each={m.pieces}>
                {(p) => (
                  <Show
                    when={p.texte}
                    fallback={
                      <span class="histo-piece" title={tr("L'archive n'en garde que le nom")}>
                        <Icone nom="document" taille={14} />
                        {p.nom || tr("Image")}
                      </span>
                    }
                  >
                    {(t) => (
                      <details class="histo-piece">
                        <summary>{p.nom || tr("Texte collé")}</summary>
                        <pre>{t()}</pre>
                      </details>
                    )}
                  </Show>
                )}
              </For>
            </li>
          )}
        </For>
      </ol>
      <Show when={reste() > 0 && messages().length > 0}>
        <button class="court histo-page" disabled={occupe()} onClick={apres}>{tr("{min} messages suivants", { min: Math.min(MESSAGES_PAR_PAGE, reste()) })}</button>
      </Show>
    </div>
  );
}
