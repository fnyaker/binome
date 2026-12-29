import { For, Show, createEffect, createResource, createSignal, onCleanup } from "solid-js";

import { type CodeMachine, type EtatMachines, type Machine, api } from "../api";
import { errorText } from "../dossiers";
import { arrivee, commandesPc, details, garder as memes, sorte } from "../machines";
import ArretMachine from "./ArretMachine";
import BoutonCopier from "./BoutonCopier";
import { Confirmer } from "./Champs";
import { Groupe } from "./Ligne";
import { fragments, tr } from "../langues/langue";

/** Un PC arrive ou part sans qu'on touche à l'écran. */
const RELECTURE = 2000;

function Commande(props: { texte: string }) {
  return (
    <div class="machines-commande">
      <code>{props.texte}</code>
      <BoutonCopier texte={() => props.texte} libelle={tr("Copier la commande")} />
    </div>
  );
}

/** Un texte traduit, ses commandes en chasse fixe. */
const balises = (texte: string) =>
  fragments(texte).map((f) => (f.balise ? <span class="mono">{f.texte}</span> : f.texte));

/** Relier un PC : ce qu'il acceptera, puis la commande à y coller. */
function AjoutPc(props: { code: CodeMachine }) {
  const [tous, setTous] = createSignal(false);
  const commandes = () => commandesPc(props.code, tous());
  const choix = (valeur: boolean, libelle: string, aide: string) => (
    <label class="machines-choix">
      <input type="radio" name="machines-projets" checked={tous() === valeur} onChange={() => setTous(valeur)} />
      <span>
        {libelle}
        <span class="ligne-aide">{aide}</span>
      </span>
    </label>
  );
  return (
    <>
      <fieldset class="machines-projets">
        <legend>{tr("Quels projets ce PC accepte-t-il ?")}</legend>
        {choix(true, tr("Tous mes projets"), tr("Il reçoit une copie des fichiers de chaque projet où un agent travaille chez lui."))}
        {choix(false, tr("Aucun pour l'instant"), tr("Il se voit ici, mais aucun agent n'y travaille. Tu changeras ce choix sur le PC."))}
      </fieldset>
      <Show
        when={commandes().neuf}
        fallback={
          <>
            <p>{tr("Sur l'autre PC, installe Binome, puis colle cette commande dans un terminal, et laisse-la tourner :")}</p>
            <Commande texte={commandes().deja} />
          </>
        }
      >
        {(neuf) => (
          <>
            <p>
              {tr("Sur un PC Linux au même processeur que ce Binome ({processeur}), colle cette commande dans un terminal. Elle y installe Binome, qui se relance à chaque ouverture de session :", { processeur: props.code.processeur })}
            </p>
            <Commande texte={neuf()} />
            <details class="machines-autre">
              <summary>{tr("Un autre processeur, ou un PC qui a déjà Binome")}</summary>
              <p>{tr("Binome doit déjà y être installé. Ce PC est relié tant que cette commande tourne :")}</p>
              <Commande texte={commandes().deja} />
            </details>
          </>
        )}
      </Show>
      <p class="muted small">
        {balises(tr("L'invitation sert une fois et vaut quinze minutes. Pour ne pas tout offrir, ajoute par exemple <code>--coeurs 4 --memoire 8192</code> (en Mo)."))}
      </p>
    </>
  );
}

/** Rubrique « Machines » : les PC et les workers reliés à ce Binome, en ajouter, en retirer
 * (docs/connecteur.md). */
