import { For, Show, createEffect, createResource, createSignal } from "solid-js";

import "./entretien.css";
import { Settings, api } from "../api";
import { errorText } from "../dossiers";
import { poids } from "../entretien";
import { FILTRES, type Filtre, lignesMontrees, nomExport } from "../journalTechnique";
import { Choix, Confirmer, Nombre } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Le journal technique du moteur, sous le diagnostic (docs/entretien.md § 3) :
 * le lire, l'exporter, l'effacer. Il ne part jamais seul. */
export default function JournalTechnique(props: { settings: Settings; save: (s: Settings) => Promise<unknown> }) {
  const [lu, { refetch }] = createResource(api.journalTechnique);
  const [filtre, setFiltre] = createSignal<Filtre>("tout");
  const [erreur, setErreur] = createSignal<string | null>(null);
  const journal = () => (lu.error ? undefined : lu.latest);
  const lignes = () => lignesMontrees(journal()?.lignes ?? [], filtre());
  let cadre: HTMLDivElement | undefined;
  // Le plus récent est en bas : c'est lui qu'on vient lire.
  createEffect(() => {
    lignes();
    if (cadre) cadre.scrollTop = cadre.scrollHeight;
  });

  const agir = async (f: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur(errorText(e));
    }
  };
  const exporter = () =>
    agir(async () => {
      const texte = await api.exporterJournalTechnique();
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([texte], { type: "text/plain" }));
      a.download = nomExport(new Date());
      a.click();
      URL.revokeObjectURL(a.href);
    });

  return (
    <Groupe
      titre={tr("Journal technique")}
      class="journal-technique"
      aide={tr("Ce que le moteur a fait, gardé sur ce PC et jamais envoyé. Secrets et dossier personnel y sont masqués ; relis-le tout de même avant de le donner.")}
      nu
    >
      <div class="groupe-lignes">
        <Ligne nom={tr("Place du journal technique (Mo, 0 : pas de journal)")}>
          {(l) => (
            <Nombre
              {...l}
              min={0}
              max={100}
              valeur={props.settings.journalSize}
              onChange={async (journalSize) => {
                await props.save({ ...props.settings, journalSize });
                await refetch();
              }}
            />
          )}
        </Ligne>
      </div>
      <div class="journal-outils">
        <Choix label={tr("Montrer dans le journal technique")} valeur={filtre()} options={FILTRES} onChange={(v) => setFiltre(v as Filtre)} />
        <button class="petit" disabled={lu.loading} onClick={() => void refetch()}>{tr("Relire")}</button>
        <button class="petit" disabled={!journal()?.lignes.length} onClick={() => void exporter()}>{tr("Exporter")}</button>
        <Confirmer
          nom={tr("Effacer")}
          confirme={tr("Effacer le journal")}
          disabled={!journal()?.lignes.length}
          onOui={() => void agir(async () => (await api.viderJournalTechnique(), await refetch()))}
        />
      </div>
      <Show when={erreur() ?? (lu.error && errorText(lu.error))}>
        {(texte) => (
          <p class="error small" role="alert">
            {texte()}
          </p>
        )}
      </Show>
      <Show when={journal()}>
        {(j) => (
          <>
            <div class="journal-lignes mono" role="region" aria-label={tr("Journal technique du moteur")} tabindex="0" ref={cadre}>
              <For each={lignes()} fallback={<p class="muted">{props.settings.journalSize === 0 ? tr("Le journal est éteint.") : tr("Rien à montrer.")}</p>}>
                {(l) => <p class={l.niveau ?? undefined}>{l.texte}</p>}
              </For>
            </div>
            <p class="ligne-aide">
              {j().coupe ? `${tr("Les 500 dernières lignes ; l'export a tout.")} ` : ""}
              {j().octets > 0 ? tr("En tout : {poids}.", { poids: poids(j().octets) }) : ""}
            </p>
          </>
        )}
      </Show>
    </Groupe>
  );
}
