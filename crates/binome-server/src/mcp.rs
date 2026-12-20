//! Le serveur MCP de Binome : les outils que le moteur met à la disposition
//! des agents (écrire, ouvrir un canal, lire, lister), parlés en JSON-RPC.
//!
//! Le moteur répond sur `POST /api/projects/{id}/mcp?agent={agentId}` ; un
//! harness ne sait lancer que des serveurs MCP « stdio », d'où le pont
//! (`binome mcp`, voir [`crate::bridge`]) qui relaie chaque ligne vers cette
//! route. Les règles sont décrites dans `docs/conversation.md`.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU16, Ordering};

use serde_json::{Value, json};

use crate::chat::Chat;
use crate::chat::tools::{READ_DEFAULT, READ_MAX};

/// Version du protocole MCP annoncée quand le client n'en demande pas.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// Comment lancer le serveur MCP d'un agent : le programme (le moteur lui-même,
/// fixé au démarrage) et le port d'écoute réel (connu une fois le port ouvert).
pub struct McpLauncher {
    command: Mutex<Option<PathBuf>>,
    port: AtomicU16,
    token: String,
}

impl McpLauncher {
    pub fn new(token: &str) -> Self {
        Self {
            command: Mutex::new(None),
            port: AtomicU16::new(0),
            token: token.to_string(),
        }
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

    /// La description ACP (`mcpServers` de `session/new`) du serveur MCP de
    /// `agent` dans `project`. `None` tant que le programme ou le port sont
    /// inconnus : l'agent n'a alors pas d'outils. Dans un conteneur
    /// (`container`), le pont est le script Node `binome-mcp` de l'image, qui ne
    /// demande que le port.
    pub fn server(&self, project: &str, agent: &str, container: bool) -> Option<Value> {
        let port = self.port.load(Ordering::SeqCst);
        if port == 0 {
            return None;
        }
        let url = endpoint(port, project, agent);
        if container {
            return Some(json!({
                "name": "binome",
                "command": "binome-mcp",
                "args": [url, self.token],
                "env": []
            }));
        }
        let command = self.command()?;
        Some(json!({
            "name": "binome",
            "command": command.to_string_lossy(),
            "args": ["mcp", "--url", url, "--token", self.token],
            "env": []
        }))
    }
}

/// L'adresse du serveur MCP d'un agent.
fn endpoint(port: u16, project: &str, agent: &str) -> String {
    format!(
        "http://127.0.0.1:{port}/api/projects/{}/mcp?agent={}",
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

/// Traite un message JSON-RPC venu de l'agent `agent_id`. `None` : rien à
/// répondre (notification).
pub fn handle(chat: &Chat, agent_id: &str, message: &Value) -> Option<Value> {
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
        "tools/list" => success(id, json!({ "tools": tool_list() })),
        "tools/call" => match call_tool(chat, agent_id, params) {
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

/// Les outils, avec le schéma JSON de leurs arguments.
fn tool_list() -> Value {
    json!([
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
            "name": "lister_canaux",
            "description": "Liste le fil et les canaux privés dont tu es membre, avec leurs membres.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "lister_agents",
            "description": "Liste les agents du projet : nom, harness et modèle ; « (toi) » marque ton entrée.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

/// `tools/call` : le résultat de l'outil, ou une erreur de protocole si
/// l'outil n'existe pas.
fn call_tool(chat: &Chat, agent_id: &str, params: &Value) -> Result<Value, String> {
    let name = params["name"]
        .as_str()
        .ok_or("Requête invalide : pas de nom d'outil.")?;
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty);
    let outcome = match name {
        "ecrire" => text_arg(args, "canal").and_then(|canal| {
            let texte = text_arg(args, "texte")?;
            chat.tool_write(agent_id, canal, texte)
        }),
        "ouvrir_canal" => open_channel(chat, agent_id, args),
        "lire_canal" => text_arg(args, "canal").and_then(|canal| {
            let count = count_arg(args)?;
            chat.tool_read(agent_id, canal, count)
        }),
        "lister_canaux" => chat.tool_channels(agent_id),
        "lister_agents" => chat.tool_agents(agent_id),
        other => return Err(format!("Outil inconnu : {other}")),
    };
    let (text, is_error) = match outcome {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    };
    Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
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

fn text_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key]
        .as_str()
        .ok_or_else(|| format!("Argument « {key} » manquant ou invalide (texte attendu)."))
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
                    "--token", "jeton"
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
                "args": ["http://127.0.0.1:4242/api/projects/proj-1/mcp?agent=a%20b", "jeton"],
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
            endpoint(80, "p", "agent 1"),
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
    fn the_five_tools_have_french_descriptions_and_object_schemas() {
        let tools = tool_list();
        let names: Vec<_> = tools
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "ecrire",
                "ouvrir_canal",
                "lire_canal",
                "lister_canaux",
                "lister_agents"
            ]
        );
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
