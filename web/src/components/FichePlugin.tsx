// La fiche d'installation d'un plugin (docs/plugins.md § 2) : ce qu'il
// contient et ce que ses cartes demanderont, avant tout accord. Une seule
// fiche pour tous les plugins arrivés avec un projet.

import { For, Show, createSignal } from "solid-js";
import { Portal } from "solid-js/web";

import { errorText } from "../dossiers";
import { direTaille } from "../echange";
import { type Examen, type Fiche, RIEN_DE_PLUS, adresseIcone, adresseSure, direContenu, direDeja, listerContenu, pluginsApi, signalerPlugins } from "../plugins";
import Icone from "./Icone";
import Modal from "./Modal";
import "../plugins.css";
import { tr } from "../langues/langue";

/** Son image s'il en a une, sinon celle de tous. Un paquet qui attend n'a pas
 * encore d'adresse pour la sienne. */
export function IconePlugin(props: { fiche: Fiche | undefined; installe?: boolean }) {
  const [absente, setAbsente] = createSignal(false);
  return (
    <span class="plugin-icone">
      <Show when={props.installe && props.fiche?.icone && !absente()} fallback={<Icone nom="plugin" taille={20} />}>
        <img src={adresseIcone(props.fiche!)} alt="" onError={() => setAbsente(true)} />
      </Show>
    </span>
  );
}

const Liste = (props: { titre: string; noms: string[] }) => (
  <section>
    <h4 class="etiquette">{props.titre}</h4>
    <ul class="small">
      <For each={props.noms}>{(n) => <li>{n}</li>}</For>
    </ul>
  </section>
);

/** Ce que ses cartes demanderont, et ce que Binome a ignoré. */
export function DroitsPlugin(props: { fiche: Fiche }) {
  return (
    <>
      <Show when={props.fiche.droits.length > 0} fallback={<p class="small">{RIEN_DE_PLUS}</p>}>
        <Liste titre={tr("Ses cartes demanderont")} noms={props.fiche.droits} />
      </Show>
      <Show when={props.fiche.remarques.length > 0}>
        <Liste titre={tr("Laissé de côté par Binome")} noms={props.fiche.remarques} />
      </Show>
    </>
  );
}

/** Chaque chose qu'il apporte, par son nom. */
export const ContenuPlugin = (props: { fiche: Fiche }) => (
  <For each={listerContenu(props.fiche)}>{(g) => <Liste titre={g.titre} noms={g.noms} />}</For>
);

/** Qui l'a fait, sous quelle licence, son poids et son site. */
export function OriginePlugin(props: { fiche: Fiche }) {
  const f = () => props.fiche;
  return (
    <dl class="plugin-origine small">
      <dt>{tr("Auteur")}</dt>
      <dd>{f().auteur || tr("Il ne le dit pas")}</dd>
      <dt>{tr("Licence")}</dt>
      <dd>{f().licence || tr("Il ne la dit pas")}</dd>
      <dt>{tr("Poids")}</dt>
      <dd>{direTaille(f().poids)}</dd>
      <Show when={adresseSure(f().site)}>
        {(site) => (
          <>
            <dt>{tr("Site")}</dt>
            <dd>
              <a href={site()} target="_blank" rel="noreferrer noopener">
                {site()}
              </a>
            </dd>
          </>
        )}
      </Show>
      <Show when={f().adresse}>
        <dt>{tr("Pris à")}</dt>
        <dd>{f().adresse}</dd>
      </Show>
    </dl>
  );
}