export default function MachinesSection(props: {
  /** Mène au réglage de l'accès, sans lequel aucun PC n'arrive jusqu'ici. */
  ouvrirAcces: () => void;
}) {
  const [etat, { mutate }] = createResource(() => api.machines());
  const [ajout, setAjout] = createSignal<{ code: CodeMachine; worker: boolean; avant: Machine[] } | null>(null);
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
    setFait(tr("« {nom} » est relié.", { nom: venue.nom }));
    setAjout(null);
  };
  // À l'heure dite, sans attendre la relecture.
  createEffect(() => {
    const a = ajout();
    if (!a) return;
    const perimee = setTimeout(() => {
      setFait(tr("Cette commande n'est plus valable : demandes-en une autre."));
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

  const ajouter = (worker: boolean) =>
    agir(async () => {
      const code = await api.codeMachine(worker);
      setAjout({ code, worker, avant: lu()?.machines ?? [] });
    });
  const retirer = (m: Machine) =>
    agir(async () => {
      mutate(await api.retirerMachine(m.id));
      setFait(tr("« {nom} » n'est plus relié à Binome.", { nom: m.nom }));
    });

  const eteindre = (m: Machine, forcer = false) => agir(async () => void mutate(await api.eteindreMachine(m.id, forcer)));
  const garder = (m: Machine) => agir(async () => void mutate(await api.garderMachine(m.id)));
  const etiquette = (m: Machine) => {
    if (!m.reliee) return tr("Hors ligne");
    if (!m.arret) return tr("Relié");
    return m.arret.etape.genre === "pret" ? tr("Peut s'éteindre") : tr("S'éteint…");
  };

  const ligne = (m: Machine) => (
    <li data-machine={m.nom}>
      <div class="element-texte">
        <span class="machines-nom">
          <span class="element-nom">{m.nom}</span>
          <span class="chip" classList={{ ready: m.reliee && !m.arret }}>
            {etiquette(m)}
          </span>
          <Show when={m.worker}>
            <span class="chip">{tr("Worker")}</span>
          </Show>
        </span>
        <span class="ligne-aide">{details(m)}</span>
      </div>
      <Show when={m.reliee && !m.arret}>
        <button
          class="petit"
          title={tr("J'éteins {nom} : ses agents rendent leur travail et reprennent ailleurs", { nom: m.nom })}
          disabled={occupe()}
          onClick={() => void eteindre(m)}
        >{tr("J'éteins ce {sorte}", { sorte: sorte(m) })}</button>
      </Show>
      <Confirmer nom={tr("Retirer")} titre={tr("Retirer {nom}", { nom: m.nom })} confirme={tr("Retirer pour de bon")} disabled={occupe()} onOui={() => void retirer(m)} />
      <Show when={m.arret}>
        {(a) => <ArretMachine nom={m.nom} sorte={sorte(m)} arret={a()} occupe={occupe()} insister={(f) => void eteindre(m, f)} renoncer={() => void garder(m)} />}
      </Show>
    </li>
  );

  return (
    <section class="machines">
      <Groupe titre={tr("Machines reliées")} aide={tr("Un PC relié met ses cœurs et sa mémoire à disposition de ce Binome tant que tu l'y laisses. Un worker est une machine à part, un petit serveur par exemple, toujours au service de Binome. Un agent peut y travailler si elle accepte ses projets : choisis la machine sur la fiche de l'agent.")}>
        <Show when={lu()} fallback={<p class="liste-vide">{etat.error ? errorText(etat.error) : tr("Chargement…")}</p>}>
          {(e) => (
            <>
              <Show when={e().machines.length > 0} fallback={<p class="liste-vide">{tr("Aucune machine reliée.")}</p>}>
                <ul class="machines-liste">
                  <For each={e().machines}>{ligne}</For>
                </ul>
              </Show>
              <Show when={ajout()}>
                {(a) => (
                  <div class="machines-ajout">
                    <Show when={a().worker} fallback={<AjoutPc code={a().code} />}>
                      <ol>
                        <li>{tr("Prends une machine Linux avec systemd et Podman, au même processeur que ce Binome ({processeur}), qui n'a pas déjà un serveur Binome.", { processeur: a().code.processeur })}</li>
                        <li>
                          {tr("Colle cette commande dans un terminal de cette machine. Elle y installe Binome, qui se relance seul :")}
                          <Commande texte={a().code.commande} />
                        </li>
                      </ol>
                      <p class="muted small">
                        {balises(tr("Elle sert une fois et vaut quinze minutes. Des agents de tous tes projets pourront y travailler. Pour ne pas tout offrir, ajoute par exemple <code>--coeurs 4 --memoire 8192</code> (en Mo)."))}
                      </p>
                    </Show>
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
                      <p>{tr("Ouvre d'abord l'accès depuis un autre appareil, sans lequel aucune machine ne peut joindre ce Binome.")}</p>
                      <button class="primaire" onClick={() => props.ouvrirAcces()}>{tr("Ouvrir l'accès")}</button>
                    </>
                  }
                >
                  <Show
                    when={ajout()}
                    fallback={
                      <>
                        <button class="primaire" disabled={occupe()} onClick={() => ajouter(false)}>{tr("Ajouter un PC")}</button>
                        <button disabled={occupe()} onClick={() => ajouter(true)}>{tr("Ajouter un worker")}</button>
                      </>
                    }
                  >
                    <button onClick={() => setAjout(null)}>{tr("Fermer")}</button>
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
