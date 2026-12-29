import { For, Show, createSignal, type JSX, onCleanup } from "solid-js";

import { type ProjectAgent, type ServeurMcp, api } from "../api";
import { errorText } from "../dossiers";
import { type Saisie, type ServeurSaisi, ajouter, lireConfiguration, recoit, resume, saisieDe, saisieVide, serveurDe, sontOutils } from "../serveursMcp";
import { Choix, Confirmer } from "./Champs";
import Icone from "./Icone";
import Ligne, { Groupe } from "./Ligne";
import { tr } from "../langues/langue";

/** Un secret cité dans une valeur : le moteur met la vraie à sa place. */
const UN_SECRET = `\${secret:${tr("NOM||d'un secret")}}`;
const MA_CLE = `\${secret:${tr("MA_CLE||nom d'un secret")}}`;
// pas-un-texte : un en-tête HTTP
const EN_TETE = `Authorization: Bearer ${MA_CLE}`;

const GENRES: { valeur: Saisie["kind"]; libelle: string }[] = [
  { valeur: "command", libelle: tr("Commande") },
  { valeur: "http", libelle: tr("Adresse HTTP") },
  { valeur: "sse", libelle: tr("Adresse HTTP (ancien, SSE)") },
];

/** Rubrique « Serveurs MCP » des réglages et des réglages du projet : des
 * outils en plus pour les agents, par exemple un logiciel de CAO (voir
 * docs/serveurs-mcp.md). `onChange` reçoit la nouvelle liste (et le renommage
 * éventuel) et rend l'erreur du moteur, ou `null`. */
