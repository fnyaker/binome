import { For, Show, createSignal } from "solid-js";

import { AuteurGit, Harness, Limit, LocalServer, NetworkCatalog, Overrides, ProjectAgent, Secours, Settings, VoiceName } from "../api";
import type { Budget } from "../equipe";
import { condenseurs } from "../conversation";
import { choixDeVoix } from "../lecture";
import { AIDE_DOSSIERS, Cle, Reglage, Valeur, afficher, ecrire, etat, majuscule, origine, parTheme, reglagesDe } from "../heritage";
import { AIDE_COMMANDES, AIDE_DEMANDEES, AIDE_FAMILLES } from "../permissions";
import ChampBudget, { AIDE_BUDGET } from "./ChampBudget";
import { AIDE_AJOUT, ChampAjout } from "./ChampConsigne";
import ChampContexte from "./ChampContexte";
import ChampIdentite, { AIDE_IDENTITE } from "./ChampIdentite";
import ChampSecours, { AIDE_SECOURS } from "./ChampSecours";
import AccordsRetenus from "./AccordsRetenus";
import { AIDE_MOTIFS, Choix, Familles, Motifs, Nombre } from "./Champs";
import Ligne, { Groupe, type Lien } from "./Ligne";
import LimitField from "./LimitField";
import CratesRust, { AIDE_CRATES } from "./CratesRust";
import { AIDE_DIAGNOSTICS, AIDE_TERMINAL_PC } from "../terminal";
import { DomainesField, ListesReseau } from "./Reseau";
import { tr, trn } from "../langues/langue";

const AIDES: Partial<Record<Reglage["sorte"], string>> = {
  domaines: tr("Un par ligne."),
  consigne: AIDE_AJOUT,
  motifs: AIDE_MOTIFS,
  secours: AIDE_SECOURS,
  crates: AIDE_CRATES,
  familles: AIDE_FAMILLES,
  identite: AIDE_IDENTITE,
  budget: tr("{AIDE_BUDGET} Le projet, ses agents et l'application ont chacun le leur : le premier atteint arrête.", { AIDE_BUDGET }),
};

/** L'aide d'un seul réglage. */
const AIDES_DE: Partial<Record<Cle, string>> = { workspace: AIDE_DOSSIERS, commandBlock: AIDE_COMMANDES, commandAsk: AIDE_DEMANDEES, terminalPc: AIDE_TERMINAL_PC, codeDiagnostics: AIDE_DIAGNOSTICS };

/** Rubrique « Comportement » des réglages du projet : pour le projet ou un de
 * ses agents, chaque réglage rangé par thème, avec sa source (hérité ou
 * remplacé) et un bouton « Hériter » (voir docs/securite.md). */