export default function FichePlugin(props: {
  plugins: { fiche: Fiche; deja?: Examen["deja"] }[];
  /** Le projet où les allumer aussitôt ; aucun : ils restent éteints partout. */
  projet?: { id: string; nom?: string };
  /** Arrivés avec un projet : annuler les laisse en attente. */
  recus?: boolean;
  /** Celui que le projet attend, si on a cherché à le retrouver. */
  attendu?: { nom: string; version: string; empreinte: string };
  onInstalle: (fiches: Fiche[]) => unknown;
  onClose: () => void;
}) {
  // La fiche garde ce qu'elle montrait en s'ouvrant : la page derrière se relit.
  const plugins = props.plugins;
  const seul = plugins.length === 1;
  const [choisis, setChoisis] = createSignal(plugins.map((p) => p.fiche.empreinte));
  const [faits, setFaits] = createSignal<string[]>([]);
  const [echecs, setEchecs] = createSignal<Record<string, string>>({});
  const [occupe, setOccupe] = createSignal(false);
  const reste = () => plugins.filter((p) => choisis().includes(p.fiche.empreinte) && !faits().includes(p.fiche.empreinte));
  /** Déjà là, et aucun projet où l'allumer. */
  const inutile = () => seul && plugins[0].deja === "identique" && !props.projet;
  const autre = () => {
    const [a, f] = [props.attendu, plugins[0].fiche];
    if (!a || a.empreinte === f.empreinte) return null;
    if (a.nom !== f.nom) return tr("Le projet attend « {nom} » ; ce paquet est « {nom2} ».", { nom: a.nom, nom2: f.nom });
    return a.version === f.version
      ? tr("Le projet attend « {nom} » {version} ; ce paquet est de cette version, avec un autre contenu.", { nom: a.nom, version: a.version })
      : tr("Le projet attend « {nom} » {version} ; ce paquet est en version {autre}.", { nom: a.nom, version: a.version, autre: f.version });
  };
  const basculer = (e: string) => setChoisis(choisis().includes(e) ? choisis().filter((x) => x !== e) : [...choisis(), e]);

  const fermer = () => {
    if (occupe()) return;
    // Un oubli manqué ne gêne personne : l'attente s'efface seule en sept jours.
    if (!props.recus) for (const p of plugins) if (!faits().includes(p.fiche.empreinte)) pluginsApi.oublier(p.fiche.empreinte).catch(() => {});
    props.onClose();
  };
  const installer = async () => {
    setOccupe(true);
    setEchecs({});
    // Un par un : le refus de l'un n'empêche pas les autres.
    for (const { fiche } of reste()) {
      try {
        await pluginsApi.installer(fiche.empreinte, props.projet?.id);
        setFaits([...faits(), fiche.empreinte]);
      } catch (e) {
        setEchecs({ ...echecs(), [fiche.empreinte]: errorText(e) });
      }
    }
    setOccupe(false);
    if (faits().length > 0) {
      signalerPlugins();
      await props.onInstalle(plugins.flatMap((p) => (faits().includes(p.fiche.empreinte) ? [p.fiche] : [])));
    }
    if (Object.keys(echecs()).length === 0) props.onClose();
  };

  const tete = (f: Fiche) => (
    <span class="plugin-titre">
      <strong>{f.nom}</strong> <span class="mono small muted">{f.version}</span>
      <Show when={faits().includes(f.empreinte)}>
        {" "}
        <span class="chip ready">{tr("Installé")}</span>
      </Show>
    </span>
  );

  return (
    // Hors de la fenêtre qui l'ouvre : dedans, elle serait coupée à son bord.
    <Portal>
      <Modal
        title={seul ? tr("Installer « {nom} » ?", { nom: plugins[0].fiche.nom }) : tr("Installer {length} plugins ?", { length: plugins.length })}
        onClose={fermer}
        pied={
          <>
            <button disabled={occupe()} onClick={fermer}>
              {inutile() || faits().length > 0 ? tr("Fermer") : tr("Annuler")}
            </button>
            <Show when={!inutile()}>
              <button class="primary" disabled={occupe() || reste().length === 0} onClick={() => void installer()}>
                {occupe() ? tr("Installation…") : seul ? tr("Installer") : tr("Installer ({length})", { length: reste().length })}
              </button>
            </Show>
          </>
        }
      >
        <p class="muted">
          {props.projet
            ? props.projet.nom
              ? tr("Allumé dans « {nom} » seulement.", { nom: props.projet.nom })
              : tr("Allumé dans ce projet seulement.")
            : plugins.some((p) => p.deja !== "remplace")
              ? tr("Une fois installé, il reste éteint : tu l'allumes dans un projet, ou dans tous.")
              : tr("Il reste allumé là où il l'était.")}{" "}
          {tr("Un plugin n'ouvre aucun droit : ses cartes demandent le réseau une par une, comme les autres.")}
        </p>
        <Show when={autre()}>
          {(t) => (
            <p class="plugin-attention small" role="note">
              {t()}
            </p>
          )}
        </Show>
        <div class="plugin-fiches">
          <For each={plugins}>
            {({ fiche, deja }) => (
              <article class="plugin-fiche" data-plugin={fiche.nom}>
                <div class="plugin-tete">
                  <IconePlugin fiche={fiche} />
                  <Show when={!seul} fallback={tete(fiche)}>
                    <label>
                      <input
                        type="checkbox"
                        aria-label={tr("Installer {nom}", { nom: fiche.nom })}
                        checked={choisis().includes(fiche.empreinte)}
                        disabled={occupe() || faits().includes(fiche.empreinte)}
                        onChange={() => basculer(fiche.empreinte)}
                      />
                      {tete(fiche)}
                    </label>
                  </Show>
                </div>
                <Show when={fiche.description}>
                  <p>{fiche.description}</p>
                </Show>
                <Show when={direDeja(deja ?? null)}>
                  {(t) => (
                    <p class="plugin-attention small" role="note">
                      {t()}
                    </p>
                  )}
                </Show>
                <OriginePlugin fiche={fiche} />
                <DroitsPlugin fiche={fiche} />
                <details open={seul}>
                  <summary>{direContenu(fiche)}</summary>
                  <ContenuPlugin fiche={fiche} />
                </details>
                <Show when={echecs()[fiche.empreinte]}>
                  {(t) => (
                    <p class="error" role="alert">
                      {t()}
                    </p>
                  )}
                </Show>
              </article>
            )}
          </For>
        </div>
      </Modal>
    </Portal>
  );
}
