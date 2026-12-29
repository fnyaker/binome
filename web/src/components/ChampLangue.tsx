import { createSignal } from "solid-js";

import { LANGUES, LANGUE_DE_BINOME, langue, tr } from "../langues/langue";
import { Choix } from "./Champs";
import Ligne from "./Ligne";

const OPTIONS = Object.entries(LANGUES).map(([valeur, { nom }]) => ({ valeur, libelle: nom }));

/** La langue de l'interface, du moteur et de ce que lisent les agents. Une
 * autre recharge la page : tous ses textes changent d'un coup. */
export default function ChampLangue(props: { onChange: (code: string) => Promise<string | null> }) {
  const [refus, setRefus] = createSignal<string | null>(null);
  return (
    <Ligne
      nom={LANGUE_DE_BINOME}
      aide={tr("La page se recharge. Les agents reçoivent leurs consignes dans cette langue ; ce qui est déjà écrit ne change pas.")}
      refus={refus()}
    >
      {(l) => (
        <Choix
          {...l}
          valeur={langue()}
          options={OPTIONS}
          onChange={async (code) => {
            const refuse = await props.onChange(code);
            setRefus(refuse);
            if (refuse === null) location.reload();
          }}
        />
      )}
    </Ligne>
  );
}
