// Le panneau Script (docs/images.md § 3) : ImageMagick ou Python, dans un
// conteneur sans réseau.

import { For, Show } from "solid-js";

import { Segments } from "../fichier/Outils";
import { fragments, tr } from "../../langues/langue";

export type Langage = "sh" | "python";
export type Scripts = Record<Langage, string>;
const MAX = 20_000;

// pas-un-texte : un script
const python = (corps: string) => `import os
from PIL import Image, ImageOps

image = Image.open(os.environ["ENTREE"])
${corps}
image.save(os.environ["SORTIE"])
`;
const EXEMPLES: Record<Langage, { nom: string; script: string }[]> = {
  sh: [
    { nom: tr("Sépia"), script: 'convert "$ENTREE" -sepia-tone 80% "$SORTIE"\n' },
    { nom: tr("Cadre blanc"), script: 'convert "$ENTREE" -bordercolor white -border 40 "$SORTIE"\n' },
    { nom: tr("Texte en bas"), script: `convert "$ENTREE" -gravity south -fill white -stroke black \\\n  -pointsize 48 -annotate +0+30 "${tr("Mon texte")}" "$SORTIE"\n` },
  ],
  python: [
    // pas-un-texte : le script est du code
    { nom: tr("Affiche"), script: python('image = ImageOps.posterize(image.convert("RGB"), 3)') },
    // pas-un-texte : le script est du code
    { nom: tr("Contraste automatique"), script: python('image = ImageOps.autocontrast(image.convert("RGB"), cutoff=1)') },
  ],
};

export default function PanneauScript(props: {
  langage: Langage;
  setLangage: (l: Langage) => void;
  scripts: Scripts;
  setScript: (l: Langage, texte: string) => void;
  enCours: boolean;
  occupe: boolean;
  onLancer: (s: { langage: Langage; script: string }) => void;
}) {
  const script = () => props.scripts[props.langage];
  const trop = () => [...script()].length > MAX;
  return (
    <form
      class="image-formulaire"
      aria-label={tr("Retoucher par un script")}
      onSubmit={(e) => {
        e.preventDefault();
        props.onLancer({ langage: props.langage, script: script() });
      }}
    >
      <Segments
        libelle={tr("Langage")}
        valeur={props.langage}
        options={[{ id: "sh", libelle: tr("ImageMagick") }, { id: "python", libelle: tr("Python") }]}
        onChange={props.setLangage}
      />
      <label class="image-champ">
        {tr("Script")}
        <textarea
          class="mono"
          rows={7}
          spellcheck={false}
          autocapitalize="off"
          placeholder={EXEMPLES[props.langage][0].script}
          value={script()}
          onInput={(e) => props.setScript(props.langage, e.currentTarget.value)}
        />
      </label>
      <Show when={!script().trim()}>
        <div class="image-ligne debut" role="group" aria-label={tr("Partir d'un exemple")}>
          <span class="muted">{tr("Partir d'un exemple :")}</span>
          <For each={EXEMPLES[props.langage]}>
            {(x) => (
              <button type="button" class="court" onClick={() => props.setScript(props.langage, x.script)}>
                {x.nom}
              </button>
            )}
          </For>
        </div>
      </Show>
      <p class="image-aide">
        {fragments(
          tr("L'image se lit dans <code>$ENTREE</code>, le résultat s'écrit dans <code>$SORTIE</code>. Le script tourne dans un conteneur, sans réseau ni accès au projet ; le premier prend quelques minutes, le temps de le construire."),
        ).map((f) => (f.balise ? <code>{f.texte}</code> : f.texte))}
      </p>
      <Show when={props.enCours}>
        <p class="image-aide">{tr("Tes retouches en cours seront d'abord enregistrées dans une copie.")}</p>
      </Show>
      <Show when={trop()}>
        <p class="error small" role="alert">{tr("Ce script est trop long : 20 000 caractères au plus.")}</p>
      </Show>
      <button type="submit" class="court primary" disabled={!script().trim() || trop() || props.occupe}>{tr("Lancer le script")}</button>
    </form>
  );
}
