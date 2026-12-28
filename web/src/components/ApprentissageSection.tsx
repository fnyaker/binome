import type { ExplainLevel, Settings } from "../api";
import { EXPLICATIONS } from "../heritage";
import { Choix } from "./Champs";
import Ligne, { Groupe } from "./Ligne";

/** Rubrique « Apprentissage » des réglages de l'application (docs/apprentissage.md § 1). */
export default function ApprentissageSection(props: { settings: Settings; save: (s: Settings) => Promise<string | null> }) {
  const s = () => props.settings;
  const coche = (nom: string, cle: "tryFirst" | "confidenceBadge", aide: string) => (
    <Ligne nom={nom} aide={aide}>
      {(l) => <input {...l} type="checkbox" checked={s()[cle]} onChange={(e) => props.save({ ...s(), [cle]: e.currentTarget.checked })} />}
    </Ligne>
  );
  return (
    <section>
      <Groupe titre="Pendant le travail" aide="Éteint, rien ne change et rien ne coûte. Un projet ou un agent peut avoir son propre choix.">
        <Ligne nom="Explications des agents" aide="Pourquoi ce composant, cette valeur, cette structure. Plus c'est détaillé, plus les réponses consomment.">
          {(l) => (
            <Choix {...l} valeur={s().explainLevel} options={EXPLICATIONS} onChange={(v) => props.save({ ...s(), explainLevel: v as ExplainLevel })} />
          )}
        </Ligne>
        {coche("Essaie d'abord", "tryFirst", "L'agent attend ta proposition avant de donner la sienne ; tu peux passer. Ta confiance se suit dans la carte Prédictions.")}
        {coche("Badge de confiance", "confidenceBadge", "Chaque réponse dit ce qui est incertain et d'où elle vient.")}
      </Groupe>
    </section>
  );
}
