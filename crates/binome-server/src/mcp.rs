//! Le serveur MCP de Binome : les outils que le moteur met à la disposition
//! des agents (écrire, ouvrir un canal, lire, lister les agents et les
//! dossiers, lire et modifier le canevas, créer et tuer des sous-agents),
//! parlés en JSON-RPC.
//!
//! Le moteur répond sur `POST /api/projects/{id}/mcp?agent={agentId}` ; un
//! harness ne sait lancer que des serveurs MCP « stdio », d'où le pont
//! (`binome mcp`, voir [`crate::bridge`]) qui relaie chaque ligne vers cette
//! route. Les règles sont décrites dans `docs/conversation.md` et
//! `docs/canevas-et-sous-agents.md`.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU16, Ordering};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::AppState;
use crate::chat::copies::{HORS_COPIE, HORS_COPIE_TEXTE};
use crate::chat::roles;
use crate::chat::securite::{ARCHIVED_TOOL_TEXT, WRITE_TOOLS};
use crate::chat::subagents::SousAgent;
use crate::chat::tools::{READ_DEFAULT, READ_MAX};
use crate::chat::{Chat, canvas};
use crate::depot::outils as depot;
use crate::navigateur::outils as navigateur;
use crate::observations;
use crate::recettes::outils as recettes;
use crate::room::Room;

/// Version du protocole MCP annoncée quand le client n'en demande pas.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// Comment lancer le serveur MCP d'un agent : le programme (le moteur lui-même,
/// fixé au démarrage) et le port d'écoute réel (connu une fois le port ouvert).
pub struct McpLauncher {
    command: Mutex<Option<PathBuf>>,
    port: AtomicU16,
    secret: String,
}

impl McpLauncher {
    pub fn new(secret: &str) -> Self {
        Self {
            command: Mutex::new(None),
            port: AtomicU16::new(0),
            secret: secret.to_string(),
        }
    }

    /// Le jeton de cet agent, qui n'ouvre que son propre serveur MCP : celui du
    /// moteur est à l'humain, et ouvrirait tout le reste (les réglages, les
    /// accords, un terminal).
    pub(crate) fn jeton(&self, project: &str, agent: &str) -> String {
        let texte = [&self.secret, project, agent].join("\0");
        let empreinte = Sha256::digest(texte.as_bytes());
        empreinte.iter().map(|o| format!("{o:02x}")).collect()
    }

    pub fn set_command(&self, command: PathBuf) {
        *self.command.lock().unwrap() = Some(command);
    }

    pub fn command(&self) -> Option<PathBuf> {
        self.command.lock().unwrap().clone()
    }

    pub fn set_port(&self, port: u16) {
        self.port.store(port, Ordering::SeqCst);
    }

    /// Le port du moteur, `0` tant qu'il n'est pas ouvert.
    pub fn port(&self) -> u16 {
        self.port.load(Ordering::SeqCst)
    }

    /// La description ACP (`mcpServers` de `session/new`) du serveur MCP de
    /// `agent` dans `project`. `None` tant que le programme ou le port sont
    /// inconnus : l'agent n'a alors pas d'outils. Dans un conteneur
    /// (`container`), le pont est le script Node `binome-mcp` de l'image, qui ne
    /// demande que le port.
    pub fn server(&self, project: &str, agent: &str, container: bool) -> Option<Value> {
        self.pont("binome", "mcp", project, agent, container)
    }

    /// De même pour le relais d'un service relié (`docs/services-relies.md`) :
    /// tout harness sait lancer le pont, et l'accès reste au moteur.
    pub(crate) fn service(
        &self,
        service: &str,
        project: &str,
        agent: &str,
        container: bool,
    ) -> Option<Value> {
        let route = format!("services/{}/mcp", percent_encode(service));
        self.pont(service, &route, project, agent, container)
    }

    fn pont(
        &self,
        nom: &str,
        route: &str,
        project: &str,
        agent: &str,
        container: bool,
    ) -> Option<Value> {
        let port = self.port.load(Ordering::SeqCst);
        if port == 0 {
            return None;
        }
        let url = endpoint(port, project, route, agent);
        if container {
            return Some(json!({
                "name": nom,
                "command": "binome-mcp",
                "args": [url, self.jeton(project, agent)],
                "env": []
            }));
        }
        let command = self.command()?;
        Some(json!({
            "name": nom,
            "command": command.to_string_lossy(),
            "args": ["mcp", "--url", url, "--token", self.jeton(project, agent)],
            "env": []
        }))
    }
}

/// L'adresse du serveur MCP d'un agent.
fn endpoint(port: u16, project: &str, route: &str, agent: &str) -> String {
    format!(
        "http://127.0.0.1:{port}/api/projects/{}/{route}?agent={}",
        percent_encode(project),
        percent_encode(agent)
    )
}

/// Encode tout sauf les caractères sûrs dans une URL (lettres, chiffres, `-_.~`).
fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Traite un message JSON-RPC venu de l'agent `agent_id` du projet de `room`.
/// `None` : rien à répondre (notification).
pub async fn handle(s: &AppState, room: &Room, agent_id: &str, message: &Value) -> Option<Value> {
    let Some(object) = message.as_object() else {
        return Some(failure(Value::Null, -32600, "Requête invalide."));
    };
    let id = object.get("id").cloned();
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return id.map(|id| failure(id, -32600, "Requête invalide : pas de méthode."));
    };
    // Sans identifiant, c'est une notification : on n'y répond pas.
    let id = id?;
    let params = object.get("params").unwrap_or(&Value::Null);
    Some(match method {
        "initialize" => success(id, initialize(params)),
        "ping" | "notifications/initialized" => success(id, json!({})),
        "tools/list" => success(id, json!({ "tools": outils_de(room, agent_id) })),
        "tools/call" => match call_tool(s, room, agent_id, params).await {
            Ok(result) => success(id, result),
            Err(message) => failure(id, -32602, &message),
        },
        other => failure(id, -32601, &format!("Méthode inconnue : {other}")),
    })
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn initialize(params: &Value) -> Value {
    json!({
        "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "binome", "version": env!("CARGO_PKG_VERSION") }
    })
}

