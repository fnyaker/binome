// Serveurs MCP ajoutés par l'humain : règles pures des réglages et des
// réglages du projet (voir docs/serveurs-mcp.md). Le moteur revérifie tout.

import type { ProjectAgent, ServeurMcp, VariableMcp } from "./api";
import { tr, trn } from "./langues/langue";

// Stryker disable next-line MethodExpression: tout en majuscules se compare aussi bien
const cle = (nom: string) => nom.trim().toLowerCase();

/** Ce que l'humain tape dans le formulaire. */
export interface Saisie {
  name: string;
  kind: Exclude<ServeurMcp["kind"], "service">;
  /** La ligne de commande, ou l'adresse. */
  cible: string;
  /** Variables d'environnement ou en-têtes, un `NOM=valeur` par ligne. */
  variables: string;
  /** Ports du PC, séparés par des espaces ou des virgules. */
  ports: string;
  everyone: boolean;
}

export function saisieVide(everyone: boolean): Saisie {
  return { name: "", kind: "command", cible: "", variables: "", ports: "", everyone };
}

/** Découpe une ligne de commande comme un shell simple : espaces, guillemets
 * simples et doubles, `\` hors des guillemets simples. Rien n'est interprété
 * (ni `$`, ni `|`). `null` : un guillemet n'est pas fermé. */
export function decouper(ligne: string): string[] | null {
  const mots: string[] = [];
  let mot: string | null = null;
  let guillemet = "";
  for (let i = 0; i < ligne.length; i++) {
    const c = ligne[i];
    if (c === "\\" && guillemet !== "'" && i + 1 < ligne.length) mot = (mot ?? "") + ligne[++i];
    else if (guillemet !== "") {
      if (c === guillemet) guillemet = "";
      else mot += c;
    } else if (c === "'" || c === '"') {
      guillemet = c;
      mot ??= "";
    } else if (/\s/.test(c)) {
      if (mot !== null) mots.push(mot);
      mot = null;
    } else mot = (mot ?? "") + c;
  }
  if (guillemet !== "") return null;
  if (mot !== null) mots.push(mot);
  return mots;
}

