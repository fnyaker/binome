import { For, Show, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount, untrack } from "solid-js";

import { ProjectAgent, api } from "../api";
import { adresser, citer, estCommandeBinome, imagesSelonHarness, lecture, texteLecture, trier } from "../captures";
import { FIL, ImageRef, Mentionable } from "../chat";
import { errorText } from "../dossiers";
import { nomCollage } from "../fichiers";
import { REGLAGES_CHANGES, matchesShortcut } from "../securite";
import { ProjectSync } from "../sync";
import EditeurImage from "./EditeurImage";
import Icone, { type NomIcone } from "./Icone";
import { Partage, filmer, lireImage, partagePossible, partager, photoPossible, photographier } from "./imagesNavigateur";
import { tr } from "../langues/langue";

/** Une image jointe au message en cours. Elle reste dans la page, retouches
 * comprises, jusqu'à l'envoi : l'original d'une image floutée ne part jamais. */
interface Jointe {
  cle: number;
  nom: string;
  blob: Blob;
  url: string;
  /** Déjà envoyée au moteur (le message n'a pas pu partir ensuite). */
  ref?: ImageRef;
  /** Vient de `binome capture` : à retirer du moteur une fois jointe ou écartée. */
  capture?: string;
}

const MO = 1024 * 1024;

export type Captures = ReturnType<typeof creerCaptures>;

/** L'état des images du compositeur : jointes, partage d'écran, clip, et ce
 * qu'en feront les destinataires (voir docs/captures.md). */