/// Les outils d'un agent : ceux de Binome, et les flux du projet ouverts aux
/// agents.
fn outils_de(room: &Room, agent_id: &str) -> Value {
    let mut tools = tool_list(room.chat().is_ordinary(agent_id));
    if let Some(liste) = tools.as_array_mut() {
        if room.chat().en_copie(agent_id) {
            liste.retain(|t| !HORS_COPIE.iter().any(|n| t["name"] == *n));
            liste.extend(crate::chat::copies::tool_list());
        }
        if room.chat().lecture_seule(agent_id) {
            liste.retain(|t| t["name"].as_str().is_some_and(roles::permis));
        } else {
            liste.extend(crate::flux::outils::outils_du_projet(room));
        }
        let propose = room.chat().propose(agent_id);
        liste.retain(|t| t["name"].as_str().is_some_and(&propose));
    }
    tools
}

/// Les outils, avec le schéma JSON de leurs arguments. Ceux des sous-agents
/// ne sont listés que pour un agent `ordinary` (ni dupliquable ni sous-agent).
fn tool_list(ordinary: bool) -> Value {
    let mut tools = channel_tools();
    tools.extend(canvas_tools());
    tools.extend(crate::cadres::tool_list());
    tools.extend(crate::cartes::outils::tool_list());
    tools.extend(crate::cartes::file::tool_list());
    tools.extend(crate::modeles::tool_list());
    tools.extend(crate::bus::tool_list());
    tools.extend(observation_tools());
    tools.extend(recettes::tool_list());
    tools.extend(navigateur::tool_list());
    tools.extend(crate::hublot::outils::tool_list());
    tools.extend(crate::code::outils::tool_list());
    tools.extend(crate::langages::outils::tool_list());
    tools.extend(crate::cartes::montrer::tool_list());
    tools.extend(crate::cartes::annotations::tool_list());
    tools.extend(crate::cartes::pieces::outils::tool_list());
    tools.extend(crate::croquis::tool_list());
    tools.extend(crate::retouche::outils::tool_list());
    tools.extend(crate::connaissances::outils::tool_list());
    tools.extend(crate::methodes::outils::tool_list());
    tools.extend(depot::tool_list());
    tools.extend(crate::flux::outils::tool_list());
    tools.extend(crate::projets::tool_list());
    tools.extend(recettes::tool_list_services());
    if ordinary {
        tools.extend(subagent_tools());
    }
    Value::Array(tools)
}

/// Lancer un flux, par `lancer_flux` ou par son propre outil.
const LANCE_UN_FLUX: &str = "Lance un flux de travail";

/// Ce que fait chaque outil, tel que l'humain le lit dans le fil.
pub(crate) const LIBELLES: [(&str, &str); 95] = [
    ("ecrire", "Écrit un message"),
    ("ouvrir_canal", "Parle à d'autres agents"),
    ("lire_canal", "Relit la conversation"),
    ("relire_dictee", "Relit le texte exact de ta dictée"),
    ("lister_canaux", "Regarde ses canaux"),
    ("lister_agents", "Regarde qui peut aider"),
    ("lister_dossiers", "Regarde ses dossiers"),
    ("lister_canevas", "Regarde les canevas"),
    ("lire_canevas", "Lit le canevas"),
    ("ajouter_note", "Ajoute une note au canevas"),
    ("modifier_element", "Modifie un élément du canevas"),
    ("supprimer_element", "Supprime un élément du canevas"),
    ("creer_sous_canevas", "Crée un sous-canevas"),
    ("creer_cadre", "Groupe des éléments dans un cadre"),
    ("modifier_cadre", "Modifie un cadre"),
    ("ranger", "Range le canevas"),
    ("creer_carte", "Crée une carte"),
    ("modifier_carte", "Modifie une carte"),
    ("lire_carte", "Lit une carte"),
    ("essayer_carte", "Essaie une carte"),
    ("erreurs_carte", "Cherche les erreurs d'une carte"),
    ("historique_carte", "Regarde l'historique d'une carte"),
    ("revenir_carte", "Remet une carte à une version précédente"),
    ("backend_carte", "Essaie le back-end d'une carte"),
    ("lister_modeles", "Regarde les modèles de cartes"),
    ("lire_modele", "Lit un modèle de carte"),
    ("enregistrer_modele", "Enregistre un modèle de carte"),
    ("guide_echanges", "Lit comment les cartes communiquent"),
    ("appeler_carte", "Interroge une carte"),
    ("publier_evenement", "Envoie un événement aux cartes"),
    ("lire_evenements", "Lit les événements des cartes"),
    ("lister_sujets", "Regarde les sujets des cartes"),
    ("observer_element", "Surveille un élément du canevas"),
    ("ne_plus_observer", "Arrête de surveiller un élément"),
    ("lister_observations", "Regarde ce qui est surveillé"),
    ("lister_recettes", "Regarde les recettes"),
    ("lancer_recette", "Lance une recette"),
    ("lire_journal", "Lit le journal d'une recette"),
    ("arreter_recette", "Arrête une recette"),
    ("deployer", "Lance les services du projet"),
    ("remettre_donnees", "Remet les données d'essai à zéro"),
    ("capturer_apercu", "Capture l'aperçu"),
    ("demander_avis", "Demande ton avis sur l'aperçu"),
    ("tester_version", "Relance les tests de la version montrée"),
    ("noter_bug", "Note le test qui attrape un bug"),
    ("ouvrir_page", "Ouvre une page dans son navigateur"),
    ("lire_page", "Lit la page de son navigateur"),
    ("agir_page", "Agit dans la page de son navigateur"),
    ("voir_page", "Regarde la page de son navigateur"),
    ("fermer_navigateur", "Ferme son navigateur"),
    ("voir_bureau", "Regarde le bureau"),
    ("agir_bureau", "Agit dans le bureau"),
    ("lancer_bureau", "Lance un programme dans le bureau"),
    (
        "fichiers_modifies_par_humain",
        "Regarde les fichiers que tu as changés",
    ),
    ("propositions", "Lit tes propositions"),
    ("repondre_proposition", "Répond à ta proposition"),
    ("montrer_fichier", "Te montre un fichier"),
    ("annotations", "Lit tes annotations"),
    ("repondre_annotation", "Répond à ton annotation"),
    ("lire_document", "Lit un document des cartes"),
    ("deposer_document", "Dépose un document pour les cartes"),
    ("finir_tache", "Rend sa tâche"),
    ("reserver_fichier", "Réserve des fichiers"),
    ("liberer_fichier", "Libère des fichiers"),
    ("diagnostics", "Cherche les erreurs du code"),
    ("dessiner_croquis", "Dessine sur un croquis"),
    ("creer_image", "Crée une image"),
    ("retoucher_image", "Retouche une image"),
    ("retoucher_par_modele", "Fait redessiner une image"),
    ("suivre_image", "Attend une image"),
    ("commiter", "Fait un commit"),
    ("pousser", "Pousse les commits"),
    ("recuperer", "Récupère les commits du distant"),
    ("etat_copie", "Regarde où en est sa copie"),
    ("mettre_a_jour_copie", "Met sa copie à jour"),
    ("rendre_copie", "Rend son travail"),
    ("chercher", "Cherche dans le projet"),
    ("lire_source", "Lit une source trouvée"),
    ("retenir", "Retient une note pour le projet"),
    ("oublier", "Oublie une note du projet"),
    ("chercher_methode", "Cherche une méthode"),
    ("lire_methode", "Lit une méthode"),
    ("ecrire_methode", "Écrit une méthode"),
    ("retirer_methode", "Retire une méthode"),
    ("lister_flux", "Regarde les flux de travail"),
    ("lire_flux", "Lit un flux de travail"),
    ("lancer_flux", LANCE_UN_FLUX),
    ("etat_execution", "Regarde où en est un flux"),
    ("arreter_execution", "Arrête un flux"),
    ("creer_flux", "Crée un flux de travail"),
    ("modifier_flux", "Modifie un flux de travail"),
    ("lister_options", "Regarde les options du projet"),
    ("appliquer_option", "Propose une option pour le projet"),
    ("creer_sous_agent", "Crée un sous-agent"),
    ("tuer_sous_agent", "Arrête un sous-agent"),
];

