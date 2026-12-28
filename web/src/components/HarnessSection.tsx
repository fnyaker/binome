import { For, Show, createEffect, createMemo, onCleanup } from "solid-js";

import { ConfigOption, Harness, Discovery, Settings, api } from "../api";
import { COMPACTER_A, avecContexteModele, contexteModele } from "../contexte";
import { absenceOption, harnessPrefs, optionOf, withHarnessPrefs } from "../settings";
import ChampContexte from "./ChampContexte";
import { Choix } from "./Champs";
import { Champ, Groupe, type Lien } from "./Ligne";
import { tr } from "../langues/langue";

/** Relit les harness tant qu'une détection ou une connexion est en cours. */
export function suivreHarness(lire: () => Discovery | undefined, relire: () => unknown) {
  let attente: ReturnType<typeof setTimeout> | undefined;
  createEffect(() => {
    const d = lire();
    clearTimeout(attente);
    if (d && (d.scanning || d.harnesses.some((h) => h.status.state === "connecting"))) attente = setTimeout(relire, 1500);
  });
  onCleanup(() => clearTimeout(attente));
}

/** Suit un élément d'une liste par son id : sa fiche reste en place (et la
 * saisie en cours) quand la liste est enregistrée. */
export function suivi<T extends { id: string }>(liste: () => T[], id: string): () => T {
  return createMemo<T>((avant) => liste().find((x) => x.id === id) ?? avant!);
}

/** Liste déroulante d'une option de session (modèle, effort). `null` : la
 * valeur par défaut du harness. */
export function OptionSelect(
  props: Partial<Lien> & {
    harness: Harness | undefined;
    categorie: "model" | "thought_level";
    value: string | null;
    label: string;
    onChange: (v: string | null) => void;
  },
) {
  const option = (): ConfigOption | undefined => props.harness && optionOf(props.harness, props.categorie);
  const parDefaut = (o: ConfigOption) => o.values.find((v) => v.value === o.currentValue)?.name ?? o.currentValue;
  return (
    <Show when={option()} fallback={<span class="absence">{props.value ?? absenceOption(props.harness)}</span>}>
      {(o) => (
        <Choix
          id={props.id}
          label={props.label}
          valeur={props.value ?? ""}
          options={[
            { valeur: "", libelle: tr("Par défaut ({parDefaut})", { parDefaut: parDefaut(o()) }) },
            ...o().values.map((v) => ({ valeur: v.value, libelle: v.name })),
          ]}
          onChange={(v) => props.onChange(v || null)}
        />
      )}
    </Show>
  );
}

const ETATS = { detected: tr("Détecté"), connecting: tr("Connexion…"), ready: tr("Connecté"), failed: tr("Injoignable") };

/** Les harness du PC, une fiche chacun : utilisé ou non, modèle et effort par
 * défaut, contexte de chaque modèle (docs/contexte.md). */
