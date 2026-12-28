import { For, Show, createEffect, createResource, createSignal, onCleanup } from "solid-js";

import { type CodeMachine, type EtatMachines, type Machine, api } from "../api";
import { errorText } from "../dossiers";
import { arrivee, details, garder as memes } from "../machines";
import ArretMachine from "./ArretMachine";
import BoutonCopier from "./BoutonCopier";
import { Confirmer } from "./Champs";
import { Groupe } from "./Ligne";

/** Un PC arrive ou part sans qu'on touche à l'écran. */
const RELECTURE = 2000;

/** Rubrique « Machines » : les PC reliés à ce Binome, en ajouter, en retirer
 * (docs/connecteur.md). */
export default function MachinesSection(props: {
  /** Mène au réglage de l'accès, sans lequel aucun PC n'arrive jusqu'ici. */
  ouvrirAcces: () => void;
}) {
  const [etat, { mutate }] = createResource(() => api.machines());
  const [ajout, setAjout] = createSignal<{ code: CodeMachine; avant: Machine[] } | null>(null);
  const [fait, setFait] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  const [occupe, setOccupe] = createSignal(false);
  const lu = () => (etat.error ? undefined : etat.latest);

  const agir = async (f: () => Promise<void>) => {
    setErreur(null);
    setFait(null);
    setOccupe(true);
    try {
      await f();
    } catch (e) {
      setErreur(errorText(e));
    } finally {
      setOccupe(false);
    }
  };
  const suivre = (e: EtatMachines) => {
    mutate((avant) => ({ ...e, machines: memes(avant?.machines ?? [], e.machines) }));
    const a = ajout();
    if (!a) return;
    const venue = arrivee(a.avant, e.machines);
    if (!venue) return;
    setFait(`« ${venue.nom} » est relié.`);
    setAjout(null);
  };
  // À l'heure dite, sans attendre la relecture.
  createEffect(() => {
    const a = ajout();
    if (!a) return;
    const perimee = setTimeout(() => {
      setFait("Cette commande n'est plus valable : demandes-en une autre.");
      setAjout(null);
    }, a.code.secondes * 1000);
    onCleanup(() => clearTimeout(perimee));
  });
  const minuteur = setInterval(async () => {
    // Une action en cours rendra elle-même la liste à jour.
    if (occupe()) return;
    const e = await api.machines().catch(() => undefined);
    if (e && !occupe()) suivre(e);
  }, RELECTURE);
  onCleanup(() => clearInterval(minuteur));

  const ajouter = () =>
    agir(async () => {
      const code = await api.codeMachine();
      setAjout({ code, avant: lu()?.machines ?? [] });
    });
  const retirer = (m: Machine) =>
    agir(async () => {
      mutate(await api.retirerMachine(m.id));
      setFait(`« ${m.nom} » n'est plus relié à Binome.`);
    });

  const eteindre = (m: Machine, forcer = false) => agir(async () => void mutate(await api.eteindreMachine(m.id, forcer)));
  const garder = (m: Machine) => agir(async () => void mutate(await api.garderMachine(m.id)));
  const etiquette = (m: Machine) => {
    if (!m.reliee) return "Hors ligne";
    if (!m.arret) return "Relié";
    return m.arret.etape.genre === "pret" ? "Peut s'éteindre" : "S'éteint…";
  };

  const ligne = (m: Machine) => (
    <li data-machine={m.nom}>
      <div class="element-texte">
        <span class="machines-nom">
          <span class="element-nom">{m.nom}</span>
          <span class="chip" classList={{ ready: m.reliee && !m.arret }}>
            {etiquette(m)}
          </span>
        </span>
        <span class="ligne-aide">{details(m)}</span>
      </div>
      <Show when={m.reliee && !m.arret}>
        <button
          class="petit"
          title={`J'éteins ${m.nom} : ses agents rendent leur travail et reprennent ailleurs`}
          disabled={occupe()}
          onClick={() => void eteindre(m)}
        >
          J'éteins ce PC
        </button>
      </Show>
      <Confirmer nom="Retirer" titre={`Retirer ${m.nom}`} confirme="Retirer pour de bon" disabled={occupe()} onOui={() => void retirer(m)} />
      <Show when={m.arret}>
        {(a) => <ArretMachine nom={m.nom} arret={a()} occupe={occupe()} insister={(f) => void eteindre(m, f)} renoncer={() => void garder(m)} />}
      </Show>
    </li>
  );

  return (
    <section class="machines">
      <Groupe titre="PC reliés" aide="Un PC relié met ses cœurs et sa mémoire à disposition de ce Binome. Un agent peut y travailler si ce PC accepte ses projets : choisis la machine sur la fiche de l'agent.">
        <Show when={lu()} fallback={<p class="liste-vide">{etat.error ? errorText(etat.error) : "Chargement…"}</p>}>
          {(e) => (
            <>
              <Show when={e().machines.length > 0} fallback={<p class="liste-vide">Aucun PC relié.</p>}>
                <ul class="machines-liste">
                  <For each={e().machines}>{ligne}</For>
                </ul>
              </Show>
              <Show when={ajout()}>
                {(a) => (
                  <div class="machines-ajout">
                    <ol>
                      <li>Sur l'autre PC, installe Binome.</li>
                      <li>
                        Colle cette commande dans un terminal, et laisse-la tourner :
                        <div class="machines-commande">
                          <code>{a().code.commande}</code>
                          <BoutonCopier texte={() => a().code.commande} libelle="Copier la commande" />
                        </div>
                      </li>
                    </ol>
                    <p class="muted small">
                      Elle sert une fois et vaut quinze minutes. Pour que des agents y travaillent, ajoute{" "}
                      <span class="mono">--projets tous</span>. Pour ne pas tout offrir, ajoute par exemple{" "}
                      <span class="mono">--coeurs 4 --memoire 8192</span> (en Mo).
                    </p>
                  </div>
                )}
              </Show>
              <div class="groupe-pied">
                <Show when={fait()}>{(t) => <p role="status">{t()}</p>}</Show>
                <Show when={erreur()}>
                  {(t) => (
                    <p class="error small" role="alert">
                      {t()}
                    </p>
                  )}
                </Show>
                <Show
                  when={e().adresse}
                  fallback={
                    <>
                      <p>Ouvre d'abord l'accès depuis un autre appareil, sans lequel aucun PC ne peut joindre ce Binome.</p>
                      <button class="primaire" onClick={() => props.ouvrirAcces()}>
                        Ouvrir l'accès
                      </button>
                    </>
                  }
                >
                  <Show
                    when={ajout()}
                    fallback={
                      <button class="primaire" disabled={occupe()} onClick={ajouter}>
                        Ajouter un PC
                      </button>
                    }
                  >
                    <button onClick={() => setAjout(null)}>Fermer</button>
                  </Show>
                </Show>
              </div>
            </>
          )}
        </Show>
      </Groupe>
    </section>
  );
}