/// Les outils qui agissent hors du projet Binome (ils lancent ou arrêtent des
/// programmes, envoient un formulaire à un site) : la demande du harness reste.
const AVEC_DEMANDE: [&str; 6] = [
    "lancer_recette",
    "arreter_recette",
    "agir_page",
    "deployer",
    "remettre_donnees",
    // Un serveur de langage est un programme, parfois celui du projet.
    "diagnostics",
];

/// Un geste dans la page du navigateur : sans demande si le site est sur le PC
/// (une application qu'on essaie), voir `docs/navigateur.md`.
pub(crate) fn geste_de_page(outil: &str) -> bool {
    outil == "mcp__binome__agir_page"
}

/// Le libellé de l'outil Binome que désigne `titre`, écrit comme le font les
/// harness : `mcp__binome__ecrire` (Claude Code), `binome: ecrire` (Codex),
/// `binome_ecrire` (opencode). `None` : ce n'est pas un outil de Binome.
pub(crate) fn libelle(titre: &str) -> Option<&'static str> {
    let nom = ["mcp__binome__", "binome: ", "binome_"]
        .iter()
        .find_map(|prefixe| titre.strip_prefix(prefixe))?;
    libelle_de(nom)
}

pub(crate) fn libelle_de(nom: &str) -> Option<&'static str> {
    // Un flux ouvert aux agents a son outil, `flux_<nom>`.
    if nom.starts_with("flux_") {
        return Some(LANCE_UN_FLUX);
    }
    LIBELLES.iter().find(|(n, _)| *n == nom).map(|(_, l)| *l)
}

/// L'outil, nommé à part par le harness, est-il un outil de Binome qui n'a
/// pas besoin de la demande du harness ? Un flux n'en a pas besoin : l'humain
/// l'a validé. Binome a ses propres approbations
/// (`docs/securite.md`) et ses effets s'annulent dans le projet.
pub(crate) fn sans_demande(outil: &str) -> bool {
    outil
        .strip_prefix("mcp__binome__")
        .is_some_and(|nom| libelle_de(nom).is_some() && !AVEC_DEMANDE.contains(&nom))
}

/// Les noms de tous les outils.
#[cfg(test)]
pub(crate) fn noms() -> Vec<&'static str> {
    LIBELLES.iter().map(|(nom, _)| *nom).collect()
}

