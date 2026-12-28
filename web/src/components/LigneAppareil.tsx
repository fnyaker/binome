import { Show } from "solid-js";

import { adieu, vuIlYA } from "../acces";
import type { AppareilAssocie } from "../api";
import { Confirmer } from "./Champs";
import { tr } from "../langues/langue";

/** Se retirer son droit de propriétaire, ou tout accès. */
export type Depart = "droit" | "retrait";

/** Un appareil associé : ses droits, et de quoi le retirer. Celui qu'on tient
 * demande plus qu'un second appui : on ne revient pas en arrière depuis lui. */
export default function LigneAppareil(props: {
  a: AppareilAssocie;
  tous: AppareilAssocie[];
  occupe: boolean;
  depart: Depart | null;
  onDepart: (d: Depart | null) => void;
  onPartir: () => void;
  onPermettre: (droits: Partial<Pick<AppareilAssocie, "reglages" | "terminal" | "proprietaire">>) => void;
  onRetirer: () => void;
}) {
  const a = () => props.a;
  return (
    <li data-appareil={a().nom}>
      <div class="element-texte">
        <span class="element-nom">
          {a().nom}
          <Show when={a().cetAppareil}>{" "}{tr("(cet appareil)")}</Show>
        </span>
        <span class="ligne-aide">
          {a().personne ? `${a().personne}, ` : ""}
          {vuIlYA(a().vuLe)}
        </span>
      </div>
      <div class="element-cases">
        <label>
          <input
            type="checkbox"
            aria-label={tr("{nom} est à moi", { nom: a().nom })}
            checked={a().proprietaire}
            disabled={props.occupe}
            onChange={(e) => {
              if (!a().cetAppareil) return props.onPermettre({ proprietaire: e.currentTarget.checked });
              e.currentTarget.checked = true;
              props.onDepart("droit");
            }}
          />
          {tr("À moi")}
        </label>
        <label>
          <input
            type="checkbox"
            aria-label={tr("{nom} peut changer les réglages", { nom: a().nom })}
            checked={a().reglages || a().proprietaire}
            disabled={props.occupe || a().proprietaire}
            onChange={(e) => props.onPermettre({ reglages: e.currentTarget.checked })}
          />
          {tr("Peut changer les réglages")}
        </label>
        <label title={tr("Dans un conteneur, ou sur la machine si tu l'as permis dans « Code et terminal »")}>
          <input
            type="checkbox"
            aria-label={tr("{nom} peut ouvrir un terminal", { nom: a().nom })}
            checked={a().terminal || a().proprietaire}
            disabled={props.occupe || a().proprietaire}
            onChange={(e) => props.onPermettre({ terminal: e.currentTarget.checked })}
          />
          {tr("Peut ouvrir un terminal")}
        </label>
        <Show
          when={a().cetAppareil}
          fallback={<Confirmer nom={tr("Retirer")} titre={tr("Retirer {nom}", { nom: a().nom })} confirme={tr("Retirer pour de bon")} disabled={props.occupe} onOui={props.onRetirer} />}
        >
          <button type="button" class="petit discret" disabled={props.occupe} onClick={() => props.onDepart("retrait")}>{tr("Retirer cet appareil")}</button>
        </Show>
      </div>
      <Show when={props.depart}>
        {(quoi) => (
          <div class="element-depart" role="alertdialog" aria-label={tr("Te retirer toi-même ?")} aria-describedby="element-depart">
            <p id="element-depart">{adieu(quoi(), a().id, props.tous)}</p>
            <button type="button" onClick={() => props.onDepart(null)} ref={(b) => queueMicrotask(() => b.focus())}>{tr("Annuler")}</button>
            <button type="button" class="danger" disabled={props.occupe} onClick={props.onPartir}>
              {quoi() === "droit" ? tr("Il n'est plus à moi") : tr("Me retirer")}
            </button>
          </div>
        )}
      </Show>
    </li>
  );
}