export function creerCaptures(props: {
  sync: ProjectSync;
  agents: () => ProjectAgent[];
  mentionnables: () => Mentionable[];
  destinataires: () => Mentionable[];
  canal: () => string;
  texte: () => string;
  /** Écrit à la place du curseur, dans le message en cours. */
  inserer: (mots: string) => void;
  /** Montre le compositeur, s'il est replié. */
  ouvrir: () => void;
}) {
  const projet = props.sync.projectId;
  const chat = () => props.sync.chat();
  // Relu quand les réglages du projet (donc ses agents) ou de l'application changent.
  const [reglages, { refetch }] = createResource(props.agents, () => api.images.reglages(projet));
  const limites = () => reglages.latest ?? { maxMb: 5, maxCount: 8, clipSeconds: 5, clipFrames: 4, shortcut: "" };

  const [jointes, setJointes] = createSignal<Jointe[]>([]);
  const [avis, setAvis] = createSignal<string | null>(null);
  const [note, setNote] = createSignal<string | null>(null);
  const [partage, setPartage] = createSignal<Partage | null>(null);
  const [clip, setClip] = createSignal(false);
  const [envoi, setEnvoi] = createSignal(false);
  const [retouche, setRetouche] = createSignal<Jointe | null>(null);
  const [quandMeme, setQuandMeme] = createSignal(false);
  let suivante = 0;

  const ajouter = (nom: string, blob: Blob, capture?: string) =>
    setJointes((l) => [...l, { cle: suivante++, nom, blob, url: URL.createObjectURL(blob), capture }]);
  const libres = () => limites().maxCount - jointes().length;
  // Le message est parti (ou effacé) : la note sur ses fichiers aussi.
  createEffect(on(props.texte, (t) => t === "" && setNote(null), { defer: true }));
  const essayer = async (f: () => Promise<void>) => {
    try {
      await f();
    } catch (e) {
      setAvis(errorText(e));
    }
  };

  /** Joint des images collées, déposées ou choisies. Un autre fichier est
   * copié dans le dossier de travail, et le message en donne le chemin. */
  const joindre = async (fichiers: File[], refus: string | null = null) => {
    const { prises, autres, avis } = trier(fichiers, libres(), limites().maxCount);
    setAvis([refus, avis].filter(Boolean).join(" ") || null);
    setNote(null);
    const chemins: string[] = [];
    for (const f of autres) {
      await essayer(async () => {
        const nom = f.name || "fichier";
        const r = await api.deposer(projet, f, nom).catch((e) => {
          throw new Error(`${nom} : ${errorText(e)}`);
        });
        chemins.push(r.chemin);
      });
    }
    if (chemins.length > 0) {
      props.inserer(citer(chemins));
      setNote(tr("Copié dans le dossier de travail, où l'agent peut le lire. L'envoi du message lui en donne le chemin."));
    }
    for (const f of prises) {
      await essayer(async () => {
        const image = await lireImage(f, nomCollage(f), limites().maxMb * MO);
        ajouter(image.nom, image.blob);
      });
    }
  };

  const oublier = (j: Jointe) => {
    URL.revokeObjectURL(j.url);
    if (j.capture) void api.images.retirerCapture(projet, j.capture).catch(() => undefined);
  };
  const retirer = (j: Jointe) => {
    setJointes((l) => l.filter((x) => x.cle !== j.cle));
    setAvis(null);
    oublier(j);
  };
  const vider = () => {
    const toutes = jointes();
    setJointes([]);
    setQuandMeme(false);
    setAvis(null);
    setNote(null);
    toutes.forEach(oublier);
  };
  const remplacer = (j: Jointe, nom: string, blob: Blob) => {
    URL.revokeObjectURL(j.url);
    setJointes((l) =>
      l.map((x) => (x.cle === j.cle ? { ...x, nom, blob, url: URL.createObjectURL(blob), ref: undefined } : x)),
    );
  };

  /** Envoie les images au moteur ; leurs références, ou `null` (l'avis dit
   * pourquoi). Celles qui y sont déjà ne repartent pas. */
  const televerser = async (): Promise<ImageRef[] | null> => {
    setEnvoi(true);
    setAvis(null);
    try {
      const refs: ImageRef[] = [];
      for (const j of jointes()) {
        const ref = j.ref ?? (await api.images.ajouter(projet, j.blob, j.nom));
        setJointes((l) => l.map((x) => (x.cle === j.cle ? { ...x, ref } : x)));
        refs.push(ref);
      }
      return refs;
    } catch (e) {
      setAvis(tr("Message non envoyé : {errorText}", { errorText: errorText(e) }));
      return null;
    } finally {
      setEnvoi(false);
    }
  };

  // ---- Captures de `binome capture` ----------------------------------------

  const vues = new Set<string>();
  createEffect(
    on([() => chat().captures, () => jointes().length, reglages], ([captures]) => {
      if (!captures || !reglages.latest) return;
      // Jointe ou écartée dans un autre onglet : elle quitte aussi celui-ci.
      const restent = new Set(captures.map((c) => c.id));
      const parties = untrack(jointes).filter((j) => j.capture && !restent.has(j.capture));
      if (parties.length > 0 && !untrack(envoi)) {
        setJointes((l) => l.filter((j) => !parties.includes(j)));
        for (const j of parties) URL.revokeObjectURL(j.url);
      }
      const neuves = captures.filter((c) => !vues.has(c.id));
      if (neuves.length === 0) return;
      props.ouvrir();
      const prises = neuves.slice(0, Math.max(0, untrack(libres)));
      if (prises.length < neuves.length) {
        setAvis(tr("Une capture attend : envoie ou retire d'abord des images déjà jointes."));
      }
      for (const c of prises) {
        vues.add(c.id);
        void essayer(async () => {
          const image = await lireImage(await api.images.lireCapture(projet, c.id), c.name, limites().maxMb * MO).catch(
            (e) => {
              void api.images.retirerCapture(projet, c.id).catch(() => undefined);
              throw e;
            },
          );
          ajouter(image.nom, image.blob, c.id);
        });
      }
    }),
  );

  // ---- Partage d'écran -----------------------------------------------------

  let ouverture = false;
  const ouvrirPartage = async () => {
    if (ouverture || partage()) return;
    ouverture = true;
    setAvis(null);
    try {
      setPartage(await partager(() => setPartage(null)));
      props.ouvrir();
    } catch {
      setAvis(tr("Partage refusé ou annulé : rien n'est capturé."));
    } finally {
      ouverture = false;
    }
  };
  const place = () => {
    if (libres() > 0) return true;
    setAvis(trier([{ name: "", type: "image/png" }], 0, limites().maxCount).avis);
    return false;
  };
  const capturer = () =>
    essayer(async () => {
      const p = partage();
      props.ouvrir();
      if (!p || clip() || !place()) return;
      setAvis(null);
      const image = await photographier(p, "capture", limites().maxMb * MO);
      ajouter(image.nom, image.blob);
    });
  const lancerClip = () =>
    essayer(async () => {
      const p = partage();
      if (!p || clip() || !place()) return;
      setAvis(null);
      setClip(true);
      try {
        const max = Math.min(limites().clipFrames, libres());
        const images = await filmer(p, limites().clipSeconds, max, limites().maxMb * MO, () => partage() === p);
        for (const i of images.slice(0, Math.max(0, libres()))) ajouter(i.nom, i.blob);
      } finally {
        setClip(false);
      }
    });

  // Le raccourci capture le partage ouvert ; sans partage, il le demande.
  const surTouche = (e: KeyboardEvent) => {
    if (e.repeat || retouche() || !partagePossible() || !matchesShortcut(e, limites().shortcut)) return;
    e.preventDefault();
    void (partage() ? capturer() : ouvrirPartage());
  };
  const surReglages = () => void refetch();
  onMount(() => {
    window.addEventListener("keydown", surTouche);
    window.addEventListener(REGLAGES_CHANGES, surReglages);
  });
  onCleanup(() => {
    window.removeEventListener("keydown", surTouche);
    window.removeEventListener(REGLAGES_CHANGES, surReglages);
    // Quitter le projet arrête le partage.
    partage()?.arreter();
    for (const j of jointes()) URL.revokeObjectURL(j.url);
  });

  // ---- Qui lit les images ? ------------------------------------------------

  // Ce que les harness ont annoncé : demandé à la première image jointe.
  const [decouverte] = createResource(
    () => jointes().length > 0,
    () => api.harnesses().catch(() => undefined),
  );
  const lit = (id: string) => {
    const agent = props.agents().find((a) => a.id === id);
    return imagesSelonHarness(chat().images[id], agent?.harness ?? "", decouverte.latest?.harnesses);
  };
  const lue = createMemo(() => lecture(props.destinataires(), props.mentionnables(), lit));
  const commande = () => estCommandeBinome(props.texte(), props.mentionnables());
  const avertissement = () => (jointes().length > 0 && !quandMeme() && !commande() ? texteLecture(lue()) : null);
  /** L'envoi attend un choix : un destinataire ne lit pas les images. */
  const bloque = () => avertissement() !== null && lue().refusent.length > 0;
  // Un autre destinataire, un autre choix.
  createEffect(on(() => props.destinataires().map((a) => a.id).join(), () => setQuandMeme(false), { defer: true }));

  return {
    projet,
    canal: props.canal,
    jointes,
    avis,
    note,
    partage,
    clip,
    envoi,
    limites,
    retouche,
    setRetouche,
    joindre,
    retirer,
    remplacer,
    vider,
    televerser,
    ouvrirPartage,
    capturer,
    lancerClip,
    lue,
    commande,
    avertissement,
    bloque,
    accepter: () => setQuandMeme(true),
    adresser: (nom: string) => adresser(props.texte(), props.mentionnables(), nom),
  };
}

