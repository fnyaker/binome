import { Show, createEffect, createMemo, createResource, createSignal, on, onCleanup } from "solid-js";

import { enCeMoment, suiteDuMessage } from "../activite";
import { api } from "../api";
import type { ChoixAvis, Execution, Taille } from "../apercu";
import { imagesSelonHarness } from "../captures";
import { errorText } from "../dossiers";
import type { AgentNomme } from "../notifier";
import type { ProjectSync } from "../sync";
import EditeurImage from "./EditeurImage";
import { type Image, lireImage } from "./imagesNavigateur";
import { tr } from "../langues/langue";

const MO = 1024 * 1024;

/** L'avis de l'humain sur l'aperçu (docs/apercu.md § 5) : bon, à changer
 * (un texte, une image) ou à annuler. L'agent le reçoit dans le fil. */
export default function ApercuAvis(props: {
  sync: ProjectSync;
  agents: AgentNomme[];
  execution: Execution;
  taille: Taille;
  /** Il choisit entre des variantes : « Bon » ne dirait pas laquelle. */
  aChoisir: boolean;
}) {
  const projet = props.sync.projectId;
  const agent = () => props.execution.interlocuteur!;
  const [choix, setChoix] = createSignal<Exclude<ChoixAvis, "bon"> | null>(null);
  const [texte, setTexte] = createSignal("");
  const [image, setImage] = createSignal<(Image & { url: string }) | null>(null);
  const [bug, setBug] = createSignal(false);
  const [retouche, setRetouche] = createSignal(false);
  const [occupe, setOccupe] = createSignal<"capture" | "envoi" | null>(null);
  /** À qui le dernier avis est parti. */
  const [transmis, setTransmis] = createSignal<{ id: string; nom: string } | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [limites] = createResource(choix, () => api.images.reglages(projet));
  const max = () => (limites.latest?.maxMb ?? 5) * MO;

  // Ce que son harness a annoncé, demandé à la première image.
  const [decouverte] = createResource(
    () => !!image(),
    () => api.harnesses().catch(() => undefined),
  );
  const aveugle = () =>
    imagesSelonHarness(props.sync.chat().images[agent().id], agent().harness, decouverte.latest?.harnesses) === false;

  const joindre = (i: Image | null) => {
    const avant = image();
    if (avant) URL.revokeObjectURL(avant.url);
    setImage(i && { ...i, url: URL.createObjectURL(i.blob) });
  };
  onCleanup(() => joindre(null));
  const ouvrir = (c: "changer" | "annuler") => {
    setTransmis(null);
    setChoix(c);
  };
  const fermer = () => {
    setChoix(null);
    setTexte("");
    setBug(false);
    joindre(null);
    setErreur(null);
  };
  // Une nouvelle demande, une nouvelle version : l'avis d'avant n'est plus d'actualité.
  createEffect(
    on(
      () => [props.execution.avis, props.execution.montree] as const,
      ([demande, montree], avant) => {
        if (demande !== null || montree !== avant?.[1]) setTransmis(null);
      },
    ),
  );

  const pendant = async (quoi: "capture" | "envoi", f: () => Promise<void>) => {
    setOccupe(quoi);
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur(errorText(e));
    } finally {
      setOccupe(null);
    }
  };
  const lire = async (blob: Blob, nom: string) => joindre(await lireImage(blob, nom, max()));
  const capturer = () =>
    pendant("capture", async () => lire(await api.recettes.capture(projet, props.execution.recette, props.taille), "apercu.png"));

  const donner = (c: ChoixAvis) =>
    pendant("envoi", async () => {
      const i = c === "bon" ? null : image();
      const images = i ? [await api.images.ajouter(projet, i.blob, i.nom)] : [];
      if (!props.sync.avis(props.execution.recette, c, c === "bon" ? "" : texte(), images, null, c === "changer" && bug())) {
        throw new Error(tr("Pas envoyé : la connexion est coupée. Ton avis reste ici."));
      }
      const { id, nom } = agent();
      fermer();
      setTransmis({ id, nom });
    });

  return (
    <section
      class="apercu-avis"
      classList={{ demande: props.execution.avis !== null }}
      aria-label={tr("Ton avis")}
    >
      <div class="apercu-avis-ligne">
        <p class="small">
          <span role="status">
            <Show
              when={props.execution.avis !== null}
              fallback={transmis() ? tr("Avis transmis à {nom}, dans le fil.", { nom: transmis()!.nom }) : tr("Ton avis, pour {nom} :", { nom: agent().nom })}
            >
              <strong>{tr("{nom} demande ton avis.", { nom: agent().nom })}</strong> {props.execution.avis}
            </Show>
          </span>
          <Show when={transmis()}>{(t) => <Suite sync={props.sync} agents={props.agents} agent={t().id} />}</Show>
        </p>
        <Show when={!choix()}>
          <Show when={!props.aChoisir}>
            <button class="small" classList={{ primary: props.execution.avis !== null }} disabled={!!occupe()} onClick={() => void donner("bon")}>{tr("Bon")}</button>
          </Show>
          <button class="small" onClick={() => ouvrir("changer")}>{tr("À changer")}</button>
          <button class="small ghost" onClick={() => ouvrir("annuler")}>{tr("Annuler ce changement")}</button>
        </Show>
      </div>
      <Show when={choix()}>
        {(c) => (
          <>
            <Show when={c() === "annuler"}>
              <p class="small">{tr("Binome remet les fichiers comme avant le dernier changement de {nom}, qui s'occupe du reste.", { nom: agent().nom })}</p>
            </Show>
            <textarea
              rows={2}
              ref={(champ) => queueMicrotask(() => champ.focus())}
              aria-label={tr("Ton avis en détail")}
              placeholder={c() === "annuler" ? tr("Précise, si tu veux.") : tr("Ce qu'il faut changer. Tu peux aussi coller une image.")}
              value={texte()}
              onInput={(e) => setTexte(e.currentTarget.value)}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === "Escape") fermer();
              }}
              onPaste={(e) => {
                const f = [...(e.clipboardData?.files ?? [])].find((f) => f.type.startsWith("image/"));
                if (!f) return;
                e.preventDefault();
                e.stopPropagation();
                void pendant("capture", () => lire(f, f.name || "collage.png"));
              }}
            />
            <Show when={image()}>
              {(i) => (
                <div class="apercu-avis-ligne">
                  <img src={i().url} alt={i().nom} />
                  <button class="small ghost" onClick={() => setRetouche(true)}>{tr("Retoucher")}</button>
                  <button class="small ghost" onClick={() => joindre(null)}>{tr("Retirer l'image")}</button>
                  <Show when={aveugle()}>
                    <p class="small" role="note">{tr("{nom} ne lit pas les images : décris aussi ce que tu vois.", { nom: agent().nom })}</p>
                  </Show>
                </div>
              )}
            </Show>
            <Show when={c() === "changer"}>
              <label class="small apercu-bug">
                <input type="checkbox" checked={bug()} onChange={(e) => setBug(e.currentTarget.checked)} />
                {tr("C'est un bug : {nom} écrira d'abord un test qui l'attrape.", { nom: agent().nom })}
              </label>
            </Show>
            <div class="apercu-avis-ligne">
              <button
                class="small primary"
                disabled={!!occupe() || (c() === "changer" && !texte().trim() && !image())}
                onClick={() => void donner(c())}
              >
                {occupe() === "envoi" ? tr("Envoi…") : c() === "annuler" ? tr("Demander l'annulation") : tr("Envoyer à {nom}", { nom: agent().nom })}
              </button>
              <Show when={!image()}>
                <button class="small" title={tr("La première page de l'application, à cette taille d'écran.")} disabled={!!occupe()} onClick={() => void capturer()}>
                  {occupe() === "capture" ? tr("Capture en cours…") : tr("Joindre une capture")}
                </button>
              </Show>
              <button class="small ghost" disabled={occupe() === "envoi"} onClick={fermer}>{tr("Fermer")}</button>
            </div>
          </>
        )}
      </Show>
      <Show when={erreur()}>
        <p class="error small" role="alert">{erreur()}</p>
      </Show>
      <Show when={retouche() && image()}>
        {(i) => (
          <EditeurImage
            nom={i().nom}
            blob={i().blob}
            maxOctets={max()}
            onClose={() => setRetouche(false)}
            onValider={(n) => {
              joindre(n);
              setRetouche(false);
            }}
          />
        )}
      </Show>
    </section>
  );
}

/** Ce que fait l'agent du message qu'on vient de lui envoyer, en direct. */
export function Suite(props: { sync: ProjectSync; agents: AgentNomme[]; agent: string }) {
  const suite = createMemo(() =>
    suiteDuMessage(enCeMoment(props.agents, props.sync.chat()).find((a) => a.id === props.agent)),
  );
  return (
    <Show when={suite()}>
      {(s) => (
        <span class="apercu-suite">
          <span class="battement" aria-hidden="true" />
          {s()}
        </span>
      )}
    </Show>
  );
}