/** Un mot tel que `decouper` le relit. */
function citer(mot: string): string {
  return /^[^\s'"\\]+$/.test(mot) ? mot : `'${mot.replaceAll("'", "'\\''")}'`;
}

export function ligneDeCommande(command: string, args: string[]): string {
  return [command, ...args].map(citer).join(" ");
}

/** Lit des lignes `NOM=valeur` (ou `En-tete: valeur`) ; une ligne vide ne
 * compte pas. Rend l'erreur en texte. */
export function lireVariables(texte: string, separateur: "=" | ":"): VariableMcp[] | string {
  const sortie: VariableMcp[] = [];
  for (const ligne of texte.split("\n")) {
    if (ligne.trim() === "") continue;
    const i = ligne.indexOf(separateur);
    if (i < 1) return tr("« {ligne} » : écris NOM{separateur}valeur, une par ligne", { ligne: ligne.trim(), separateur });
    sortie.push({ name: ligne.slice(0, i).trim(), value: ligne.slice(i + 1).trim() });
  }
  return sortie;
}

function lirePorts(texte: string): number[] | string {
  const ports: number[] = [];
  // Stryker disable next-line Regex: sans le +, les mots vides en plus sont passés
  for (const mot of texte.split(/[\s,;]+/)) {
    if (mot === "") continue;
    const port = Number(mot);
    if (!/^\d+$/.test(mot) || port < 1 || port > 65535) return tr("« {mot} » n'est pas un port (1 à 65535)", { mot });
    ports.push(port);
  }
  return ports;
}

const separateurDe = (kind: Saisie["kind"]) => (kind === "command" ? "=" : ":");

/** Le serveur que décrit la saisie, ou l'erreur en texte. */
export function serveurDe(s: Saisie): ServeurMcp | string {
  const variables = lireVariables(s.variables, separateurDe(s.kind));
  if (typeof variables === "string") return variables;
  const ports = lirePorts(s.ports);
  if (typeof ports === "string") return ports;
  const commun = { name: s.name.trim(), everyone: s.everyone, ports };
  if (s.kind !== "command") return { ...commun, kind: s.kind, url: s.cible.trim(), headers: variables };
  const mots = decouper(s.cible);
  if (mots === null) return tr("un guillemet de la commande n'est pas fermé");
  return { ...commun, kind: "command", command: mots[0] ?? "", args: mots.slice(1), env: variables };
}

const lignes = (l: VariableMcp[], separateur: string) => l.map((v) => `${v.name}${separateur}${v.value}`).join("\n");

/** Un serveur que cette page modifie : pas un service relié. */
export type ServeurSaisi = Exclude<ServeurMcp, { kind: "service" }>;

/** La saisie qui redonne `s`, pour le modifier. */
export function saisieDe(s: ServeurSaisi): Saisie {
  const commun = { name: s.name, kind: s.kind, ports: (s.ports ?? []).join(" "), everyone: s.everyone };
  return s.kind === "command"
    ? { ...commun, cible: ligneDeCommande(s.command, s.args), variables: lignes(s.env, "=") }
    : { ...commun, cible: s.url, variables: lignes(s.headers, ": ") };
}

/** Le nombre d'outils trouvés par un essai. */
export const sontOutils = (n: number): string => (n === 0 ? tr("aucun outil") : trn(n, "{n} outil", "{n} outils"));

/** Comment le serveur se joint, en une ligne. */
export function resume(s: ServeurMcp): string {
  if (s.kind === "service") return s.ecriture ? tr("Service relié, lecture et écriture") : tr("Service relié, lecture seule");
  return s.kind === "command" ? ligneDeCommande(s.command, s.args) : s.url;
}

type Objet = Record<string, unknown>;
const objet = (v: unknown): Objet | null => (Object(v) === v && !Array.isArray(v) ? (v as Objet) : null);
const paires = (v: unknown): VariableMcp[] =>
  Object.entries(objet(v) ?? {}).map(([name, value]) => ({ name, value: String(value) }));

/** Lit la configuration que donnent les pages des serveurs MCP :
 * `{ "mcpServers": { "nom": { "command", "args", "env" } } }`, ou `url` et
 * `headers`, avec ou sans l'enveloppe. Rend l'erreur en texte. */
export function lireConfiguration(texte: string, everyone: boolean): ServeurMcp[] | string {
  let racine: Objet | null;
  try {
    racine = objet(JSON.parse(texte));
  } catch {
    return tr("Ce texte n'est pas du JSON : copie tout le bloc, accolades comprises.");
  }
  const serveurs = Object.entries(objet(racine?.mcpServers) ?? objet(racine?.servers) ?? racine ?? {});
  if (serveurs.length === 0) return tr("Aucun serveur dans cette configuration.");
  const sortie: ServeurMcp[] = [];
  for (const [name, brut] of serveurs) {
    const s = objet(brut) ?? {};
    const url = s.url ?? s.httpUrl ?? s.serverUrl;
    if (typeof s.command === "string") {
      const args = Array.isArray(s.args) ? s.args.map(String) : [];
      sortie.push({ name, kind: "command", command: s.command, args, env: paires(s.env), everyone });
    } else if (typeof url === "string") {
      sortie.push({ name, kind: s.type === "sse" ? "sse" : "http", url, headers: paires(s.headers), everyone });
    } else return tr("« {name} » n'a ni commande ni adresse", { name });
  }
  return sortie;
}

/** `ajouts` prennent la place des serveurs du même nom, ou s'ajoutent. */
export function ajouter(liste: ServeurMcp[], ajouts: ServeurMcp[]): ServeurMcp[] {
  return ajouts.reduce((l, a) => {
    const i = l.findIndex((s) => cle(s.name) === cle(a.name));
    return i < 0 ? [...l, a] : l.map((s, j) => (j === i ? a : s));
  }, liste);
}

/** Les serveurs que propose un projet : ceux des réglages, remplacés par ceux
 * du projet du même nom, puis les siens. Miroir de
 * `binome_store::serveurs_mcp::effectifs`. */
export function effectifs(app: ServeurMcp[], projet: ServeurMcp[]): ServeurMcp[] {
  return ajouter(app, projet);
}

/** Les serveurs des réglages que le projet ne remplace pas. */
export function herites(app: ServeurMcp[], projet: ServeurMcp[]): ServeurMcp[] {
  return app.filter((a) => !projet.some((p) => cle(p.name) === cle(a.name)));
}

/** L'agent reçoit-il ce serveur ? */
export function recoit(agent: ProjectAgent, s: ServeurMcp): boolean {
  return agent.mcp == null ? s.everyone : agent.mcp.some((n) => cle(n) === cle(s.name));
}

/** Coche ou décoche `s` pour l'agent `id`. Sa sélection part de ce qu'il
 * reçoit déjà ; redevenue celle donnée d'office, elle disparaît et l'agent
 * suit de nouveau les réglages. */
export function basculer(agents: ProjectAgent[], id: string, serveurs: ServeurMcp[], s: ServeurMcp): ProjectAgent[] {
  return agents.map((a) => {
    if (a.id !== id) return a;
    const garde = serveurs.filter((x) => recoit(a, x) !== (cle(x.name) === cle(s.name)));
    const office = serveurs.every((x) => x.everyone === garde.includes(x));
    return { ...a, mcp: office ? null : garde.map((x) => x.name) };
  });
}

/** Les sélections suivent un serveur renommé. */
export function renommer(agents: ProjectAgent[], de: string, vers: string): ProjectAgent[] {
  return agents.map((a) => (a.mcp ? { ...a, mcp: a.mcp.map((n) => (cle(n) === cle(de) ? vers : n)) } : a));
}