export default function HarnessSection(props: {
  settings: Settings;
  save: (s: Settings) => Promise<void>;
  discovery: Discovery | undefined;
  relire: () => unknown;
}) {
  const s = () => props.settings;
  const harness = () => props.discovery?.harnesses ?? [];

  const fiche = (id: string) => {
    const a = suivi(harness, id);
    const prefs = () => harnessPrefs(s(), id);
    const modeles = () => optionOf(a(), "model")?.values ?? [];
    const panne = () => {
      const e = a().status;
      return e.state === "failed" ? e.message : null;
    };
    return (
      <article class="fiche" classList={{ eteinte: !prefs().enabled }} data-harness={id}>
        <header class="fiche-tete">
          <label class="fiche-nom">
            <input
              type="checkbox"
              aria-label={tr("Utiliser {name}", { name: a().name })}
              checked={prefs().enabled}
              onChange={(e) => props.save(withHarnessPrefs(s(), id, { enabled: e.currentTarget.checked }))}
            />
            {a().name}
          </label>
          <span class="mono small muted fiche-version">{a().version ?? a().vendor}</span>
          <span class="chip" classList={{ [a().status.state]: prefs().enabled }}>
            {prefs().enabled ? ETATS[a().status.state] : tr("Désactivé")}
          </span>
          <label class="fiche-defaut">
            <input
              type="radio"
              name="default-harness"
              aria-label={tr("{name} par défaut", { name: a().name })}
              disabled={!prefs().enabled}
              checked={s().defaultHarness === id}
              onChange={() => props.save({ ...s(), defaultHarness: id })}
            />
            {tr("Par défaut")}
          </label>
        </header>
        <Show when={prefs().enabled && panne()}>
          <p class="error small fiche-panne">{panne()}</p>
        </Show>
        <div class="fiche-champs">
          <Champ nom={tr("Modèle||d'IA")}>
            {(l) => (
              <OptionSelect
                {...l}
                label={tr("Modèle de {name}", { name: a().name })}
                harness={a()}
                categorie="model"
                value={prefs().model}
                onChange={(model) => props.save(withHarnessPrefs(s(), id, { model }))}
              />
            )}
          </Champ>
          <Champ nom={tr("Effort")}>
            {(l) => (
              <OptionSelect
                {...l}
                label={tr("Effort de {name}", { name: a().name })}
                harness={a()}
                categorie="thought_level"
                value={prefs().effort}
                onChange={(effort) => props.save(withHarnessPrefs(s(), id, { effort }))}
              />
            )}
          </Champ>
        </div>
        <Show when={modeles().length > 0}>
          <details class="fiche-modeles">
            <summary>
              {tr("Contexte de chaque modèle")} <span class="mono small muted">{modeles().length}</span>
            </summary>
            <table>
              <thead>
                <tr>
                  <th>{tr("Modèle||d'IA")}</th>
                  <th>{tr("Contexte max (jetons)")}</th>
                  <th>{tr("Compacter à (%, 0 : jamais)")}</th>
                </tr>
              </thead>
              <tbody>
                <For each={modeles().map((v) => v.value)}>
                  {(modele) => {
                    const nom = () => modeles().find((v) => v.value === modele)?.name ?? modele;
                    const m = () => contexteModele(s(), id, modele);
                    return (
                      <tr data-modele={`${id}/${modele}`}>
                        <td>{nom()}</td>
                        <td>
                          <ChampContexte
                            label={tr("Contexte max de {harness} {modele}", { harness: a().name, modele: nom() })}
                            cle="contextMax"
                            value={m().contextMax}
                            placeholder={tr("annoncé")}
                            onChange={(contextMax) => props.save(avecContexteModele(s(), id, modele, { contextMax }))}
                          />
                        </td>
                        <td>
                          <ChampContexte
                            label={tr("Compacter {harness} {modele} à", { harness: a().name, modele: nom() })}
                            cle="compactAt"
                            value={m().compactAt}
                            placeholder={tr("{pourcent} %", { pourcent: COMPACTER_A })}
                            onChange={(compactAt) => props.save(avecContexteModele(s(), id, modele, { compactAt }))}
                          />
                        </td>
                      </tr>
                    );
                  }}
                </For>
              </tbody>
            </table>
          </details>
        </Show>
      </article>
    );
  };

  return (
    <Groupe
      nu
      titre={tr("Harness")}
      aide={tr("Celui par défaut fournit l'agent « Assistant » des nouveaux projets.")}
      action={
        <button
          class="petit discret"
          disabled={props.discovery?.scanning}
          onClick={async () => {
            await api.scanHarnesses();
            await props.relire();
          }}
        >
          {props.discovery?.scanning ? tr("Détection en cours…") : tr("Relancer la détection")}
        </button>
      }
    >
      <For
        each={harness().map((h) => h.id)}
        fallback={<p class="liste-vide">{props.discovery && !props.discovery.scanning ? tr("Aucun harness trouvé sur ce PC.") : tr("Détection en cours…")}</p>}
      >
        {fiche}
      </For>
    </Groupe>
  );
}