export default function ServeursMcpSection(props: {
  serveurs: ServeurMcp[];
  /** Vu d'un projet : ses agents, les serveurs des réglages et ceux des plugins. */
  projet?: {
    id: string;
    agents: ProjectAgent[];
    herites: ServeurMcp[];
    plugins: ServeurMcp[];
    onAgent: (id: string, s: ServeurMcp) => void;
  };
  onChange: (liste: ServeurMcp[], renomme?: { de: string; vers: string }) => Promise<string | null>;
}) {
  const [saisie, setSaisie] = createSignal<Saisie | null>(null);
  // Le serveur modifié ; aucun : un ajout.
  const [modifie, setModifie] = createSignal<string | null>(null);
  const [collage, setCollage] = createSignal<string | null>(null);
  const [erreur, setErreur] = createSignal<string | null>(null);
  // L'essai : du serveur saisi (`""`) ou d'un serveur de la liste.
  const [essai, setEssai] = createSignal<{
    nom: string;
    outils?: { nom: string; description: string }[];
    faute?: string;
  } | null>(null);
  let coupure: AbortController | undefined;
  onCleanup(() => coupure?.abort());
  const arreterEssai = () => {
    coupure?.abort();
    coupure = undefined;
    setEssai(null);
  };
  const essayer = async (nom: string, s: ServeurMcp) => {
    arreterEssai();
    setErreur(null);
    const c = (coupure = new AbortController());
    setEssai({ nom });
    try {
      const { outils } = await api.essayerServeur(s, props.projet?.id, c.signal);
      if (coupure === c) setEssai({ nom, outils });
    } catch (e) {
      if (coupure === c) setEssai({ nom, faute: errorText(e) });
    }
  };
  const enEssai = (nom: string) => {
    const e = essai();
    return e?.nom === nom && !e.outils && !e.faute;
  };
  const Essai = (p: { nom: string }) => (
    <Show when={essai()?.nom === p.nom && essai()}>
      {(e) => (
        <div class="essai-mcp">
          <Show when={enEssai(p.nom)}>
            <p class="small" role="status">{tr("Essai depuis ce PC… Un premier lancement peut prendre une minute.")}</p>
            <button type="button" class="petit discret" onClick={arreterEssai}>{tr("Arrêter")}</button>
          </Show>
          <Show when={e().faute}>
            <p class="error small" role="alert">
              {e().faute}
            </p>
          </Show>
          <Show when={e().outils}>
            {(outils) => (
              <>
                <p class="small" role="status">{tr("Ça marche : {outils}.", { outils: sontOutils(outils().length) })}</p>
                <ul class="small">
                  <For each={outils()}>
                    {(o) => (
                      <li>
                        <span class="mono">{o.nom}</span> <span class="muted">{o.description}</span>
                      </li>
                    )}
                  </For>
                </ul>
              </>
            )}
          </Show>
        </div>
      )}
    </Show>
  );
  // Ajouté à un projet, un serveur sert d'abord à ses agents ; dans les
  // réglages, l'humain choisit s'il va à tous les projets.
  const office = () => props.projet !== undefined;
  const roster = () => props.projet?.agents.filter((a) => !a.spawnedBy) ?? [];
  // Compte les formulaires ouverts ou refermés : une réponse tardive ne ferme
  // que celui dont elle parle.
  let ouverture = 0;
  const fermer = () => {
    ouverture++;
    setSaisie(null);
    setModifie(null);
    setCollage(null);
    setErreur(null);
    if (essai()?.nom === "") arreterEssai();
  };
  const ouvrir = (s: Saisie, nom: string | null) => {
    fermer();
    setSaisie(s);
    setModifie(nom);
  };
  const changer = (c: Partial<Saisie>) => setSaisie({ ...saisie()!, ...c });
  /** Enregistre la liste ; rend `true` si le moteur l'accepte. */
  const garder = async (liste: ServeurMcp[], renomme?: { de: string; vers: string }) => {
    const faute = await props.onChange(liste, renomme);
    setErreur(faute);
    return faute === null;
  };
  /** Enregistre ce que dit le formulaire ouvert, puis le referme. */
  const envoyer = async (liste: ServeurMcp[], renomme?: { de: string; vers: string }) => {
    const mien = ouverture;
    if ((await garder(liste, renomme)) && ouverture === mien) fermer();
  };
  const retirer = async (nom: string) => {
    if ((await garder(props.serveurs.filter((x) => x.name !== nom))) && modifie() === nom) fermer();
  };
  const valider = (e: Event) => {
    e.preventDefault();
    const s = serveurDe(saisie()!);
    if (typeof s === "string") return setErreur(s);
    const ancien = modifie();
    if (ancien === null) {
      if (props.serveurs.some((x) => x.name.toLowerCase() === s.name.toLowerCase()))
        return setErreur(tr("un serveur s'appelle déjà « {name} »", { name: s.name }));
      return envoyer([...props.serveurs, s]);
    }
    const liste = props.serveurs.map((x) => (x.name === ancien ? s : x));
    return envoyer(liste, s.name === ancien ? undefined : { de: ancien, vers: s.name });
  };
  const essayerSaisie = () => {
    const s = serveurDe(saisie()!);
    if (typeof s === "string") return setErreur(s);
    // Le nom peut attendre l'enregistrement.
    return essayer("", { ...s, name: s.name || "essai" });
  };
  const importer = (e: Event) => {
    e.preventDefault();
    const lus = lireConfiguration(collage()!, office());
    if (typeof lus === "string") return setErreur(lus);
    return envoyer(ajouter(props.serveurs, lus));
  };

  const ligne = (s: ServeurMcp, herite: boolean, plugin = false) => (
    <li data-serveur={s.name} classList={{ herite }}>
      <div class="element-texte">
        <span class="element-nom mono">{s.name}</span>
        <Show when={!plugin} fallback={<span class="small muted">{tr("Outils pour les agents en conteneur")}</span>}>
          <span class="mono small muted chemin">{resume(s)}</span>
        </Show>
      </div>
      <Show when={!props.projet}>
        <label class="element-case">
          <input
            type="checkbox"
            aria-label={tr("{name} à tous les agents", { name: s.name })}
            checked={s.everyone}
            onChange={() => void garder(props.serveurs.map((x) => (x.name === s.name ? { ...x, everyone: !x.everyone } : x)))}
          />
          {tr("À tous les agents")}
        </label>
      </Show>
      <Show when={herite}>
        <span class="etat-herite">{plugin ? tr("Plugin {resume}", { resume: resume(s) }) : tr("Hérité de l'application")}</span>
      </Show>
      <div class="element-actions">
        <Show when={!plugin}>
          <button class="petit discret" aria-label={tr("Essayer {name}", { name: s.name })} disabled={enEssai(s.name)} onClick={() => void essayer(s.name, s)}>{tr("Essayer")}</button>
        </Show>
        <Show when={!herite && s.kind !== "service"}>
          <button class="petit discret" aria-label={tr("Modifier {name}", { name: s.name })} onClick={() => ouvrir(saisieDe(s as ServeurSaisi), s.name)}>{tr("Modifier")}</button>
          <Confirmer
            nom={tr("Retirer")}
            titre={tr("Retirer {name}", { name: s.name })}
            confirme={tr("Retirer pour de bon")}
            onOui={() => retirer(s.name)}
          />
        </Show>
      </div>
      <Show when={props.projet && roster().length > 0}>
        <div class="element-cases" role="group" aria-label={tr("Agents qui reçoivent {name}", { name: s.name })}>
          <span class="ligne-aide">{tr("Reçu par")}</span>
          <For each={roster()}>
            {(a) => (
              <label>
                <input
                  type="checkbox"
                  aria-label={tr("{agent} reçoit {serveur}", { agent: a.name, serveur: s.name })}
                  checked={recoit(a, s)}
                  onChange={() => props.projet!.onAgent(a.id, s)}
                />
                {a.name}
              </label>
            )}
          </For>
        </div>
      </Show>
      <Essai nom={s.name} />
    </li>
  );
  const vide = () => props.serveurs.length === 0 && [...(props.projet?.herites ?? []), ...(props.projet?.plugins ?? [])].length === 0;
  const Pied = (p: { valider: string; children?: JSX.Element }) => (
    <div class="groupe-pied">
      <Erreur />
      {p.children}
      <button type="button" onClick={fermer}>{tr("Annuler")}</button>
      <button type="submit" class="primaire">
        {p.valider}
      </button>
    </div>
  );
  const Erreur = () => (
    <Show when={erreur()}>
      <p class="error small" role="alert">
        {erreur()}
      </p>
    </Show>
  );

  return (
    <section class="serveurs-mcp">
      <Groupe
        nu
        cle={tr("Serveurs MCP")}
        aide={
          props.projet
            ? tr("Coche les agents qui reçoivent chaque serveur.")
            : tr("Proposés à tous les projets. Ton mail, ton agenda ou Notion se relient dans « Services reliés », sans clé à copier. Un serveur qui n'est pas « à tous les agents » se choisit dans les réglages de chaque projet.")
        }
        action={
          <Show when={saisie() === null && collage() === null}>
            <div class="element-actions">
              <button
                class="petit discret"
                onClick={() => {
                  fermer();
                  setCollage("");
                }}
              >{tr("Coller une configuration")}</button>
              <button class="petit" onClick={() => ouvrir(saisieVide(office()), null)}>
                <Icone nom="plus" taille={16} />
                {tr("Ajouter un serveur")}
              </button>
            </div>
          </Show>
        }
      >
        <Show when={saisie() === null && collage() === null}>
          <Erreur />
        </Show>
        <ul class="liste-reglages">
          <For each={props.projet?.herites ?? []}>{(s) => ligne(s, true)}</For>
          <For each={props.serveurs}>{(s) => ligne(s, false)}</For>
          <For each={props.projet?.plugins ?? []}>{(s) => ligne(s, true, true)}</For>
          <Show when={vide()}>
            <li class="liste-vide">{tr("Aucun serveur ajouté.")}</li>
          </Show>
        </ul>
      </Groupe>
      <Show when={saisie()}>
        {(s) => (
          <Groupe titre={modifie() === null ? tr("Nouveau serveur") : tr("Modifier « {nom} »", { nom: modifie() })}>
            <form aria-label={tr("Serveur MCP")} onSubmit={valider}>
              <Ligne nom={tr("Nom")}>
                {(l) => (
                  <input {...l} class="mono" placeholder={tr("freecad")} value={s().name} onInput={(e) => changer({ name: e.currentTarget.value })} />
                )}
              </Ligne>
              <Ligne nom={tr("Se joint par")}>
                {(l) => (
                  <Choix
                    {...l}
                    valeur={s().kind}
                    options={GENRES}
                    onChange={(kind) => changer({ kind: kind as Saisie["kind"] })}
                  />
                )}
              </Ligne>
              <Ligne nom={s().kind === "command" ? tr("Commande") : tr("Adresse")} large>
                {(l) => (
                  <input
                    {...l}
                    class="mono"
                    placeholder={s().kind === "command" ? tr("uvx freecad-mcp") : "http://localhost:9876/mcp"}
                    value={s().cible}
                    onInput={(e) => changer({ cible: e.currentTarget.value })}
                  />
                )}
              </Ligne>
              <Ligne
                nom={s().kind === "command" ? tr("Variables") : tr("En-têtes")}
                aide={tr("Une par ligne. Une clé va dans les secrets : {secret} prend sa valeur.", { secret: UN_SECRET })}
                large
              >
                {(l) => (
                  <textarea
                    {...l}
                    class="mono"
                    rows={2}
                    placeholder={s().kind === "command" ? tr("CLE={secret}", { secret: MA_CLE }) : EN_TETE}
                    value={s().variables}
                    onInput={(e) => changer({ variables: e.currentTarget.value })}
                  />
                )}
              </Ligne>
              <Ligne nom={tr("Ports du PC")} aide={tr("Facultatif : ceux du logiciel que le serveur pilote. Un agent dans un conteneur n'en joint aucun autre.")}>
                {(l) => (
                  <input {...l} class="mono" placeholder="9875" value={s().ports} onInput={(e) => changer({ ports: e.currentTarget.value })} />
                )}
              </Ligne>
              <Ligne nom={tr("Donner à tous les agents")}>
                {(l) => <input {...l} type="checkbox" checked={s().everyone} onChange={(e) => changer({ everyone: e.currentTarget.checked })} />}
              </Ligne>
              <Essai nom="" />
              <Pied valider={tr("Enregistrer le serveur")}>
                <button type="button" disabled={enEssai("")} onClick={() => void essayerSaisie()}>{tr("Essayer la connexion")}</button>
              </Pied>
            </form>
          </Groupe>
        )}
      </Show>
      <Show when={collage() !== null}>
        <Groupe titre={tr("Coller une configuration")}>
          <form aria-label={tr("Configuration MCP")} onSubmit={importer}>
            <Ligne
              nom={tr("Configuration")}
              aide={tr("Le bloc JSON que donne la page du serveur. Une clé collée ici reste en clair : enregistre-la dans les secrets et écris {secret} à sa place.", { secret: UN_SECRET })}
              large
            >
              {(l) => (
                <textarea
                  {...l}
                  class="mono"
                  rows={6}
                  placeholder={'{ "mcpServers": { "freecad": { "command": "uvx", "args": ["freecad-mcp"] } } }'}
                  value={collage()!}
                  onInput={(e) => setCollage(e.currentTarget.value)}
                />
              )}
            </Ligne>
            <Pied valider={tr("Ajouter ces serveurs")} />
          </form>
        </Groupe>
      </Show>
    </section>
  );
}
