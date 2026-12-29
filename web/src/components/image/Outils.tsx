// Le panneau Outils (docs/images.md § 2) : les opérations s'empilent, chacune se
// règle, se masque, se déplace ou se retire.

import { For, Index, type JSX, Match, Show, Switch, createSignal } from "solid-js";

import {
  BLANC, COTE_MAX, CURSEURS, MAX_OPERATIONS, NOIR, type NomOp, OPERATIONS, type Operation, PROPORTIONS, TOLERANCE, type Taille, type Zone,
  ajouter, auxProportions, deplacer, enParts, masquer, nomDeOp, opNeuve, rapportDe, regler, resumer, retirer, tournerDe,
} from "../../image";
import { Choix } from "../Champs";
import Icone from "../Icone";
import { defilerVers } from "../fichier/defiler";
import { Bouton, Segments } from "../fichier/Outils";
import { ChampsZone } from "./CadreZone";
import { tr } from "../../langues/langue";

const TOUTE: Zone = [0, 0, 1, 1];
const ZONE: Zone = [0.25, 0.25, 0.5, 0.5];

export interface Pile {
  /** Avec le geste en cours. */
  pile: () => Operation[];
  /** Montre un réglage pendant que la main bouge ; `null` : l'oublie. */
  essayer: (pile: Operation[] | null) => void;
  /** Écrit dans l'état de la carte ; une même `suite` s'annule d'un coup. */
  ecrire: (pile: Operation[], message: string, suite?: string) => void;
  /** L'opération dépliée, et celle dont la zone se règle sur l'image. */
  ouverte: () => number | null;
  ouvrir: (i: number | null) => void;
  enZone: () => number | null;
  setEnZone: (i: number | null) => void;
  /** L'image telle qu'elle est montrée. */
  taille: () => Taille | null;
  proportions: () => string;
  setProportions: (id: string) => void;
}

/** Ces zones-là font l'opération : elles se règlent dès qu'on l'ouvre. */
const parZone = (op: NomOp) => op === "recadrer" || op === "cacher";

export default function Outils(props: { p: Pile }) {
  const { p } = props;
  let panneau!: HTMLDivElement;
  const ouvrir = (i: number | null, op = i === null ? null : p.pile()[i].op) => {
    p.ouvrir(i);
    p.setProportions("libre");
    p.setEnZone(op && parZone(op) ? i : null);
  };
  const poserNeuve = (op: NomOp) => {
    const pile = ajouter(p.pile(), opNeuve(op, p.taille() ?? undefined));
    if (!pile) return;
    p.ecrire(pile, tr("{nomDeOp} : retouche ajoutée", { nomDeOp: nomDeOp(op) }));
    ouvrir(pile.length - 1, op);
    requestAnimationFrame(() => {
      const ligne = panneau.querySelector(".image-op:last-child");
      const vue = panneau.closest<HTMLElement>(".image-panneau-corps");
      if (ligne && vue) defilerVers(vue, ligne, "proche");
    });
  };
  const bouger = (i: number, pas: 1 | -1) => {
    const ouverte = p.ouverte();
    const op = ouverte === null ? null : p.pile()[ouverte].op;
    p.ecrire(deplacer(p.pile(), i, pas), tr("retouche déplacée"));
    if (ouverte === i) ouvrir(i + pas, op);
    else if (ouverte === i + pas) ouvrir(i, op);
  };
  const oter = (i: number) => {
    const ouverte = p.ouverte();
    if (ouverte !== null && ouverte >= i) ouvrir(null);
    p.ecrire(retirer(p.pile(), i), tr("retouche retirée"));
  };
  return (
    <div ref={panneau} class="image-outils">
      <div class="image-ajouter" role="group" aria-label={tr("Ajouter une retouche")}>
        <For each={OPERATIONS}>
          {(o) => (
            <button class="court" title={o.aide} disabled={p.pile().length >= MAX_OPERATIONS} onClick={() => poserNeuve(o.op)}>
              <Icone nom={o.icone} taille={14} />
              {o.nom}
            </button>
          )}
        </For>
      </div>
      <Show
        when={p.pile().length > 0}
        fallback={
          <p class="image-aide">{tr("Choisis une retouche : elle se voit aussitôt, et le fichier ne change pas tant que tu n'enregistres pas. Rien n'est inventé, ce sont des calculs exacts.")}</p>
        }
      >
        <ol class="image-pile" aria-label={tr("Retouches, dans l'ordre")}>
          <Index each={p.pile()}>
            {(o, i) => (
              <li class="image-op" classList={{ masquee: !!o().masquee, ouverte: p.ouverte() === i }}>
                <div class="image-op-tete">
                  <button class="image-op-nom" aria-expanded={p.ouverte() === i} onClick={() => ouvrir(p.ouverte() === i ? null : i)}>
                    <span class="code-chevron" classList={{ ouvert: p.ouverte() === i }}>
                      <Icone nom="chevron" taille={12} />
                    </span>
                    <span>
                      <strong>{nomDeOp(o().op)}</strong>
                      <span class="image-op-detail">{o().masquee ? tr("masquée") : resumer(o())}</span>
                    </span>
                  </button>
                  <span class="image-op-gestes">
                    <Bouton nom="oeil" libelle={`${o().masquee ? tr("Remettre") : tr("Masquer")} ${nomDeOp(o().op)}`} actif={!o().masquee} onClick={() => p.ecrire(masquer(p.pile(), i), tr("retouche masquée ou remise"))} />
                    <Show when={p.pile().length > 1}>
                      <Bouton nom="monter" libelle={tr("Appliquer {nomDeOp} plus tôt", { nomDeOp: nomDeOp(o().op) })} disabled={i === 0} onClick={() => bouger(i, -1)} />
                      <Bouton nom="descendre" libelle={tr("Appliquer {nomDeOp} plus tard", { nomDeOp: nomDeOp(o().op) })} disabled={i === p.pile().length - 1} onClick={() => bouger(i, 1)} />
                    </Show>
                    <Bouton nom="supprimer" libelle={tr("Retirer {nomDeOp}", { nomDeOp: nomDeOp(o().op) })} onClick={() => oter(i)} />
                  </span>
                </div>
                <Show when={p.ouverte() === i}>
                  <Reglages p={p} o={o()} i={i} />
                </Show>
              </li>
            )}
          </Index>
        </ol>
      </Show>
      <Show when={p.pile().length >= MAX_OPERATIONS}>
        <p class="image-aide">{tr("C'est plein : {MAX_OPERATIONS} retouches au plus. Enregistre une copie pour continuer dessus.", { MAX_OPERATIONS })}</p>
      </Show>
    </div>
  );
}

