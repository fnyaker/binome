import { For, Show, createSignal } from "solid-js";

import type { Harness, Role } from "../api";
import { MAX_CONSIGNE } from "../consigne";
import { errorText } from "../dossiers";
import { partager } from "../echange";
import { ajouterRole, changerRole, erreurNomRole } from "../roles";
import { Choix, Confirmer } from "./Champs";
import { OptionSelect, suivi } from "./HarnessSection";
import Icone from "./Icone";
import OuvrirPartage from "./OuvrirPartage";
import { Champ, Groupe } from "./Ligne";

const DROITS = [
  { valeur: "", libelle: "change le projet" },
  { valeur: "lecture", libelle: "lecture seule" },
];

/** Rubrique « Rôles » des réglages (docs/roles.md) : une fiche par rôle. */
export default function RolesSection(props: {
  roles: Role[];
  harness: Harness[];
  onChange: (roles: Role[]) => void;
  /** Des rôles sont arrivés d'un fichier : les réglages sont à relire. */
  onRelire: () => unknown;
}) {
  const [erreurs, setErreurs] = createSignal<Record<string, string | null>>({});
  const [ouvrir, setOuvrir] = createSignal(false);
  const [echec, setEchec] = createSignal<string | null>(null);
  const donner = (nom: string, roles: string[]) => {
    setEchec(null);
    partager(nom, { roles }).catch((e) => setEchec(errorText(e)));
  };
  const fiche = (id: string) => {
    const r = suivi(() => props.roles, id);
    const changer = (c: Partial<Role>) => props.onChange(changerRole(props.roles, id, c));
    const renommer = (nom: string) => {
      const e = erreurNomRole(props.roles, id, nom);
      setErreurs({ ...erreurs(), [id]: e });
      if (!e) changer({ name: nom.trim() });
    };
    const conseille = () => props.harness.find((h) => h.id === r().advised?.harness);
    return (
      <article class="fiche" data-role={id}>
        <header class="fiche-tete">
          <input
            class="fiche-nom"
            aria-label={`Nom du rôle ${r().name}`}
            aria-invalid={!!erreurs()[id]}
            maxLength={60}
            value={r().name}
            onChange={(e) => renommer(e.currentTarget.value)}
          />
          <span class="fiche-version" />
          <button type="button" class="petit discret" aria-label={`Partager le rôle ${r().name}`} title="Partager dans un fichier" onClick={() => donner(r().name, [id])}>
            Partager
          </button>
          <Confirmer
            nom="Retirer"
            titre={`Retirer le rôle ${r().name}`}
            confirme="Retirer de tous les projets"
            onOui={() => props.onChange(props.roles.filter((x) => x.id !== id))}
          />
        </header>
        <Show when={erreurs()[id]}>
          <p class="error fiche-panne small" role="alert">
            {erreurs()[id]}
          </p>
        </Show>
        <div class="fiche-champs">
          <Champ nom="Droits">
            {(l) => (
              <Choix
                {...l}
                label={`Droits de ${r().name}`}
                valeur={r().readOnly ? "lecture" : ""}
                options={DROITS}
                onChange={(v) => changer({ readOnly: v === "lecture" })}
              />
            )}
          </Champ>
          <Champ nom="Modèle conseillé">
            {(l) => (
              <Choix
                {...l}
                label={`Harness conseillé pour ${r().name}`}
                valeur={r().advised?.harness ?? ""}
                options={[{ valeur: "", libelle: "celui de l'agent" }, ...props.harness.map((h) => ({ valeur: h.id, libelle: h.name }))]}
                onChange={(h) => changer({ advised: h ? { harness: h } : null })}
              />
            )}
          </Champ>
          <Show when={r().advised}>
            {(a) => (
              <For each={["model", "thought_level"] as const}>
                {(categorie) => {
                  const cle = categorie === "model" ? "model" : "effort";
                  const nom = categorie === "model" ? "Modèle" : "Effort";
                  return (
                    <Champ nom={nom}>
                      {(l) => (
                        <OptionSelect
                          {...l}
                          label={`${nom} conseillé pour ${r().name}`}
                          harness={conseille()}
                          categorie={categorie}
                          value={a()[cle] ?? null}
                          onChange={(v) => changer({ advised: { ...a(), [cle]: v } })}
                        />
                      )}
                    </Champ>
                  );
                }}
              </For>
            )}
          </Show>
          <Champ nom="Consigne" class="champ-large">
            {(l) => (
              <textarea
                {...l}
                aria-label={`Consigne de ${r().name}`}
                rows={5}
                maxLength={MAX_CONSIGNE}
                placeholder="Ce que cet agent fait, et comment."
                value={r().prompt}
                onChange={(e) => changer({ prompt: e.currentTarget.value.trim() })}
              />
            )}
          </Champ>
        </div>
      </article>
    );
  };
  return (
    <Groupe
      nu
      cle="Rôles"
      aide="Un rôle se donne à un agent dans les Réglages du projet. En lecture seule, l'agent lit, discute et prend des notes ; hors conteneur, rien ne l'empêche de passer par une commande."
    >
      <For each={props.roles.map((r) => r.id)} fallback={<p class="liste-vide">Aucun rôle.</p>}>
        {fiche}
      </For>
      <Show when={echec()}>
        <p class="error" role="alert">
          {echec()}
        </p>
      </Show>
      <div class="actions-roles">
        <button onClick={() => props.onChange(ajouterRole(props.roles))}>
          <Icone nom="plus" taille={16} />
          Ajouter un rôle
        </button>
        <button onClick={() => setOuvrir(true)}>
          <Icone nom="dossier" taille={16} />
          Ouvrir un fichier partagé…
        </button>
      </div>
      <Show when={ouvrir()}>
        <OuvrirPartage onGarde={props.onRelire} onClose={() => setOuvrir(false)} />
      </Show>
    </Groupe>
  );
}
