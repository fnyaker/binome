import { For, Show, createEffect, createMemo, createSignal, onCleanup } from "solid-js";

import { ConfigOption, Harness, Discovery, Settings, api } from "../api";
import { COMPACTER_A, avecContexteModele, contexteModele } from "../contexte";
import { choixDeMachine, montrerMachine } from "../choixMachine";
import { errorText } from "../dossiers";
import { type Catalogue, enMouvement } from "../harness";
import { absenceOption, harnessPrefs, optionOf, withHarnessPrefs } from "../settings";
import ChampContexte from "./ChampContexte";
import { Choix } from "./Champs";
import CompteHarness from "./HarnessConnexion";
import HarnessInstaller from "./HarnessInstaller";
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
/** Le choix d'une option de session, dont celle du harness par défaut. */
export function ChoixOption(props: Partial<Lien> & { option: ConfigOption; value: string | null; label: string; onChange: (v: string | null) => void }) {
  const parDefaut = () => props.option.values.find((v) => v.value === props.option.currentValue)?.name ?? props.option.currentValue;
  return (
    <Choix
      id={props.id}
      label={props.label}
      valeur={props.value ?? ""}
      options={[
        { valeur: "", libelle: tr("Par défaut ({parDefaut})", { parDefaut: parDefaut() }) },
        ...props.option.values.map((v) => ({ valeur: v.value, libelle: v.name })),
      ]}
      onChange={(v) => props.onChange(v || null)}
    />
  );
}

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
  return (
    <Show when={option()} fallback={<span class="absence">{props.value ?? absenceOption(props.harness)}</span>}>
      {(o) => (
        <ChoixOption id={props.id} option={o()} label={props.label} value={props.value} onChange={props.onChange} />
      )}
    </Show>
  );
}

const ETATS = { detected: tr("Détecté"), connecting: tr("Connexion…"), ready: tr("Connecté"), failed: tr("Injoignable") };

/** Les harness du PC, une fiche chacun : utilisé ou non, compte, modèle et effort
 * par défaut, contexte de chaque modèle (docs/contexte.md) ; puis ceux qu'on peut
 * installer (docs/harness-serveur.md). */
export default function HarnessSection(props: {
  settings: Settings;
  save: (s: Settings) => Promise<void>;
  discovery: Discovery | undefined;
  relire: () => unknown;
}) {
  const s = () => props.settings;
  // Une lecture ratée garde les fiches, et la connexion ouverte dans l'une d'elles.
  const harness = createMemo<Harness[]>((avant) => props.discovery?.harnesses ?? avant, []);
  const vus = createMemo(() => harness().map((h) => h.id));

  const [catalogue, setCatalogue] = createSignal<Catalogue>();
  const [illisible, setIllisible] = createSignal<string | null>(null, { equals: false });
  const lire = async () => {
    try {
      setCatalogue(await api.harness.catalogue());
      setIllisible(null);
    } catch (e) {
      setIllisible(errorText(e));
    }
  };
  void lire();
  const relire = async () => {
    await Promise.all([lire(), props.relire()]);
  };
  // Se relit tant qu'une installation, une connexion ou une lecture dure.
  let attente: ReturnType<typeof setTimeout> | undefined;
  createEffect(() => {
    const c = catalogue();
    clearTimeout(attente);
    if (illisible()) attente = setTimeout(relire, 3000);
    else if (c && props.discovery && enMouvement(c, vus())) attente = setTimeout(relire, 1000);
  });
  onCleanup(() => clearTimeout(attente));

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
        <Show when={catalogue()?.harness.find((h) => h.id === id)}>
          {(h) => <CompteHarness h={h()} peut={!catalogue()!.refus && h().installe} relire={relire} />}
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
          <Show when={montrerMachine(props.discovery?.machines, prefs().machine)}>
            <Champ nom={tr("Machine")}>
              {(l) => (
                <Choix
                  {...l}
                  label={tr("Machine de {name}", { name: a().name })}
                  valeur={prefs().machine ?? ""}
                  options={choixDeMachine(props.discovery?.machines)}
                  onChange={(m) => props.save(withHarnessPrefs(s(), id, { machine: m || null }))}
                />
              )}
            </Champ>
          </Show>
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
    <>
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
              await relire();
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
      <Show when={illisible()}>
        <p class="error small" role="alert">
          {illisible()}
        </p>
      </Show>
      <Show when={catalogue()}>{(c) => <HarnessInstaller catalogue={c()} vus={vus()} relire={relire} />}</Show>
    </>
  );
}