function Reglages(props: { p: Pile; o: Operation; i: number }) {
  const { p } = props;
  /** L'opération, quand elle est de cette sorte. */
  const est = <N extends NomOp>(...noms: N[]) => (noms.includes(props.o.op as N) ? (props.o as Extract<Operation, { op: N }>) : false);
  const poser = (plus: object, suite?: string) => p.ecrire(regler(p.pile(), props.i, plus), tr("{nomDeOp} : réglage", { nomDeOp: nomDeOp(props.o.op) }), suite);
  const zone = () => ("zone" in props.o ? props.o.zone : undefined);
  const surImage = () => p.enZone() === props.i;
  const champs = () => props.o as unknown as Record<string, number | undefined>;

  const Curseur = (c: { champ: string; nom: string; min: number; max: number; pas?: number; defaut?: number }) => {
    const valeur = () => champs()[c.champ] ?? c.defaut ?? 0;
    return (
      <label class="image-curseur">
        <span>{c.nom}</span>
        <span class="mono" aria-hidden="true">{String(valeur()).replace("-", "−").replace(".", ",")}</span>
        <input
          type="range"
          min={c.min}
          max={c.max}
          step={c.pas ?? 1}
          value={valeur()}
          onInput={(e) => p.essayer(regler(p.pile(), props.i, { [c.champ]: Number(e.currentTarget.value) }))}
          onChange={(e) => poser({ [c.champ]: Number(e.currentTarget.value) }, `image ${props.i} ${c.champ}`)}
        />
      </label>
    );
  };
  const Couleur = (c: { nom: string; valeur: string }) => (
    <label class="image-ligne">
      {c.nom}
      <input type="color" value={c.valeur} onChange={(e) => poser({ couleur: e.currentTarget.value })} />
    </label>
  );
  const SurImage = (c: { children: JSX.Element }) => (
    <button class="court" aria-pressed={surImage()} onClick={() => p.setEnZone(surImage() ? null : props.i)}>
      <Icone nom="rectangle" taille={14} />
      {c.children}
    </button>
  );
  const Zone_ = () => (
    <Show when={zone()}>
      {(z) => (
        <>
          <div class="image-ligne">
            <span class="muted">{surImage() ? tr("Trace, déplace ou tire le cadre sur l'image.") : tr("Le résultat est montré.")}</span>
            <SurImage>{surImage() ? tr("Voir le résultat") : tr("Régler sur l'image")}</SurImage>
          </div>
          <ChampsZone zone={z()} onPose={(n) => poser({ zone: n })} />
        </>
      )}
    </Show>
  );

  return (
    <div class="image-reglages">
      <Switch>
        <Match when={est("recadrer")}>
          <Show when={surImage()}>
            <label class="image-ligne">
              {tr("Proportions")}
              <Choix
                valeur={p.proportions()}
                options={PROPORTIONS.map((x) => ({ valeur: x.id, libelle: x.libelle }))}
                onChange={(id) => {
                  p.setProportions(id);
                  const rapport = p.taille() && rapportDe(id, p.taille()!);
                  if (rapport) poser({ zone: auxProportions(TOUTE, rapport) });
                }}
              />
            </label>
          </Show>
          <Zone_ />
        </Match>
        <Match when={est("tourner")}>
          {(o) => (
            <>
              <div class="image-ligne">
                <button class="court" onClick={() => poser({ degres: tournerDe(o().degres, -90) })}>
                  <Icone nom="annuler" taille={14} />
                  {tr("Quart à gauche")}
                </button>
                <button class="court" onClick={() => poser({ degres: tournerDe(o().degres, 90) })}>
                  <Icone nom="retablir" taille={14} />
                  {tr("Quart à droite")}
                </button>
              </div>
              <Curseur champ="degres" nom={tr("Angle (degrés)")} min={-180} max={180} pas={0.5} />
              <p class="image-aide">{tr("Hors d'un quart de tour, les coins vides sont coupés.")}</p>
            </>
          )}
        </Match>
        <Match when={est("retourner")}>
          {(o) => (
            <Segments
              libelle={tr("Sens")}
              valeur={o().sens}
              options={[{ id: "horizontal", libelle: tr("Gauche et droite") }, { id: "vertical", libelle: tr("Haut et bas") }]}
              onChange={(sens) => poser({ sens })}
            />
          )}
        </Match>
        <Match when={est("redimensionner")}>{(o) => <Dimensions o={o()} taille={p.taille()} onPose={poser} />}</Match>
        <Match when={est("lumiere", "couleurs", "nettete", "flou")}>
          {(o) => (
            <>
              <For each={CURSEURS[o().op]}>{(c) => <Curseur {...c} />}</For>
              <Show when={o().op === "couleurs"}>
                <button class="court" onClick={() => poser({ saturation: -100 })}>{tr("Noir et blanc")}</button>
              </Show>
              <label class="image-case">
                <input
                  type="checkbox"
                  checked={!!zone()}
                  onChange={(e) => {
                    const oui = e.currentTarget.checked;
                    poser({ zone: oui ? ZONE : undefined });
                    p.setEnZone(oui ? props.i : null);
                  }}
                />
                {tr("Seulement dans une zone")}
              </label>
              <Zone_ />
            </>
          )}
        </Match>
        <Match when={est("cacher")}>
          {(o) => (
            <>
              <Couleur nom={tr("Couleur")} valeur={o().couleur ?? NOIR} />
              <Zone_ />
            </>
          )}
        </Match>
        <Match when={est("fondTransparent")}>
          {(o) => (
            <>
              <label class="image-case">
                <input type="checkbox" checked={!o().couleur} onChange={(e) => poser({ couleur: e.currentTarget.checked ? undefined : BLANC })} />
                {tr("Trouver la couleur d'après les bords")}
              </label>
              <Show when={o().couleur}>{(c) => <Couleur nom={tr("Couleur à effacer")} valeur={c()} />}</Show>
              <Curseur champ="tolerance" nom={tr("Tolérance")} min={0} max={100} defaut={TOLERANCE} />
              <p class="image-aide">{tr("Monte-la s'il reste du fond ; baisse-la si le sujet s'efface.")}</p>
            </>
          )}
        </Match>
        <Match when={est("fondUni")}>{(o) => <Couleur nom={tr("Couleur du fond")} valeur={o().couleur} />}</Match>
      </Switch>
    </div>
  );
}

