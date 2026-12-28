import { createEffect, createSignal, on } from "solid-js";

import type { AuteurGit } from "../api";
import { identiteDe } from "../code";

export const AIDE_IDENTITE =
  "Le nom et l'adresse que portent tes commits. Vide : ceux de Git sur ce PC. Binome ne change jamais la configuration de Git.";

/** Le nom et l'adresse qui signent les commits. Rien ne part tant qu'il en
 * manque un ; les deux vides : l'auteur s'oublie (`null`). */
export default function ChampIdentite(props: { label: string; valeur: AuteurGit; onChange: (i: AuteurGit | null) => void }) {
  const [nom, setNom] = createSignal(props.valeur.name);
  const [email, setEmail] = createSignal(props.valeur.email);
  createEffect(
    on(
      () => `${props.valeur.name}\n${props.valeur.email}`,
      () => (setNom(props.valeur.name), setEmail(props.valeur.email)),
      { defer: true },
    ),
  );
  const rendre = () => {
    const i = identiteDe(nom(), email());
    if (i !== undefined) props.onChange(i);
  };
  return (
    <div class="champ-identite" role="group" aria-label={props.label}>
      <input
        aria-label="Nom de l'auteur"
        placeholder="Nom"
        autocomplete="name"
        value={nom()}
        onInput={(e) => setNom(e.currentTarget.value)}
        onChange={rendre}
      />
      <input
        aria-label="Adresse de l'auteur"
        type="email"
        placeholder="toi@exemple.fr"
        autocomplete="email"
        value={email()}
        onInput={(e) => setEmail(e.currentTarget.value)}
        onChange={rendre}
      />
    </div>
  );
}
