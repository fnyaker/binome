// Les réglages d'un bureau Hublot (docs/hublot.md, § 5) : ceux de l'image, qui
// s'appliquent aussitôt, et ceux qui le rouvrent, sur un bouton seulement.

import { For, Show, createSignal } from "solid-js";

import { api } from "../api";
import { errorText } from "../dossiers";
import {
  type Direct,
  MAX,
  MIN,
  type Reglages,
  type ReglagesBureau,
  avecCourante,
  ecrireManifeste,
  ecrireTaille,
  lireManifeste,
  lirePaquets,
} from "../hublot/carte";
import type { Qualite } from "../hublot/messages";
import * as S from "../schema";
import type { ProjectSync } from "../sync";
import Icone from "./Icone";

type Manuelle = Extract<Qualite, { mode: "manuelle" }>;

const TAILLES: [string, string][] = [
  ["1280x720", "1280 × 720"],
  ["1280x800", "1280 × 800"],
  ["1600x900", "1600 × 900"],
  ["1920x1080", "1920 × 1080"],
  ["2560x1440", "2560 × 1440"],
  ["390x844", "Téléphone, 390 × 844"],
];
const DIRECT: [Direct, string][] = [
  ["demande", "Quand je le lance"],
  ["visible", "Dès que je vois la carte"],
  ["agent", "Aussi quand un agent s'en sert"],
];
const MANUELLE: Manuelle = { mode: "manuelle", images: 30, debit: 4000, nettete: 25 };
const IMAGES: [number, string][] = [
  [5, "5, très saccadé"],
  [15, "15, un peu saccadé"],
  [30, "30, fluide"],
  [60, "60, très fluide"],
];
const DEBITS: [number, string][] = [
  [1000, "1 Mbit/s, connexion lente"],
  [2000, "2 Mbit/s"],
  [4000, "4 Mbit/s"],
  [8000, "8 Mbit/s"],
  [16_000, "16 Mbit/s"],
  [0, "Sans limite"],
];
const NETTETES: [number, string][] = [
  [12, "La plus fine"],
  [20, "Fine"],
  [25, "Bonne"],
  [32, "Moyenne"],
  [40, "Légère"],
];
const PROJET: [ReglagesBureau["projet"], string][] = [
  ["aucun", "Il ne le voit pas"],
  ["lire", "Il peut le lire"],
  ["ecrire", "Il peut le lire et le modifier"],
];
const VIE: [ReglagesBureau["vie"], string][] = [
  ["vue", "Tant qu'on s'en sert"],
  ["ouverte", "Tant que le projet est ouvert"],
  ["toujours", "Toujours, même projet fermé"],
];

/** Une liste de choix, avec son nom. */
function Choix<T extends string | number>(props: { nom: string; choix: [T, string][]; valeur: T; onChange: (v: T) => void }) {
  return (
    <label class="field">
      {props.nom}
      <select onChange={(e) => props.onChange(props.choix[e.currentTarget.selectedIndex][0])}>
        <For each={props.choix}>
          {([v, libelle]) => (
            <option value={v} selected={v === props.valeur}>
              {libelle}
            </option>
          )}
        </For>
      </select>
    </label>
  );
}

