import { For, Show, createSignal, onCleanup, onMount } from "solid-js";

import { Cadre, Point, cadre, mosaique, versImage } from "../captures";
import { errorText } from "../dossiers";
import Modal from "./Modal";
import { Image, encoder, toile } from "./imagesNavigateur";
import { tr } from "../langues/langue";

type Outil = "recadrer" | "flouter" | "dessiner";
type Geste = { t: "recadrer"; zone: Cadre } | { t: "flouter"; zone: Cadre } | { t: "dessiner"; points: Point[] };

const OUTILS: { id: Outil; nom: string; aide: string }[] = [
  { id: "recadrer", nom: tr("Recadrer"), aide: tr("Trace le cadre à garder.") },
  { id: "flouter", nom: tr("Flouter"), aide: tr("Trace la zone à flouter : ses pixels sont effacés, l'original ne part pas.") },
  { id: "dessiner", nom: tr("Dessiner"), aide: tr("Dessine sur l'image.") },
];

/** Recadrer, flouter une zone, dessiner, avant l'envoi. L'image validée
 * remplace l'autre dans le message ; l'original n'a jamais quitté la page. */
export default function EditeurImage(props: {
  nom: string;
  blob: Blob;
  maxOctets: number;
  onClose: () => void;
  onValider: (image: Image) => void;
}) {
  const [outil, setOutil] = createSignal<Outil>("recadrer");
  const [gestes, setGestes] = createSignal<Geste[]>([]);
  const [zone, setZone] = createSignal<Cadre | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [pret, setPret] = createSignal(false);
  let vue!: HTMLCanvasElement;
  let original: ImageBitmap | undefined;
  let debut: Point | null = null;
  let trait: Point[] = [];

  onMount(async () => {
    try {
      original = await createImageBitmap(props.blob);
      peindre([]);
      setPret(true);
    } catch (e) {
      setErreur(errorText(e));
    }
  });
  onCleanup(() => original?.close());

  /** Couleur du trait : `color` est calculée, ce qu'une variable du thème
   * (light-dark…) n'est pas ; le canevas ne la comprendrait pas. */
  const tracer = (ctx: CanvasRenderingContext2D, points: Point[]) => {
    ctx.strokeStyle = getComputedStyle(vue).color;
    ctx.lineWidth = Math.max(3, Math.max(ctx.canvas.width, ctx.canvas.height) / 250);
    ctx.lineCap = ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(points[0].x, points[0].y);
    for (const p of points) ctx.lineTo(p.x, p.y);
    ctx.stroke();
  };

  /** Rejoue tous les gestes depuis l'original, hors de l'écran, puis montre. */
  const peindre = (liste: Geste[]) => {
    if (!original) return;
    let ctx = toile(original.width, original.height);
    ctx.drawImage(original, 0, 0);
    for (const g of liste) {
      if (g.t === "dessiner") tracer(ctx, g.points);
      else {
        const { x, y, w, h } = g.zone;
        const pixels = ctx.getImageData(x, y, w, h);
        if (g.t === "recadrer") ctx = toile(w, h);
        else mosaique(pixels.data, w, { x: 0, y: 0, w, h });
        ctx.putImageData(pixels, g.t === "recadrer" ? 0 : x, g.t === "recadrer" ? 0 : y);
      }
    }
    vue.width = ctx.canvas.width;
    vue.height = ctx.canvas.height;
    vue.getContext("2d")!.drawImage(ctx.canvas, 0, 0);
  };
  const noter = (liste: Geste[]) => {
    setGestes(liste);
    peindre(liste);
  };

  const point = (e: PointerEvent) => versImage(e.clientX, e.clientY, vue.getBoundingClientRect(), vue.width, vue.height);
  const appuyer = (e: PointerEvent) => {
    if (!pret() || e.button !== 0) return;
    vue.setPointerCapture(e.pointerId);
    debut = point(e);
    trait = [debut];
  };
  const bouger = (e: PointerEvent) => {
    if (!debut) return;
    const p = point(e);
    if (outil() === "dessiner") {
      tracer(vue.getContext("2d")!, [trait[trait.length - 1], p]);
      trait.push(p);
    } else setZone(cadre(debut, p, vue.width, vue.height));
  };
  const lacher = (e: PointerEvent) => {
    if (!debut) return;
    const o = outil();
    const z = cadre(debut, point(e), vue.width, vue.height);
    debut = null;
    setZone(null);
    if (o === "dessiner") noter([...gestes(), { t: o, points: trait }]);
    else if (z) noter([...gestes(), { t: o, zone: z }]);
  };
  const abandonner = () => {
    debut = null;
    setZone(null);
    peindre(gestes());
  };

  const valider = async () => {
    if (gestes().length === 0) return props.onClose();
    try {
      props.onValider(await encoder(vue, props.blob.type, props.nom, props.maxOctets));
    } catch (e) {
      setErreur(errorText(e));
    }
  };
  const pour = (v: number, total: number) => `${(100 * v) / total}%`;

  return (
    <Modal title={tr("Retoucher {nom}", { nom: props.nom })} wide onClose={props.onClose}>
      <div class="editeur-outils" role="radiogroup" aria-label={tr("Outil")}>
        <For each={OUTILS}>
          {(o) => (
            <button role="radio" class="ghost small" classList={{ active: outil() === o.id }} aria-checked={outil() === o.id} onClick={() => setOutil(o.id)}>
              {o.nom}
            </button>
          )}
        </For>
        <button class="ghost small" disabled={gestes().length === 0} onClick={() => noter(gestes().slice(0, -1))}>{tr("Annuler le geste")}</button>
      </div>
      <p class="muted small">{OUTILS.find((o) => o.id === outil())!.aide}</p>
      <div class="editeur-image">
        <canvas
          ref={vue}
          aria-label={tr("Image à retoucher")}
          onPointerDown={appuyer}
          onPointerMove={bouger}
          onPointerUp={lacher}
          onPointerCancel={abandonner}
        />
        <Show when={zone()}>
          {(z) => (
            <div
              class="editeur-zone"
              style={{
                left: pour(z().x, vue.width),
                top: pour(z().y, vue.height),
                width: pour(z().w, vue.width),
                height: pour(z().h, vue.height),
              }}
            />
          )}
        </Show>
      </div>
      <Show when={erreur()}>
        <p class="error small" role="alert">{erreur()}</p>
      </Show>
      <div class="picker-actions">
        <button disabled={!pret()} onClick={() => void valider()}>{tr("Joindre")}</button>
        <button class="ghost" onClick={props.onClose}>{tr("Annuler")}</button>
      </div>
    </Modal>
  );
}