/** Le témoin du partage : visible tant qu'il est ouvert, même conversation repliée. */
export function TemoinPartage(props: { c: Captures }) {
  return (
    <Show when={props.c.partage()}>
      {(p) => (
        <div class="partage" role="status" aria-label={tr("Écran partagé")}>
          <span class="partage-texte">{props.c.clip() ? tr("Clip en cours…") : tr("Écran partagé")}</span>
          <button
            class="small"
            title={props.c.limites().shortcut}
            disabled={props.c.clip()}
            onClick={() => void props.c.capturer()}
          >{tr("Capturer")}</button>
          <button
            class="ghost small"
            title={tr("{clipSeconds} s, les images où l'écran change", { clipSeconds: props.c.limites().clipSeconds })}
            disabled={props.c.clip()}
            onClick={() => void props.c.lancerClip()}
          >{tr("Clip")}</button>
          <button class="ghost small" aria-label={tr("Arrêter le partage")} onClick={() => p().arreter()}>{tr("Arrêter")}</button>
        </div>
      )}
    </Show>
  );
}

/** Les images du message en cours et ce qu'il faut en dire avant l'envoi. */
export function ImagesJointes(props: {
  c: Captures;
  /** Envoie le message ; avec un texte, à la place de celui du champ. */
  envoyer: (texte?: string) => void;
}) {
  const c = props.c;
  return (
    <>
      <Show when={c.jointes().length > 0}>
        <ul class="images-jointes" aria-label={tr("Images à joindre")}>
          <For each={c.jointes()}>
            {(j) => (
              <li>
                <img src={j.url} alt={j.nom} />
                <span class="small">
                  <button class="link small" aria-label={tr("Retoucher {nom}", { nom: j.nom })} disabled={c.envoi()} onClick={() => c.setRetouche(j)}>{tr("Retoucher")}</button>
                  <button class="chip-remove" aria-label={tr("Retirer {nom}", { nom: j.nom })} disabled={c.envoi()} onClick={() => c.retirer(j)}>
                    <Icone nom="fermer" taille={14} />
                  </button>
                </span>
              </li>
            )}
          </For>
        </ul>
      </Show>
      <Show when={c.avertissement()}>
        {(texte) => (
          <div class="images-avertissement small" role={c.bloque() ? "alert" : "note"}>
            <p>{texte()}</p>
            <Show when={c.bloque()}>
              <div class="permission-actions">
                {/* Dans un canal privé, tous les membres reçoivent : on ne détourne pas le message. */}
                <For each={c.canal() === FIL ? c.lue().proposes : []}>
                  {(a) => <button onClick={() => props.envoyer(c.adresser(a.name))}>{tr("Envoyer à {name}", { name: a.name })}</button>}
                </For>
                <button
                  class="ghost"
                  onClick={() => {
                    c.accepter();
                    props.envoyer();
                  }}
                >{tr("Envoyer quand même")}</button>
              </div>
            </Show>
          </div>
        )}
      </Show>
      <Show when={c.note()}>
        <p class="muted small" role="status">{c.note()}</p>
      </Show>
      <Show when={c.avis()}>
        <p class="error small" role="alert">{c.avis()}</p>
      </Show>
      <Show when={c.retouche()} keyed>
        {(j) => (
          <EditeurImage
            nom={j.nom}
            blob={j.blob}
            maxOctets={c.limites().maxMb * MO}
            onClose={() => c.setRetouche(null)}
            onValider={(image) => {
              c.remplacer(j, image.nom, image.blob);
              c.setRetouche(null);
            }}
          />
        )}
      </Show>
    </>
  );
}

