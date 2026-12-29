// L'adresse secrète d'un flux (docs/flux.md § 4) : un autre logiciel l'appelle,
// le flux part. Elle ne se lit qu'une fois, à sa création.

import { For, Show, createResource, createSignal } from "solid-js";

import { type AdresseNeuve, api } from "../../api";
import { ilYA } from "../../quand";
import BoutonCopier from "../BoutonCopier";
import { tr } from "../../langues/langue";

export default function AdresseFlux(props: { projet: string; flux: string }) {
  const [lue] = createResource(() => api.flux.adresse(props.projet, props.flux).catch(() => null));
  /** Ce que l'humain vient de faire ici : une lecture qui finit après ne
   * l'efface pas, l'adresse ne se montrant qu'une fois. */
  const [faite, setFaite] = createSignal<ReturnType<typeof lue>>();
  const connue = () => (faite() === undefined ? lue() : faite());
  const [neuve, setNeuve] = createSignal<AdresseNeuve | null>(null);
  /** Ce qu'un second appui confirme : l'ancienne adresse sert peut-être. */
  const [sur, setSur] = createSignal<"changer" | "retirer" | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    setSur(null);
    try {
      await f();
    } catch (e) {
      setErreur((e as Error).message);
    }
  };
  const creer = () =>
    agir(async () => {
      const a = await api.flux.creerAdresse(props.projet, props.flux);
      setNeuve(a);
      setFaite({ cree: a.cree, dernier: a.dernier });
    });
  const retirer = () =>
    agir(async () => {
      await api.flux.retirerAdresse(props.projet, props.flux);
      setNeuve(null);
      setFaite(null);
    });
  return (
    <div class="flux-liste">
      <Show when={erreur()}>
        <p class="error small" role="alert">
          {erreur()}
        </p>
      </Show>
      <Show
        when={connue()}
        fallback={
          <button class="petit" onClick={creer}>{tr("Créer l'adresse")}</button>
        }
      >
        {(a) => (
          <>
            <Show when={neuve()}>
              {(n) => (
                <div class="flux-valeurs" role="group" aria-label={tr("Adresse à copier")}>
                  <span class="small">{tr("Copie-la maintenant : son secret ne sera plus montré.")}</span>
                  <For each={n().adresses}>
                    {(adresse) => (
                      <span class="flux-rangee">
                        <code class="flux-adresse small">{adresse}</code>
                        <BoutonCopier texte={() => adresse} libelle={adresse.startsWith("https:") ? tr("Copier l'adresse distante") : tr("Copier l'adresse")} />
                      </span>
                    )}
                  </For>
                  <span class="muted small">{tr("En POST, avec un corps JSON si le flux attend des valeurs.")}</span>
                </div>
              )}
            </Show>
            <span class="muted small">
              {a().dernier
                  ? tr("Créée {creation}, appelée {appel}.", { creation: ilYA(a().cree, Date.now()), appel: ilYA(a().dernier!, Date.now()) })
                  : tr("Créée {creation}, jamais appelée.", { creation: ilYA(a().cree, Date.now()) })}
            </span>
            <Show
              when={sur()}
              fallback={
                <span class="flux-gestes">
                  <button class="petit" onClick={() => setSur("changer")}>{tr("Changer d'adresse")}</button>
                  <button class="petit danger" onClick={() => setSur("retirer")}>{tr("Retirer l'adresse")}</button>
                </span>
              }
            >
              <span class="small">{tr("Ce qui appelle l'adresse actuelle ne marchera plus.")}</span>
              <span class="flux-gestes">
                <button class="petit danger" onClick={() => (sur() === "changer" ? creer() : retirer())}>
                  {sur() === "changer" ? tr("Changer quand même") : tr("Retirer quand même")}
                </button>
                <button class="petit" onClick={() => setSur(null)}>{tr("Annuler")}</button>
              </span>
            </Show>
          </>
        )}
      </Show>
    </div>
  );
}