function Dimensions(props: { o: Extract<Operation, { op: "redimensionner" }>; taille: Taille | null; onPose: (plus: object) => void }) {
  const [libres, setLibres] = createSignal(!!props.o.largeur && !!props.o.hauteur);
  const rapport = () => (props.taille ? enParts(1, props.taille) : 1);
  const Cote = (c: { nom: string; champ: "largeur" | "hauteur"; autre: "largeur" | "hauteur" }) => (
    <label>
      {tr("{nom} (px)", { nom: c.nom })}
      <input
        type="number"
        min={1}
        max={COTE_MAX}
        placeholder={tr("auto")}
        value={props.o[c.champ] ?? ""}
        onChange={(e) => {
          const n = Math.round(Number(e.currentTarget.value));
          if (!(n >= 1)) e.currentTarget.value = String(props.o[c.champ] ?? "");
          else props.onPose({ [c.champ]: Math.min(COTE_MAX, n), ...(!libres() && { [c.autre]: undefined }) });
        }}
      />
    </label>
  );
  return (
    <>
      <div class="image-champs">
        <Cote nom={tr("Largeur")} champ="largeur" autre="hauteur" />
        <Cote nom={tr("Hauteur")} champ="hauteur" autre="largeur" />
      </div>
      <label class="image-case">
        <input
          type="checkbox"
          checked={!libres()}
          onChange={(e) => {
            setLibres(!e.currentTarget.checked);
            const l = props.o.largeur ?? Math.max(1, Math.round(props.o.hauteur! / rapport()));
            props.onPose(libres() ? { largeur: l, hauteur: props.o.hauteur ?? Math.max(1, Math.round(l * rapport())) } : { largeur: l, hauteur: undefined });
          }}
        />
        {tr("Garder les proportions")}
      </label>
    </>
  );
}
