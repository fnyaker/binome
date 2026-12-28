// Ce qui passe par un modèle d'images (docs/images.md § 4) : créer, ou
// redessiner d'après une consigne. Avant d'appuyer, on lit ce qui part, et où.

import { type JSX, Match, Show, Switch, createSignal } from "solid-js";

import { type Format, FORMATS, type ModelePret, type Zone, ceQuiPart, modeleChoisi } from "../../image";
import { Choix } from "../Champs";
import { Echec } from "../CodeDifference";
import Icone from "../Icone";
import { Segments } from "../fichier/Outils";
import { ChampsZone } from "./CadreZone";

const REGLAGE = "Modèles d'images";

export interface Modeles {
  /** `null` : pas encore lus. */
  liste: () => ModelePret[] | null;
  erreur: () => string | null;
  relire: () => void;
  choisi: () => string | null;
  choisir: (id: string) => void;
  /** Ouvre les Réglages au bon endroit. */
  regler: (reglage: string) => void;
}

/** Montre son contenu s'il y a un modèle ; sinon, dit comment en avoir un. */
export function AvecModele(props: { m: Modeles; children: (modele: () => ModelePret) => JSX.Element }) {
  const { m } = props;
  const modele = () => modeleChoisi(m.liste() ?? [], m.choisi());
  return (
    <Switch>
      <Match when={modele()}>{(x) => props.children(x)}</Match>
      <Match when={m.erreur()}>{(e) => <Echec texte={e()} onReessayer={m.relire} />}</Match>
      <Match when={!m.liste()}>
        <p class="code-attente">Chargement…</p>
      </Match>
      <Match when={m.liste()}>
        <div class="image-sans-modele">
          <strong>Aucun modèle d'images n'est réglé.</strong>
          <p>Il en faut un pour dessiner d'après un texte : un service en ligne (OpenAI, Google Gemini), ou un serveur sur ce PC. D'ici là, rien ne part nulle part.</p>
          <button class="court primary" onClick={() => m.regler(REGLAGE)}>
            Régler un modèle
          </button>
        </div>
      </Match>
    </Switch>
  );
}

/** Le choix du modèle, et ce qu'il reçoit. */
function Destination(props: { m: Modeles; modele: ModelePret; quoi: "description" | "image" | "zone" }) {
  const { m } = props;
  return (
    <>
      <Show when={m.liste()!.length > 1}>
        <label class="image-ligne">
          Modèle
          <Choix brut valeur={props.modele.id} options={m.liste()!.map((x) => ({ valeur: x.id, libelle: x.nom }))} onChange={m.choisir} />
        </label>
      </Show>
      <p class="image-part">
        <Icone nom={props.modele.local ? "ecran" : "reseau"} taille={14} />
        <span>
          {ceQuiPart(props.modele, props.quoi)}
          <Show when={!props.modele.local && !props.modele.cle}>
            {" Aucune clé n'est gardée pour lui : "}
            <button type="button" class="lien-fichier" onClick={() => m.regler(REGLAGE)}>
              donner la clé
            </button>
            .
          </Show>
        </span>
      </p>
    </>
  );
}

/** Ctrl+Entrée envoie, comme dans le fil. */
const envoiClavier = (e: KeyboardEvent & { currentTarget: HTMLTextAreaElement }) => {
  if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey)) return;
  e.preventDefault();
  e.currentTarget.form!.requestSubmit();
};

export function Creer(props: {
  m: Modeles;
  description: string;
  setDescription: (t: string) => void;
  occupe: boolean;
  onCreer: (c: { modele: string; description: string; format: Format; transparent?: boolean }) => void;
}) {
  const [format, setFormat] = createSignal<Format>("carre");
  const [transparent, setTransparent] = createSignal(false);
  return (
    <AvecModele m={props.m}>
      {(modele) => (
        <form
          class="image-formulaire"
          aria-label="Créer une image"
          onSubmit={(e) => {
            e.preventDefault();
            const description = props.description.trim();
            if (description && !props.occupe) props.onCreer({ modele: modele().id, description, format: format(), ...(transparent() && { transparent: true }) });
          }}
        >
          <label class="image-champ">
            Ce que l'image montre
            <textarea
              rows={3}
              placeholder="Un phare breton sous l'orage, à l'aquarelle"
              value={props.description}
              onInput={(e) => props.setDescription(e.currentTarget.value)}
              onKeyDown={envoiClavier}
            />
          </label>
          <div class="image-ligne">
            <Segments libelle="Format" valeur={format()} options={FORMATS} onChange={setFormat} />
          </div>
          <label class="image-case">
            <input type="checkbox" checked={transparent()} onChange={(e) => setTransparent(e.currentTarget.checked)} />
            Fond transparent, si le modèle sait le faire
          </label>
          <Destination m={props.m} modele={modele()} quoi="description" />
          <button type="submit" class="court primary" disabled={!props.description.trim() || props.occupe}>
            Créer l'image
          </button>
        </form>
      )}
    </AvecModele>
  );
}

export default function PanneauModele(props: {
  m: Modeles;
  consigne: string;
  setConsigne: (t: string) => void;
  zone: Zone | null;
  setZone: (z: Zone | null) => void;
  /** Des retouches ne sont pas enregistrées. */
  enCours: boolean;
  occupe: boolean;
  onModifier: (m: { modele: string; description: string; zone?: Zone }) => void;
}) {
  return (
    <AvecModele m={props.m}>
      {(modele) => (
        <form
          class="image-formulaire"
          aria-label="Modifier avec un modèle"
          onSubmit={(e) => {
            e.preventDefault();
            const description = props.consigne.trim();
            if (description && !props.occupe) props.onModifier({ modele: modele().id, description, ...(props.zone && { zone: props.zone }) });
          }}
        >
          <label class="image-champ">
            Ce qu'il faut changer
            <textarea
              rows={3}
              placeholder="Remplace le ciel par un coucher de soleil"
              value={props.consigne}
              onInput={(e) => props.setConsigne(e.currentTarget.value)}
              onKeyDown={envoiClavier}
            />
          </label>
          <label class="image-case">
            <input type="checkbox" checked={!!props.zone} onChange={(e) => props.setZone(e.currentTarget.checked ? [0.25, 0.25, 0.5, 0.5] : null)} />
            Seulement dans une zone
          </label>
          <Show when={props.zone} fallback={<p class="image-aide">Sans zone, le modèle redessine toute l'image : il peut changer d'autres détails, et la taille.</p>}>
            {(z) => (
              <>
                <p class="image-aide">Trace la zone sur l'image. En dehors, rien ne change.</p>
                <ChampsZone zone={z()} onPose={props.setZone} />
              </>
            )}
          </Show>
          <Destination m={props.m} modele={modele()} quoi={props.zone ? "zone" : "image"} />
          <Show when={props.enCours}>
            <p class="image-aide">Tes retouches en cours seront d'abord enregistrées dans une copie.</p>
          </Show>
          <button type="submit" class="court primary" disabled={!props.consigne.trim() || props.occupe}>
            Modifier l'image
          </button>
          <p class="image-aide">Le résultat est un nouveau fichier. Le modèle invente : pour un résultat exact, prends les Outils.</p>
        </form>
      )}
    </AvecModele>
  );
}