export default function HublotReglages(props: {
  sync: ProjectSync;
  id: string;
  reglages: Reglages;
  /** Les réglages communs à toutes les cartes. */
  onCarte?: () => void;
  onFermer: () => void;
}) {
  const { sync } = props;
  const el = () => sync.state.elements[props.id];
  const ecrire = (cle: "taille" | "qualite" | "direct", valeur: unknown) =>
    sync.edit((d) => S.ecrireEtatCarte(d, props.id, cle, valeur), "réglages du bureau", props.id);

  const taille = () => `${props.reglages.taille.largeur}x${props.reglages.taille.hauteur}`;
  const [libre, setLibre] = createSignal(!TAILLES.some(([t]) => t === taille()));
  const changerTaille = (t: string) => {
    setLibre(t === "libre");
    if (t !== "libre") ecrire("taille", t);
  };
  let largeur!: HTMLInputElement;
  let hauteur!: HTMLInputElement;
  const tailleLibre = (e: Event) => {
    e.preventDefault();
    const t = ecrireTaille(largeur.valueAsNumber, hauteur.valueAsNumber);
    if (t) ecrire("taille", t);
    // Ramenée à ce que le bureau accepte, la taille se relit dans les champs.
    [largeur.valueAsNumber, hauteur.valueAsNumber] = [props.reglages.taille.largeur, props.reglages.taille.hauteur];
  };

  const manuelle = () => (props.reglages.qualite.mode === "manuelle" ? props.reglages.qualite : null);
  const regler = (q: Partial<Manuelle>) => ecrire("qualite", { ...(manuelle() ?? MANUELLE), ...q });

  // ---- Ce qui rouvre le bureau

  const actuel = () => lireManifeste(el()?.manifeste);
  /** Ce que l'humain a changé, pas encore appliqué. */
  const [change, setChange] = createSignal<Partial<ReglagesBureau>>({});
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const voulu = (): ReglagesBureau => ({ ...actuel(), ...change() });
  const changer = (c: Partial<ReglagesBureau>) => setChange((avant) => ({ ...avant, ...c }));
  const neuf = () => JSON.stringify(voulu()) !== JSON.stringify(actuel());
  const accord = () => voulu().reseau || voulu().projet !== "aucun" || voulu().paquets.length > 0 || voulu().vie === "toujours";
  const appliquer = async (e: Event) => {
    e.preventDefault();
    setErreur(null);
    setOccupe(true);
    try {
      const { manifeste } = await api.carte.verifierManifeste(ecrireManifeste(el()?.manifeste, voulu()));
      sync.edit((d) => S.remplacerManifeste(d, props.id, manifeste), "réglages du bureau");
      setChange({});
    } catch (e) {
      setErreur(errorText(e));
    }
    setOccupe(false);
  };

  return (
    <section class="hublot-reglages small" aria-label="Réglages du bureau" onPointerDown={(e) => e.stopPropagation()}>
      <header>
        <strong>Réglages du bureau</strong>
        <button class="icon" aria-label="Fermer les réglages" title="Fermer les réglages" onClick={props.onFermer}>
          <Icone nom="fermer" taille={16} />
        </button>
      </header>
      <fieldset disabled={sync.readOnly()}>
        <legend>Image</legend>
        <Choix
          nom="Taille de l'écran"
          choix={[...TAILLES, ["libre", "Autre…"]]}
          valeur={libre() ? "libre" : taille()}
          onChange={changerTaille}
        />
        <Show when={libre()}>
          <form class="hublot-taille" onSubmit={tailleLibre}>
            <input ref={largeur} type="number" required min={MIN.largeur} max={MAX.largeur} aria-label="Largeur en points" value={props.reglages.taille.largeur} />
            ×
            <input ref={hauteur} type="number" required min={MIN.hauteur} max={MAX.hauteur} aria-label="Hauteur en points" value={props.reglages.taille.hauteur} />
            <button class="small">Changer la taille</button>
          </form>
        </Show>
        <Choix nom="Montrer en direct" choix={DIRECT} valeur={props.reglages.direct} onChange={(v) => ecrire("direct", v)} />
        <Choix
          nom="Qualité"
          choix={[
            ["auto", "Automatique"],
            ["manuelle", "Je la choisis"],
          ]}
          valeur={props.reglages.qualite.mode}
          onChange={(v) => ecrire("qualite", v === "auto" ? { mode: "auto" } : MANUELLE)}
        />
        <Show when={manuelle()}>
          {(q) => (
            <>
              <Choix nom="Images par seconde" choix={avecCourante(IMAGES, q().images, String)} valeur={q().images} onChange={(images) => regler({ images })} />
              <Choix
                nom="Débit au plus"
                choix={avecCourante(DEBITS, q().debit, (d) => `${(d / 1000).toLocaleString("fr")} Mbit/s`)}
                valeur={q().debit}
                onChange={(debit) => regler({ debit })}
              />
              <Choix nom="Netteté" choix={avecCourante(NETTETES, q().nettete, (n) => `Réglée à ${n}`)} valeur={q().nettete} onChange={(nettete) => regler({ nettete })} />
            </>
          )}
        </Show>
      </fieldset>
      <form onSubmit={appliquer}>
        <fieldset disabled={sync.readOnly() || occupe()}>
          <legend>Bureau</legend>
          <p class="muted">Changer ces réglages rouvre le bureau : les programmes ouverts se ferment. Ses fichiers restent.</p>
          <label class="field">
            Programme de départ
            <input type="text" class="mono" maxLength={1000} placeholder="Aucun" spellcheck={false} autocapitalize="off" value={voulu().depart} onInput={(e) => changer({ depart: e.currentTarget.value })} />
          </label>
          <label class="field">
            Paquets Debian à ajouter
            <input type="text" class="mono" placeholder="gimp firefox-esr" spellcheck={false} autocapitalize="off" value={actuel().paquets.join(" ")} onInput={(e) => changer({ paquets: lirePaquets(e.currentTarget.value) })} />
          </label>
          <label class="field">
            Internet
            <input type="checkbox" checked={voulu().reseau} onChange={(e) => changer({ reseau: e.currentTarget.checked })} />
          </label>
          <Choix nom="Dossier du projet" choix={PROJET} valeur={voulu().projet} onChange={(projet) => changer({ projet })} />
          <Choix nom="Reste allumé" choix={VIE} valeur={voulu().vie} onChange={(vie) => changer({ vie })} />
          <Show when={voulu().vie === "vue"}>
            <label class="field">
              S'éteint sans usage après (minutes)
              <input
                type="number"
                min={1}
                placeholder="Par défaut"
                value={actuel().veille ?? ""}
                onInput={(e) => changer({ veille: e.currentTarget.valueAsNumber || null })}
              />
            </label>
          </Show>
          <Show when={neuf() && accord()}>
            <p class="muted">Binome te demandera ton accord pour ce que ce bureau n'a pas encore le droit de faire.</p>
          </Show>
          <Show when={erreur()}>
            <p class="error" role="alert">
              {erreur()}
            </p>
          </Show>
          <button class="small primary" disabled={!neuf()}>
            Appliquer et rouvrir
          </button>
        </fieldset>
      </form>
      <Show when={props.onCarte}>
        <button class="small ghost" onClick={props.onCarte}>
          Autres réglages de la carte
        </button>
      </Show>
    </section>
  );
}
