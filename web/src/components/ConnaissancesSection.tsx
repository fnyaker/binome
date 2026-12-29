import { createSignal } from "solid-js";

import type { Settings } from "../api";
import { RECHERCHES, RECHERCHES_PAR_LE_SENS } from "../heritage";
import { AIDE_MOTIFS, Choix, Motifs } from "./Champs";
import Ligne, { Groupe } from "./Ligne";
import ModeleSens from "./ModeleSens";
import { tr } from "../langues/langue";

/** Rubrique « Connaissances » des réglages de l'application (docs/connaissances.md § 6). */
export default function ConnaissancesSection(props: { settings: Settings; save: (s: Settings) => Promise<string | null> }) {
  const s = () => props.settings;
  /** Le dernier réglage refusé, montré sur sa ligne. */
  const [refus, setRefus] = createSignal<{ nom: string; texte: string } | null>(null);
  const refusDe = (nom: string) => (refus()?.nom === nom ? refus()!.texte : null);
  const regler = async (nom: string, change: Partial<Settings>) => {
    const texte = await props.save({ ...s(), ...change });
    setRefus(texte === null ? null : { nom, texte });
  };
  const coche = (nom: string, cle: "knowledgeCitations" | "agentMemory" | "methods", aide: string) => (
    <Ligne nom={nom} aide={aide} refus={refusDe(cle)}>
      {(l) => <input {...l} type="checkbox" checked={s()[cle]} onChange={(e) => regler(cle, { [cle]: e.currentTarget.checked })} />}
    </Ligne>
  );
  return (
    <section>
      <Groupe titre={tr("Recherche")}>
        <Ligne
          nom={tr("Recherche dans le projet")}
          aide={tr("Fichiers, cartes, documents, messages et mémoire. L'index reste sur ce PC.")}
          refus={refusDe("recherche")}
        >
          {(l) => (
            <Choix {...l} valeur={s().knowledge} options={RECHERCHES} onChange={(v) => regler("recherche", { knowledge: v as Settings["knowledge"] })} />
          )}
        </Ligne>
        <Ligne nom={tr("Dossiers et motifs écartés de la recherche")} aide={AIDE_MOTIFS} refus={refusDe("motifs")}>
          {(l) => <Motifs {...l} valeur={s().knowledgeExclude} onChange={(knowledgeExclude) => regler("motifs", { knowledgeExclude })} />}
        </Ligne>
        <Ligne
          nom={tr("Recherche par le sens")}
          aide={tr("Trouve aussi un passage qui dit la même chose avec d'autres mots.")}
          refus={refusDe("sens")}
        >
          {(l) => (
            <Choix
              {...l}
              valeur={s().knowledgeModel}
              options={RECHERCHES_PAR_LE_SENS}
              onChange={(v) => regler("sens", { knowledgeModel: v as Settings["knowledgeModel"] })}
            />
          )}
        </Ligne>
      </Groupe>
      <Groupe nu titre={tr("Modèle de sens")} aide={tr("Il se télécharge une fois, puis travaille sur ce PC.")}>
        <ModeleSens />
      </Groupe>
      <Groupe titre={tr("Agents")}>
        {coche(tr("Citer les sources"), "knowledgeCitations", tr("Un agent dit d'où vient ce qu'il a trouvé dans le projet."))}
        {coche(tr("Mémoire écrite par les agents"), "agentMemory", tr("Sinon, toi seul écris dans la mémoire du projet ; ils la lisent."))}
        {coche(tr("Méthodes données aux agents"), "methods", tr("L'agent reçoit la façon de s'y prendre quand la tâche s'y prête. Elles se lisent et s'écrivent dans la carte Méthodes."))}
      </Groupe>
    </section>
  );
}