/** Les boutons du compositeur : choisir une image, une photo, partager. */
export function BoutonsImage(props: { c: Captures }) {
  const Choix = (p: { nom: string; icone: NomIcone; photo?: boolean }) => {
    let champ: HTMLInputElement | undefined;
    return (
      <>
        <button class="icon" aria-label={p.nom} title={tr("Joindre une {nom}", { nom: p.nom.toLowerCase() })} onClick={() => champ?.click()}>
          <Icone nom={p.icone} />
        </button>
        <input
          ref={champ}
          type="file"
          accept="image/*"
          multiple={!p.photo}
          capture={p.photo ? "environment" : undefined}
          hidden
          aria-label={tr("{nom} à joindre", { nom: p.nom })}
          onChange={(e) => {
            const fichiers = [...(e.currentTarget.files ?? [])];
            // Choisir deux fois le même fichier doit marcher.
            e.currentTarget.value = "";
            void props.c.joindre(fichiers);
          }}
        />
      </>
    );
  };
  return (
    <div class="chat-images">
      <Choix nom={tr("Image")} icone="image" />
      <Show when={photoPossible()}>
        <Choix nom={tr("Photo")} icone="camera" photo />
      </Show>
      <Show when={partagePossible() && !props.c.partage()}>
        <button
          class="icon"
          aria-label={tr("Partager l'écran")}
          title={tr("Partager l'écran ({shortcut})", { shortcut: props.c.limites().shortcut })}
          onClick={() => void props.c.ouvrirPartage()}
        >
          <Icone nom="ecran" />
        </button>
      </Show>
    </div>
  );
}