/// Les outils de conversation : écrire, canaux, lecture, agents.
fn channel_tools() -> Vec<Value> {
    let tools = json!([
        {
            "name": "ecrire",
            "description": "Publie un message dans le fil commun (« fil ») ou dans un canal privé dont tu es membre. Dans un canal privé, tous ses membres le reçoivent ; dans le fil, écris @Nom pour réveiller quelqu'un.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "canal": { "type": "string", "description": "« fil », ou le nom ou l'id d'un canal dont tu es membre." },
                    "texte": { "type": "string", "description": "Le message à publier." }
                },
                "required": ["canal", "texte"]
            }
        },
        {
            "name": "ouvrir_canal",
            "description": "Ouvre un canal privé avec d'autres agents (toi compris) et y publie un premier message. Si un canal avec exactement ces membres existe déjà, il est réutilisé. Renvoie le nom du canal.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agents": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Les noms des agents à inviter." },
                    "texte": { "type": "string", "description": "Le premier message du canal." },
                    "nom": { "type": "string", "description": "Le nom du canal (par défaut, les noms des membres)." }
                },
                "required": ["agents", "texte"]
            }
        },
        {
            "name": "lire_canal",
            "description": "Lit les derniers messages du fil ou d'un canal dont tu es membre, une ligne « [heure] auteur : texte » chacun.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "canal": { "type": "string", "description": "« fil », ou le nom ou l'id d'un canal dont tu es membre." },
                    "nombre": { "type": "integer", "minimum": 1, "maximum": READ_MAX, "default": READ_DEFAULT, "description": "Nombre de messages à lire." }
                },
                "required": ["canal"]
            }
        },
        {
            "name": "relire_dictee",
            "description": "Rend la transcription exacte d'un message que l'humain a dit à voix haute et qu'un petit modèle a condensé. À utiliser si le texte condensé est ambigu.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "message": { "type": "string", "description": "L'id donné avec le message ; absent : le dernier message dicté." }
                }
            }
        },
        {
            "name": "lister_canaux",
            "description": "Liste le fil et les canaux privés dont tu es membre, avec leurs membres.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "lister_agents",
            "description": "Liste les agents du projet : nom, harness et modèle ; « (toi) » marque ton entrée ; « au travail » ou « libre » dit qui peut aider ; « dupliquable » ou « sous-agent de … » précise le rôle.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "lister_dossiers",
            "description": "Donne ton dossier de travail et les dossiers du PC que l'humain partage avec toi : nom, emplacement, droit (lecture seule, ou lecture et écriture), et pourquoi un dossier est indisponible.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ]);
    tools.as_array().cloned().unwrap_or_default()
}

/// Les outils du canevas du projet.
fn canvas_tools() -> Vec<Value> {
    let canvas = json!({ "type": "string", "description": "Le canevas : son id ou son nom ; « root » ou « principal » pour le canevas principal (par défaut)." });
    vec![
        json!({
            "name": "lister_canevas",
            "description": "Liste l'arbre des canevas du projet (le canevas principal et ses sous-canevas) avec leur id et leur nombre d'éléments.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "lire_canevas",
            "description": "Lit un canevas : une ligne par élément (note, carte, portail ou cadre) avec son id, sa position en pixels, sa taille, le cadre où il est et son texte.",
            "inputSchema": { "type": "object", "properties": { "canevas": canvas } }
        }),
        json!({
            "name": "ajouter_note",
            "description": "Ajoute une note sur un canevas (220×140 pixels par défaut). Sans x ni y, elle prend la première place libre. L'humain voit la note apparaître en direct.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "texte": { "type": "string", "description": "Le texte de la note." },
                    "canevas": canvas,
                    "x": { "type": "number", "description": "Position horizontale en pixels (vers la droite)." },
                    "y": { "type": "number", "description": "Position verticale en pixels (vers le bas)." },
                    "largeur": { "type": "number", "minimum": 20, "description": "Largeur en pixels (220 par défaut)." },
                    "hauteur": { "type": "number", "minimum": 20, "description": "Hauteur en pixels (140 par défaut)." }
                },
                "required": ["texte"]
            }
        }),
        json!({
            "name": "modifier_element",
            "description": "Modifie un élément : remplace son texte (le titre pour un portail ou un cadre), le déplace ou le redimensionne. Un cadre emporte son contenu ; un élément posé dans un cadre y entre. Donne au moins un champ en plus de l'id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "L'id de l'élément (voir lire_canevas)." },
                    "texte": { "type": "string", "description": "Le nouveau texte, qui remplace l'ancien." },
                    "x": { "type": "number", "description": "Nouvelle position horizontale en pixels." },
                    "y": { "type": "number", "description": "Nouvelle position verticale en pixels." },
                    "largeur": { "type": "number", "minimum": 20, "description": "Nouvelle largeur en pixels." },
                    "hauteur": { "type": "number", "minimum": 20, "description": "Nouvelle hauteur en pixels." }
                },
                "required": ["id"]
            }
        }),
        json!({
            "name": "supprimer_element",
            "description": "Supprime une note ou un portail (supprimer un portail ne supprime pas son sous-canevas).",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string", "description": "L'id de l'élément (voir lire_canevas)." } },
                "required": ["id"]
            }
        }),
        json!({
            "name": "creer_sous_canevas",
            "description": "Crée un sous-canevas et le portail qui y mène, sur un canevas (le principal par défaut). Sans x ni y, le portail prend la première place libre.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nom": { "type": "string", "description": "Le nom du sous-canevas." },
                    "parent": canvas,
                    "x": { "type": "number", "description": "Position horizontale du portail en pixels." },
                    "y": { "type": "number", "description": "Position verticale du portail en pixels." }
                },
                "required": ["nom"]
            }
        }),
    ]
}