export default function ReglagesHerites(props: {
  settings: Settings;
  projet: Overrides;
  agents: ProjectAgent[];
  /** Enregistre ; rend le refus du moteur, ou `null`. */
  onProjet: (o: Overrides) => Promise<string | null>;
  onAgent: (a: ProjectAgent) => Promise<string | null>;
  /** Les listes toutes faites du réseau. */
  catalogue?: NetworkCatalog;
  /** Les modèles de transcription proposés pour la voix (`GET /api/voix`). */
  modeles?: { valeur: string; libelle: string }[];
  /** Les voix de ce PC qui lisent les messages. */
  voix?: VoiceName[];
  /** Les serveurs de modèles locaux, pour le condenseur. */
  serveurs?: LocalServer[];
  /** Les harness détectés et actifs, pour les modèles de secours. */
  harness: Harness[];
  projetId: string;
}) {
  // "" : le projet ; sinon l'id d'un agent.
  const [niveau, setNiveau] = createSignal("");
  const agent = () => props.agents.find((a) => a.id === niveau()) ?? null;
  const nom = () => agent()?.name ?? tr("Projet");
  const remplaces = () => {
    const n = reglagesDe(agent() ? "agent" : "projet").filter((r) => etat(props.settings, props.projet, agent(), r.cle).remplace).length;
    if (n === 0) return tr("Tout est hérité");
    return trn(n, "{n} réglage remplacé", "{n} réglages remplacés");
  };
  /** Le dernier refus, montré sur sa ligne. */
  const [refus, setRefus] = createSignal<{ cle: Cle; texte: string } | null>(null);
  const changer = async (cle: Cle, valeur: Valeur | undefined) => {
    const a = agent();
    const texte = await (a ? props.onAgent(ecrire(a, cle, valeur)) : props.onProjet(ecrire(props.projet, cle, valeur)));
    setRefus(texte === null ? null : { cle, texte });
  };

  const controle = (r: Reglage, l: Lien) => {
    const e = () => etat(props.settings, props.projet, agent(), r.cle);
    const commun = { ...l, get label() { return `${r.libelle} (${nom()})`; } };
    const choix = (options: () => { valeur: string; libelle: string }[]) => (
      <Choix {...commun} valeur={String(e().valeur)} options={options()} onChange={(v) => changer(r.cle, v)} />
    );
    switch (r.sorte) {
      case "choix":
        return choix(() => r.choix!);
      case "modele":
        return choix(() => [{ valeur: "auto", libelle: afficher(r.cle, "auto") }, ...(props.modeles ?? [])]);
      case "voix":
        return choix(() => choixDeVoix(props.voix ?? [], String(e().valeur)));
      case "condenseur":
        return choix(() => [{ valeur: "", libelle: afficher(r.cle, "") }, ...condenseurs(props.serveurs ?? [], String(e().valeur))]);
      case "case":
        return (
          <input
            {...l}
            type="checkbox"
            aria-label={commun.label}
            checked={e().valeur === true}
            onChange={(ev) => changer(r.cle, ev.currentTarget.checked)}
          />
        );
      case "nombre":
        return <Nombre {...commun} min={r.min ?? 0} max={r.max} valeur={e().valeur as number} onChange={(n) => changer(r.cle, n)} />;
      case "secondes":
        return (
          <Nombre
            {...commun}
            min={r.min!}
            max={10}
            pas={0.1}
            valeur={(e().valeur as number) / 1000}
            onChange={(n) => changer(r.cle, Math.round(n * 1000))}
          />
        );
      case "limite":
        return (
          <LimitField
            {...commun}
            value={e().valeur as Limit}
            min={r.min ?? 1}
            auto={afficher(r.cle, "auto")}
            onChange={(limite) => changer(r.cle, limite)}
          />
        );
      case "listes":
        return (
          <ListesReseau
            label={commun.label}
            catalogue={props.catalogue}
            harness={agent()?.harness}
            value={e().valeur as string[]}
            onChange={(listes) => changer(r.cle, listes)}
          />
        );
      case "facultatif":
        return (
          <ChampContexte
            {...commun}
            cle={r.cle as "contextMax" | "compactAt"}
            value={e().remplace ? (e().valeur as number) : null}
            placeholder={majuscule(afficher(r.cle, e().valeur))}
            onChange={(v) => changer(r.cle, v ?? undefined)}
          />
        );
      case "texte":
        // Vide : le projet hérite de l'application. Le moteur vérifie la valeur.
        return (
          <input
            {...l}
            type="text"
            class="mono"
            aria-label={commun.label}
            value={String(e().valeur)}
            onChange={(ev) => changer(r.cle, ev.currentTarget.value.trim() || undefined)}
          />
        );
      case "consigne":
        // Vide : rien d'ajouté, rien de gardé.
        return <ChampAjout {...commun} valeur={String(e().valeur)} onChange={(v) => changer(r.cle, v || undefined)} />;
      case "motifs":
        return <Motifs {...commun} valeur={e().valeur as string[]} onChange={(m) => changer(r.cle, m)} />;
      case "commandes":
        return <Motifs {...commun} exemple={tr("docker *")} valeur={e().valeur as string[]} onChange={(m) => changer(r.cle, m)} />;
      case "familles":
        return <Familles label={commun.label} retirees={e().valeur as string[]} onChange={(f) => changer(r.cle, f)} />;
      case "crates":
        return <CratesRust label={commun.label} valeur={e().valeur as string[]} onChange={(liste) => changer(r.cle, liste)} />;
      case "secours":
        return (
          <ChampSecours
            label={commun.label}
            harness={props.harness}
            valeur={e().valeur as Secours[]}
            onChange={(liste) => changer(r.cle, liste)}
          />
        );
      case "identite":
        return <ChampIdentite label={commun.label} valeur={e().valeur as AuteurGit} onChange={(i) => changer(r.cle, i ?? undefined)} />;
      case "budget":
        return <ChampBudget label={commun.label} valeur={e().valeur as Budget} onChange={(b) => changer(r.cle, b)} />;
      case "domaines":
        return <DomainesField {...commun} value={e().valeur as string[]} onChange={(d) => changer(r.cle, d)} />;
    }
  };

  const ligne = (r: Reglage, court: string) => {
    const e = () => etat(props.settings, props.projet, agent(), r.cle);
    return (
      <Ligne
        nom={court}
        cle={r.libelle}
        aide={AIDES[r.sorte] ?? AIDES_DE[r.cle]}
        large={["crates", "listes", "familles", "consigne", "secours", "budget", "identite"].includes(r.sorte)}
        sansChamp={["crates", "listes", "familles", "secours", "budget", "identite"].includes(r.sorte)}
        refus={refus()?.cle === r.cle ? refus()!.texte : null}
        donnees={{
          "data-cle": r.cle,
          get "data-remplace"() {
            return e().remplace;
          },
        }}
        etat={
          // Un budget et une consigne ne s'héritent pas : chaque niveau a la sienne.
          r.sorte !== "budget" && r.sorte !== "consigne" && <>
            <span class="etat-herite" title={majuscule(e().libelle)}>
              {origine(e())}
            </span>
            <Show when={e().remplace}>
              <button
                class="petit"
                title={agent() ? tr("Reprendre la valeur du projet") : tr("Reprendre la valeur de l'application")}
                aria-label={tr("Hériter : {libelle} ({nom})", { libelle: r.libelle, nom: nom() })}
                onClick={() => changer(r.cle, undefined)}
              >{tr("Hériter")}</button>
            </Show>
          </>
        }
      >
        {(l) => controle(r, l)}
      </Ligne>
    );
  };

  return (
    <section class="reglages-herites">
      <div class="niveau-reglages">
        <label for="niveau-reglages">{tr("Réglages de")}</label>
        <Choix
          id="niveau-reglages"
          label={tr("Niveau des réglages")}
          valeur={niveau()}
          options={[{ valeur: "", libelle: tr("Projet, pour tous ses agents") }, ...props.agents.map((a) => ({ valeur: a.id, libelle: tr("Agent {name}", { name: a.name }) }))]}
          onChange={(n) => {
            setNiveau(n);
            setRefus(null);
          }}
        />
        <span class="small muted">{remplaces()}</span>
      </div>
      <For each={parTheme("projet")}>
        {(t) => (
          <Show when={t.reglages.some((r) => niveau() === "" || r.reglage.agent)}>
            <Groupe titre={t.titre}>
              <For each={t.reglages}>
                {(r) => <Show when={niveau() === "" || r.reglage.agent}>{ligne(r.reglage, r.nom)}</Show>}
              </For>
            </Groupe>
            <Show when={t.titre === tr("Approbations")}>
              <AccordsRetenus projet={props.projetId} agent={agent()} />
            </Show>
          </Show>
        )}
      </For>
    </section>
  );
}