/// Les outils des observations (voir `docs/notifier.md`).
fn observation_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "observer_element",
            "description": "Observe un élément (id), un canevas (canevas) ou un sujet du bus des cartes (sujet) : quand l'humain a fini de le modifier, ou quand le sujet a été publié (après « delai » secondes de calme), tu reçois un message avec les changements ou les événements (action « notifier »), ou Binome crée un sous-agent copie de « base » avec pour mission la consigne et ce qui s'est passé (action « sous_agent »). Observer à nouveau la même chose met l'observation à jour. L'humain voit l'observation et peut la retirer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "L'id de l'élément à observer (voir lire_canevas)." },
                    "canevas": { "type": "string", "description": "Ou le canevas à observer : son id ou son nom ; tous ses éléments comptent." },
                    "sujet": { "type": "string", "description": "Ou un sujet du bus des cartes (voir lister_sujets) : chaque publication compte." },
                    "action": { "type": "string", "enum": ["notifier", "sous_agent"], "description": "notifier : un message pour toi ; sous_agent : un sous-agent copie de base." },
                    "consigne": { "type": "string", "description": "Ce qu'il faut faire des changements (jointe au message ou à la mission)." },
                    "base": { "type": "string", "description": "Avec sous_agent : le nom d'un agent dupliquable (voir lister_agents)." },
                    "delai": { "type": "number", "minimum": 0.1, "maximum": 3600, "description": "Secondes de calme avant le déclenchement (par défaut le réglage, 1 seconde)." }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "ne_plus_observer",
            "description": "Retire une de tes observations : son id, ou l'id de l'élément ou du canevas que tu observes.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string", "description": "L'id de l'observation (voir lister_observations), ou de ce que tu observes." } },
                "required": ["id"]
            }
        }),
        json!({
            "name": "lister_observations",
            "description": "Liste les observations du projet : id, ce qui est observé, par qui, l'action, le délai et la consigne ; « (toi) » marque les tiennes.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ]
}

/// Les outils des sous-agents (agents ordinaires seulement).
fn subagent_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "creer_sous_agent",
            "description": "Crée un sous-agent : une copie d'un agent dupliquable du projet. Avec une mission, un canal privé s'ouvre entre vous deux et la mission y est publiée, ce qui le réveille. Le nombre de sous-agents vivants est limité : tue ceux qui ont fini.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "base": { "type": "string", "description": "Le nom d'un agent dupliquable (voir lister_agents)." },
                    "nom": { "type": "string", "description": "Le nom du sous-agent (par défaut « {base} 2 », « {base} 3 »…)." },
                    "role": { "type": "string", "description": "Le rôle à lui donner (voir lister_agents), avec sa consigne, ses droits et le modèle conseillé. Par défaut, celui de l'agent copié." },
                    "mission": { "type": "string", "description": "Ce que le sous-agent doit faire ; elle lui arrive dans un canal privé avec toi." },
                    "copie": { "type": "boolean", "description": "Le faire travailler dans sa propre copie des fichiers, rendue d'un bloc une fois acceptée : utile quand plusieurs écrivent en même temps. Par défaut, comme l'agent copié." }
                },
                "required": ["base"]
            }
        }),
        json!({
            "name": "tuer_sous_agent",
            "description": "Tue un sous-agent : son travail en cours est interrompu et il quitte le projet. Ses canaux et ses messages restent.",
            "inputSchema": {
                "type": "object",
                "properties": { "nom": { "type": "string", "description": "Le nom (ou l'id) du sous-agent." } },
                "required": ["nom"]
            }
        }),
    ]
}

/// `tools/call` : le résultat de l'outil, ou une erreur de protocole si
/// l'outil n'existe pas.
async fn call_tool(
    s: &AppState,
    room: &Room,
    agent_id: &str,
    params: &Value,
) -> Result<Value, String> {
    let chat = room.chat();
    let name = params["name"]
        .as_str()
        .ok_or("Requête invalide : pas de nom d'outil.")?;
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty);
    let mut image = None;
    let retire = chat.outil_retire(agent_id, name);
    let outcome = match name {
        _ if retire.is_some() => Err(retire.unwrap_or_default()),
        // Un projet archivé est en lecture seule pour les agents.
        write if WRITE_TOOLS.contains(&write) && chat.is_archived() => {
            Err(ARCHIVED_TOOL_TEXT.to_string())
        }
        ecrit if !roles::permis(ecrit) && chat.lecture_seule(agent_id) => {
            Err(roles::LECTURE_SEULE.to_string())
        }
        projet if HORS_COPIE.contains(&projet) && chat.en_copie(agent_id) => {
            Err(HORS_COPIE_TEXTE.to_string())
        }
        "supprimer_element" => canvas::delete(room, agent_id, args).await,
        "commiter" => depot::commiter(room, agent_id, args).await,
        "pousser" => depot::pousser(room, agent_id, &crate::depot::REGLE, depot::PATIENCE).await,
        "recuperer" => depot::recuperer(room, agent_id, &crate::depot::REGLE).await,
        "ecrire" => text_arg(args, "canal").and_then(|canal| {
            let texte = text_arg(args, "texte")?;
            chat.tool_write(agent_id, canal, texte)
        }),
        "ouvrir_canal" => open_channel(chat, agent_id, args),
        "lire_canal" => text_arg(args, "canal").and_then(|canal| {
            let count = count_arg(args)?;
            chat.tool_read(agent_id, canal, count)
        }),
        "relire_dictee" => {
            opt_text_arg(args, "message").and_then(|id| chat.tool_dictee(agent_id, id))
        }
        "lister_canaux" => chat.tool_channels(agent_id),
        "lister_agents" => chat.tool_agents(agent_id),
        "lister_dossiers" => chat.tool_folders(agent_id),
        "backend_carte" => crate::cartes::outils::backend(room, agent_id, args).await,
        "appeler_carte" => crate::bus::appeler_carte(room, agent_id, args).await,
        "creer_sous_agent" => spawn_subagent(chat, agent_id, args),
        "tuer_sous_agent" => text_arg(args, "nom").and_then(|nom| chat.tool_kill(agent_id, nom)),
        other => match canvas::call(room, agent_id, other, args)
            .or_else(|| crate::cadres::call(room, agent_id, other, args))
            .or_else(|| crate::cartes::outils::call(room, agent_id, other, args))
            .or_else(|| crate::cartes::montrer::call(room, agent_id, other, args))
            .or_else(|| crate::cartes::annotations::call(room, agent_id, other, args))
            .or_else(|| crate::cartes::file::call(room, agent_id, other, args))
            .or_else(|| crate::croquis::call(room, agent_id, other, args))
            .or_else(|| crate::modeles::call(room, agent_id, other, args))
            .or_else(|| crate::bus::call(room, agent_id, other, args))
            .or_else(|| observations::call(room, agent_id, other, args))
        {
            Some(outcome) => outcome,
            None => {
                let trouve = crate::connaissances::outils::call(room, agent_id, other, args);
                let mut rendu = trouve.await.map(|r| r.map(Into::into));
                if rendu.is_none() {
                    let documents =
                        crate::cartes::pieces::outils::call(room, agent_id, other, args);
                    rendu = documents.await.map(|r| r.map(Into::into));
                }
                if rendu.is_none() {
                    let methode = crate::methodes::outils::call(room, agent_id, other, args);
                    rendu = methode.await.map(|r| r.map(Into::into));
                }
                if rendu.is_none() {
                    rendu = recettes::call(s, room, agent_id, other, args).await;
                }
                if rendu.is_none() {
                    let flux = crate::flux::outils::call(room, agent_id, other, args);
                    rendu = flux.await.map(|r| r.map(Into::into));
                }
                if rendu.is_none() {
                    let options = crate::projets::call(room, agent_id, other, args);
                    rendu = options.await.map(|r| r.map(Into::into));
                }
                if rendu.is_none() {
                    rendu = navigateur::call(s, room, agent_id, other, args).await;
                }
                if rendu.is_none() {
                    rendu = crate::hublot::outils::call(room, agent_id, other, args).await;
                }
                if rendu.is_none() {
                    rendu = crate::retouche::outils::call(s, room, agent_id, other, args).await;
                }
                if rendu.is_none() {
                    let copie = chat.outil_copie(agent_id, other, args).await;
                    rendu = copie.map(|r| r.map(Into::into));
                }
                if rendu.is_none() {
                    let nom = chat.agent_name(agent_id);
                    let agent = (agent_id, nom.as_str());
                    let code = crate::code::outils::call(chat.code(), agent, other, args);
                    rendu = code.await.map(|r| r.map(Into::into));
                }
                if rendu.is_none() {
                    let lus = crate::langages::outils::call(room, other, args);
                    rendu = lus.await.map(|r| r.map(Into::into));
                }
                match rendu {
                    Some(Ok(rendu)) => {
                        image = rendu.png;
                        Ok(rendu.texte)
                    }
                    Some(Err(e)) => Err(e),
                    None => return Err(format!("Outil inconnu : {other}")),
                }
            }
        },
    };
    let (text, is_error) = match outcome {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    };
    chat.audit(
        agent_id,
        binome_store::AuditKind::Tool,
        name,
        &short(&args.to_string(), 500),
        &if is_error {
            format!("erreur : {}", short(&text, 200))
        } else {
            "ok".to_string()
        },
    );
    let mut content = vec![json!({ "type": "text", "text": text })];
    if !is_error && let Some(suite) = crate::methodes::apres_outil(room, agent_id, name).await {
        content.push(json!({ "type": "text", "text": suite }));
    }
    if let Some(donnees) = image {
        content.push(json!({ "type": "image", "data": donnees, "mimeType": "image/png" }));
    }
    Ok(json!({ "content": content, "isError": is_error }))
}

/// Le début d'un texte, au plus `max` caractères (`…` s'il est coupé).
pub(crate) fn short(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

fn spawn_subagent(chat: &Chat, agent_id: &str, args: &Value) -> Result<String, String> {
    let base = text_arg(args, "base")?;
    let name = opt_text_arg(args, "nom")?;
    let role = opt_text_arg(args, "role")?;
    let mission = opt_text_arg(args, "mission")?;
    let copie = match &args["copie"] {
        Value::Null => None,
        Value::Bool(b) => Some(*b),
        _ => return Err("Argument « copie » invalide : true ou false est attendu.".into()),
    };
    chat.tool_spawn(
        agent_id,
        base,
        SousAgent {
            name,
            role,
            mission,
            copie,
        },
    )
}

fn open_channel(chat: &Chat, agent_id: &str, args: &Value) -> Result<String, String> {
    let texte = text_arg(args, "texte")?;
    let names: Vec<String> = args["agents"]
        .as_array()
        .ok_or("Argument « agents » manquant ou invalide (liste de noms attendue).")?
        .iter()
        .map(|n| n.as_str().map(String::from))
        .collect::<Option<_>>()
        .ok_or("Argument « agents » invalide : des noms (texte) sont attendus.")?;
    let name = args["nom"].as_str();
    chat.tool_open(agent_id, &names, texte, name)
}

pub(crate) fn text_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key]
        .as_str()
        .ok_or_else(|| format!("Argument « {key} » manquant ou invalide (texte attendu)."))
}

/// Un argument texte facultatif : absent ou nul → `None`.
pub(crate) fn opt_text_arg<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("Argument « {key} » invalide (texte attendu).")),
    }
}

/// Un argument numérique facultatif (entier ou décimal) : absent ou nul → `None`.
pub(crate) fn num_arg(args: &Value, key: &str) -> Result<Option<f64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_f64()),
        Some(_) => Err(format!("Argument « {key} » invalide (nombre attendu).")),
    }
}

/// `nombre` : un entier, 20 par défaut.
fn count_arg(args: &Value) -> Result<usize, String> {
    match args.get("nombre") {
        None | Some(Value::Null) => Ok(READ_DEFAULT),
        Some(n) => n
            .as_u64()
            .map(|n| n as usize)
            .ok_or_else(|| "Argument « nombre » invalide (entier attendu).".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_can_be_launched_before_the_program_and_the_port_are_known() {
        let mcp = McpLauncher::new("jeton");
        assert_eq!(mcp.command(), None);
        assert_eq!(mcp.server("p1", "a1", false), None);
        mcp.set_port(4242);
        assert_eq!(mcp.server("p1", "a1", false), None, "pas de programme");
        let mcp = McpLauncher::new("jeton");
        mcp.set_command("/usr/bin/binome".into());
        assert_eq!(mcp.command(), Some(PathBuf::from("/usr/bin/binome")));
        assert_eq!(mcp.server("p1", "a1", false), None, "pas de port");
    }

    #[test]
    fn the_server_is_described_for_session_new() {
        let mcp = McpLauncher::new("jeton");
        mcp.set_command("/usr/bin/binome".into());
        mcp.set_port(4242);
        assert_eq!(
            mcp.server("proj-1", "a1", false),
            Some(json!({
                "name": "binome",
                "command": "/usr/bin/binome",
                "args": [
                    "mcp", "--url", "http://127.0.0.1:4242/api/projects/proj-1/mcp?agent=a1",
                    "--token", mcp.jeton("proj-1", "a1")
                ],
                "env": []
            }))
        );
        // Le port change d'un lancement à l'autre : on prend le dernier.
        mcp.set_port(7070);
        assert!(
            mcp.server("p", "a", false).unwrap()["args"][2]
                .as_str()
                .unwrap()
                .starts_with("http://127.0.0.1:7070/")
        );
    }

    #[test]
    fn each_agent_has_a_token_of_its_own() {
        let mcp = McpLauncher::new("secret");
        let jeton = mcp.jeton("p1", "a1");
        assert_eq!(jeton.len(), 64);
        assert!(!jeton.contains("secret"));
        assert_eq!(jeton, mcp.jeton("p1", "a1"));
        for (p, a) in [("p1", "a2"), ("p2", "a1"), ("p1a", "1")] {
            assert_ne!(jeton, mcp.jeton(p, a));
        }
        assert_ne!(jeton, McpLauncher::new("autre").jeton("p1", "a1"));
    }

    #[test]
    fn in_a_container_the_server_is_the_node_bridge_of_the_image() {
        let mcp = McpLauncher::new("jeton");
        assert_eq!(mcp.server("p1", "a1", true), None, "pas de port");
        mcp.set_port(4242);
        // Le programme du PC n'est pas utilisé : le pont est dans l'image.
        assert_eq!(mcp.command(), None);
        assert_eq!(
            mcp.server("proj-1", "a b", true),
            Some(json!({
                "name": "binome",
                "command": "binome-mcp",
                "args": ["http://127.0.0.1:4242/api/projects/proj-1/mcp?agent=a%20b", mcp.jeton("proj-1", "a b")],
                "env": []
            }))
        );
        mcp.set_command("/usr/bin/binome".into());
        assert_eq!(mcp.server("p", "a", true).unwrap()["command"], "binome-mcp");
    }

    #[test]
    fn identifiers_are_percent_encoded_in_the_address() {
        assert_eq!(percent_encode("abc-DEF_123.~"), "abc-DEF_123.~");
        assert_eq!(percent_encode("a b&c=d"), "a%20b%26c%3Dd");
        assert_eq!(percent_encode("é"), "%C3%A9");
        assert_eq!(
            endpoint(80, "p", "mcp", "agent 1"),
            "http://127.0.0.1:80/api/projects/p/mcp?agent=agent%201"
        );
    }

    #[test]
    fn initialize_answers_with_the_requested_version_or_the_default() {
        let asked = initialize(&json!({ "protocolVersion": "2024-11-05" }));
        assert_eq!(asked["protocolVersion"], "2024-11-05");
        assert_eq!(asked["capabilities"], json!({ "tools": {} }));
        assert_eq!(asked["serverInfo"]["name"], "binome");
        assert_eq!(asked["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(initialize(&json!({}))["protocolVersion"], "2025-06-18");
        assert_eq!(initialize(&Value::Null)["protocolVersion"], "2025-06-18");
        assert_eq!(
            initialize(&json!({ "protocolVersion": 3 }))["protocolVersion"],
            "2025-06-18"
        );
    }

    #[test]
    fn the_channel_tools_have_french_descriptions_and_object_schemas() {
        let tools = tool_list(false);
        let names: Vec<_> = tools
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names[..7],
            [
                "ecrire",
                "ouvrir_canal",
                "lire_canal",
                "relire_dictee",
                "lister_canaux",
                "lister_agents",
                "lister_dossiers"
            ]
        );
        assert_eq!(tools[6]["inputSchema"]["properties"], json!({}));
        for tool in tools.as_array().unwrap() {
            assert!(!tool["description"].as_str().unwrap().is_empty());
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
        assert_eq!(
            tools[0]["inputSchema"]["required"],
            json!(["canal", "texte"])
        );
        assert_eq!(
            tools[1]["inputSchema"]["required"],
            json!(["agents", "texte"])
        );
        assert_eq!(tools[2]["inputSchema"]["required"], json!(["canal"]));
        assert_eq!(
            tools[2]["inputSchema"]["properties"]["nombre"]["maximum"],
            100
        );
        assert_eq!(
            tools[2]["inputSchema"]["properties"]["nombre"]["default"],
            20
        );
    }

    #[test]
    fn the_subagent_tools_are_listed_for_ordinary_agents_only() {
        let names = |ordinary| -> Vec<String> {
            tool_list(ordinary)
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(names(false).len(), 92);
        assert_eq!(names(true).len(), 94);
        assert_eq!(names(true)[..92], names(false)[..]);
        assert_eq!(names(true)[92..], ["creer_sous_agent", "tuer_sous_agent"]);
        assert_eq!(
            names(false)[16..23],
            [
                "creer_carte",
                "modifier_carte",
                "lire_carte",
                "erreurs_carte",
                "historique_carte",
                "revenir_carte",
                "backend_carte"
            ]
        );
        assert_eq!(names(false)[23], "finir_tache");
        assert_eq!(
            names(false)[24..27],
            ["lister_modeles", "lire_modele", "enregistrer_modele"]
        );
        assert_eq!(
            names(false)[27..32],
            [
                "guide_echanges",
                "publier_evenement",
                "lire_evenements",
                "lister_sujets",
                "appeler_carte"
            ]
        );
        assert_eq!(
            names(false)[35..],
            [
                "lister_recettes",
                "lancer_recette",
                "lire_journal",
                "arreter_recette",
                "capturer_apercu",
                "demander_avis",
                "tester_version",
                "noter_bug",
                "essayer_carte",
                "ouvrir_page",
                "lire_page",
                "agir_page",
                "voir_page",
                "fermer_navigateur",
                "voir_bureau",
                "agir_bureau",
                "lancer_bureau",
                "fichiers_modifies_par_humain",
                "propositions",
                "repondre_proposition",
                "reserver_fichier",
                "liberer_fichier",
                "diagnostics",
                "montrer_fichier",
                "annotations",
                "repondre_annotation",
                "lire_document",
                "deposer_document",
                "dessiner_croquis",
                "creer_image",
                "retoucher_image",
                "retoucher_par_modele",
                "suivre_image",
                "chercher",
                "lire_source",
                "retenir",
                "oublier",
                "chercher_methode",
                "lire_methode",
                "ecrire_methode",
                "retirer_methode",
                "commiter",
                "pousser",
                "recuperer",
                "lister_flux",
                "lire_flux",
                "lancer_flux",
                "etat_execution",
                "arreter_execution",
                "creer_flux",
                "modifier_flux",
                "lister_options",
                "appliquer_option",
                "deployer",
                "remettre_donnees"
            ]
        );
        assert_eq!(
            names(false)[13..16],
            ["creer_cadre", "modifier_cadre", "ranger"]
        );
        assert_eq!(
            names(false)[32..35],
            [
                "observer_element",
                "ne_plus_observer",
                "lister_observations"
            ]
        );
        assert_eq!(
            names(false)[7..10],
            ["lister_canevas", "lire_canevas", "ajouter_note"]
        );
    }

    #[test]
    fn every_tool_says_in_plain_words_what_it_does() {
        let copies = crate::chat::copies::tool_list();
        let mut listed: Vec<String> = tool_list(true)
            .as_array()
            .unwrap()
            .iter()
            .chain(&copies)
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        let mut named: Vec<&str> = LIBELLES.iter().map(|(n, _)| *n).collect();
        listed.sort();
        named.sort();
        assert_eq!(named, listed);
        for titre in [
            "mcp__binome__lire_canevas",
            "binome: lire_canevas",
            "binome_lire_canevas",
        ] {
            assert_eq!(libelle(titre), Some("Lit le canevas"), "{titre}");
        }
        // Un flux ouvert aux agents a son propre outil.
        assert_eq!(libelle("mcp__binome__flux_relire"), Some(LANCE_UN_FLUX));
        assert!(sans_demande("mcp__binome__flux_relire"));
        for titre in [
            "lire_canevas",
            "mcp__autre__lire_canevas",
            "mcp__binome__inconnu",
            "Read a.rs",
        ] {
            assert_eq!(libelle(titre), None, "{titre}");
        }
    }

    #[test]
    fn the_harness_need_not_ask_for_the_tools_binome_already_controls() {
        for outil in [
            "ecrire",
            "ajouter_note",
            "supprimer_element",
            "creer_sous_agent",
            "ouvrir_page",
            "lire_page",
            "commiter",
            "pousser",
            "recuperer",
            "montrer_fichier",
            "repondre_annotation",
            "dessiner_croquis",
        ] {
            assert!(sans_demande(&format!("mcp__binome__{outil}")), "{outil}");
        }
        for outil in [
            "mcp__binome__lancer_recette",
            "mcp__binome__arreter_recette",
            "mcp__binome__agir_page",
            "mcp__binome__inconnu",
            "mcp__autre__ecrire",
            "mcp__binome__ecrire; rm -rf /",
            "ecrire",
            "Bash",
        ] {
            assert!(!sans_demande(outil), "{outil}");
        }
        // Sur une page du PC, seul le geste dans la page se passe de demande.
        assert!(geste_de_page("mcp__binome__agir_page"));
        for outil in [
            "mcp__binome__lancer_recette",
            "mcp__autre__agir_page",
            "Bash",
        ] {
            assert!(!geste_de_page(outil), "{outil}");
        }
    }

    #[test]
    fn arguments_are_checked() {
        assert_eq!(text_arg(&json!({ "canal": "fil" }), "canal"), Ok("fil"));
        assert!(text_arg(&json!({ "canal": 3 }), "canal").is_err());
        assert!(text_arg(&json!({}), "canal").unwrap_err().contains("canal"));
        assert_eq!(count_arg(&json!({})), Ok(20));
        assert_eq!(count_arg(&json!({ "nombre": null })), Ok(20));
        assert_eq!(count_arg(&json!({ "nombre": 5 })), Ok(5));
        assert!(count_arg(&json!({ "nombre": "cinq" })).is_err());
        assert!(count_arg(&json!({ "nombre": -1 })).is_err());
        assert!(count_arg(&json!({ "nombre": 1.5 })).is_err());
    }

    #[test]
    fn optional_arguments_may_be_absent_or_null() {
        let args = json!({ "t": "texte", "n": 2.5, "i": 3, "nul": null, "mauvais": [1] });
        assert_eq!(opt_text_arg(&args, "t"), Ok(Some("texte")));
        assert_eq!(opt_text_arg(&args, "absent"), Ok(None));
        assert_eq!(opt_text_arg(&args, "nul"), Ok(None));
        assert_eq!(
            opt_text_arg(&args, "n").unwrap_err(),
            "Argument « n » invalide (texte attendu)."
        );
        assert_eq!(num_arg(&args, "n"), Ok(Some(2.5)));
        assert_eq!(num_arg(&args, "i"), Ok(Some(3.0)));
        assert_eq!(num_arg(&args, "absent"), Ok(None));
        assert_eq!(num_arg(&args, "nul"), Ok(None));
        assert_eq!(
            num_arg(&args, "t").unwrap_err(),
            "Argument « t » invalide (nombre attendu)."
        );
        assert!(num_arg(&args, "mauvais").is_err());
    }

    #[test]
    fn errors_are_json_rpc_errors() {
        assert_eq!(
            failure(json!(7), -32601, "non"),
            json!({ "jsonrpc": "2.0", "id": 7, "error": { "code": -32601, "message": "non" } })
        );
        assert_eq!(
            success(json!("x"), json!({})),
            json!({ "jsonrpc": "2.0", "id": "x", "result": {} })
        );
    }
}
