//! La conversation avec les agents, de bout en bout : le vrai serveur, de
//! vrais clients WebSocket, et le faux harness `binome-faux-harness` qui se
//! fait passer pour opencode (jamais un vrai harness).

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use binome_agents::{Agents, LocalServerSpec, Search};
use binome_server::AppState;
use binome_store::{ContainerPref, Settings, Store};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

#[path = "chat/maitre.rs"]
mod maitre;
#[path = "chat/plugins.rs"]
mod plugins;
#[path = "chat/resume.rs"]
mod resume;
#[path = "chat/roles.rs"]
mod roles;
#[path = "chat/securite.rs"]
mod securite;
#[path = "chat/sonner.rs"]
mod sonner;

#[path = "chat/reseau.rs"]
mod reseau;

#[path = "chat/code.rs"]
mod code;
#[path = "chat/coffre.rs"]
mod coffre;
#[path = "chat/connaissances.rs"]
mod connaissances;
#[path = "chat/connexion.rs"]
mod connexion;
#[path = "chat/copies.rs"]
mod copies;
#[path = "chat/github.rs"]
mod github;

#[path = "chat/acces.rs"]
mod acces;
#[path = "chat/apprentissage.rs"]
mod apprentissage;
#[path = "chat/backend.rs"]
mod backend;
#[path = "chat/backend_operations.rs"]
mod backend_operations;
#[path = "chat/barriere.rs"]
mod barriere;
#[path = "chat/bus.rs"]
mod bus;
#[path = "chat/cadres.rs"]
mod cadres;
#[path = "chat/cartes.rs"]
mod cartes;
#[path = "chat/contexte.rs"]
mod contexte;
#[path = "chat/couts.rs"]
mod couts;
#[path = "chat/croquis.rs"]
mod croquis;
#[path = "chat/depot.rs"]
mod depot;
#[path = "chat/diagnostic.rs"]
mod diagnostic;
#[path = "chat/documents.rs"]
mod documents;
#[path = "chat/entretien.rs"]
mod entretien;
#[path = "chat/epreuves.rs"]
mod epreuves;
#[path = "chat/essai.rs"]
mod essai;
#[path = "chat/fichier.rs"]
mod fichier;
#[path = "chat/fichiers.rs"]
mod fichiers;
#[path = "chat/fil.rs"]
mod fil;
#[path = "chat/file.rs"]
mod file;
#[path = "chat/flux.rs"]
mod flux;
#[path = "chat/graphique.rs"]
mod graphique;
#[path = "chat/harness.rs"]
mod harness;
#[path = "chat/historique.rs"]
mod historique;
#[path = "chat/hublot.rs"]
mod hublot;
#[path = "chat/images.rs"]
mod images;
#[path = "chat/images_retouche.rs"]
mod images_retouche;
#[path = "chat/instantanes.rs"]
mod instantanes;
#[path = "chat/langages.rs"]
mod langages;
#[path = "chat/machines.rs"]
mod machines;
#[path = "chat/methodes.rs"]
mod methodes;
#[path = "chat/modeles.rs"]
mod modeles;
#[path = "chat/moments.rs"]
mod moments;
#[path = "chat/navigateur.rs"]
mod navigateur;
#[path = "chat/notifier.rs"]
mod notifier;
#[path = "chat/pannes.rs"]
mod pannes;
#[path = "chat/partage.rs"]
mod partage;
#[path = "chat/permissions.rs"]
mod permissions;
#[path = "chat/pieces.rs"]
mod pieces;
#[path = "chat/plusieurs.rs"]
mod plusieurs;
#[path = "chat/projets.rs"]
mod projets;
#[path = "chat/recettes.rs"]
mod recettes;
#[path = "chat/reserves.rs"]
mod reserves;
#[path = "chat/rust.rs"]
mod rust;
#[path = "chat/serveurs.rs"]
mod serveurs;
#[path = "chat/services.rs"]
mod services;
#[path = "chat/terminal.rs"]
mod terminal;
#[path = "chat/tournois.rs"]
mod tournois;
#[path = "chat/voix.rs"]
mod voix;

type Ws = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

const TOKEN: &str = "test-token";

/// Le binaire du faux harness. Cargo le construit avec ces tests : ne jamais
/// lancer `cargo build` d'ici, la compilation affamerait les autres tests.
fn faux_harness() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_binome-faux-harness-serveur"))
}

/// Le pont MCP que les harness lancent (`… mcp --url … --token …`) pour parler
/// au serveur MCP du moteur, comme le fait `binome mcp`.
fn binome_bin() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_binome-pont-test"))
}

/// Un faux « opencode » : il note son pid, ses prompts, et lance le faux harness.
fn install_harness(bin: &Path) {
    let script = format!(
        "#!/bin/sh\nd=$(dirname \"$0\")\necho $$ >> \"$d/pids\"\nexport BINOME_FAUX_LOG=\"$d/prompts-$$.log\"\nexport BINOME_FAUX_SESSION_LOG=\"$d/session-$$.log\"\nexec {} \"$@\" $(cat \"$d/flags\" 2>/dev/null)\n",
        faux_harness().display()
    );
    let path = bin.join("opencode");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

struct Env {
    host: String,
    state: AppState,
    data: tempfile::TempDir,
    bin: tempfile::TempDir,
    /// Le « dossier personnel » du PC, d'où la configuration est copiée.
    home: tempfile::TempDir,
    project: String,
}

/// Un faux moteur de conteneurs, qui se fait appeler `name` (`podman` ou
/// `docker`). Il journalise ses arguments dans `moteur.log` (`<nom> <arguments>`) ;
/// `image inspect` échoue jusqu'à la première construction ; `build` réussit
/// (après une courte pause), ou, si `build-lent` existe, note son pid dans
/// `build.pid` et ne finit pas ; `rm` est journalisé ; `ps` donne les noms des
/// conteneurs lancés (`conteneurs`) ; `run` note le nom du conteneur et lit ses options comme
/// le ferait un vrai moteur, vérifie chaque montage (`montages.log` ; un
/// dossier du PC absent fait échouer le lancement), donne au harness la socket
/// du proxy montée sur `/run/binome` (`BINOME_PROXY_SOCKET` : un vrai conteneur
/// passerait par le relais et `HTTPS_PROXY`), saute le relais `binome-relais`,
/// se place dans le dossier monté sur `/projet`,
/// ajoute le dossier du moteur au `PATH` (là où l'image aurait `binome-mcp`) et
/// lance le faux `opencode` à la place du programme du conteneur, avec les
/// arguments qui suivent. `compose` et l'écran d'une application à fenêtre
/// passent par les faux de `web/e2e/harnais`.
fn install_engine(bin: &Path, name: &str) {
    let script = r#"#!/bin/sh
d=$(dirname "$0")
echo "$(basename "$0") $*" >> "$d/moteur.log"
# Les options d'avant la commande (docs/barriere.md).
while :; do case "$1" in --cgroup-manager|--runtime|--runtime-flag) shift 2 ;; *) break ;; esac; done
case "$1" in
  images) cut -d' ' -f1 "$d/images" 2>/dev/null; exit 0 ;;
  image)
    # Une image de la liste `images` (« nom octets ») ; sinon, la seule du test.
    if [ "$2" = rm ]; then
      sed "\|^$3 |d" "$d/images" > "$d/images.reste"; mv "$d/images.reste" "$d/images"; exit 0
    fi
    [ "$3" != --format ] || { sed -n "s|^$5 ||p" "$d/images"; exit 0; }
    [ -e "$d/image" ]; exit $? ;;
  pull) [ -e "$d/pull-casse" ] || exit 0; echo "Error: image inconnue" >&2; exit 1 ;;
  build)
    if [ -e "$d/build-lent" ]; then echo $$ > "$d/build.pid"; exec sleep 30; fi
    [ -e "$d/build-casse" ] && { echo "E: paquet introuvable" >&2; exit 1; }
    sleep 0.3; touch "$d/image"; exit 0 ;;
  rm) exit 0 ;;
  exec)
    # Un programme de plus dans un conteneur lancé (docs/terminal.md).
    shift
    while [ $# -gt 0 ]; do case "$1" in -i|-t) shift ;; -w) shift 2 ;; *) break ;; esac; done
    cd "$(cat "$d/hote.$1")" || exit 125
    shift; exec "$@" ;;
  ps) [ "$4" != "{{.Image}}" ] || { cat "$d/images-prises" 2>/dev/null; exit 0; }
    [ "$2" = -a ] && { cat "$d/services" 2>/dev/null; exit 0; }
    cat "$d/conteneurs" 2>/dev/null; exit 0 ;;
  compose) shift; exec node "$d/faux-compose.mjs" "$d" "$@" ;;
  logs) echo "journal de $4"; echo "attention" >&2; exit 0 ;;
  volume)
    [ "$2" = rm ] && { rm -f "$d/volumes"; exit 0; }
    cat "$d/volumes" 2>/dev/null; exit 0 ;;
esac
[ "$1" = run ] || exit 64
shift
while [ $# -gt 0 ]; do
  case "$1" in
    --rm|-i|-t|--init|--read-only) shift ;;
    --name) nom="$2"; echo "$2" >> "$d/conteneurs"; shift 2 ;;
    --label|--network|--security-opt|--cpus|--memory|--cap-drop|--tmpfs|--device|--pids-limit) shift 2 ;;
    -v)
      echo "$2" >> "$d/montages.log"
      src="${2%%:*}"
      [ -e "$src" ] || { echo "Error: statfs $src: no such file or directory" >&2; exit 125; }
      case "$2" in
        *:/projet) host="${2%:/projet}" ;;
        *:/projet:ro) host="${2%:/projet:ro}" ;;
        *:/root) racine="${2%:/root}" ;;
        *:/run/carte:ro) carte="${2%:/run/carte:ro}" ;;
        *:/donnees) donnees="${2%:/donnees}" ;;
        *:/document:ro) document="${2%:/document:ro}" ;;
        *:/image:ro) dossier_image="${2%:/image:ro}"; dossier_sortie=$(mktemp -d) ;;
        *:/run/ecran) ecran="${2%:/run/ecran}" ;;
        *:/run/binome) sockets="${2%:/run/binome}"; export BINOME_PROXY_SOCKET="$sockets/proxy.sock" ;;
      esac
      shift 2 ;;
    -w) dedans="${2#/projet}"; shift 2 ;;
    -e) export "$2"; shift 2 ;;
    *) break ;;
  esac
done
echo "$host" > "$d/hote.$nom"
# Le back-end d'une carte (docs/back-end.md) : son vrai programme.
if [ -n "$carte" ]; then
  export BINOME_CARTE="$carte" BINOME_PROJET="$host" HOME="$racine"
  shift; cd "$donnees" || exit 65
  [ "$1" != binome-relais ] || shift
  # Un bureau Hublot (docs/hublot.md) : l'essai tient l'écran lui-même.
  if [ "$1" = hublot-demarrer ]; then echo "$carte" > "$d/bureau"; exec sleep 600; fi
  programme="$1"; shift
  exec "$programme" "${1%%/run/carte*}$carte${1#/run/carte}"
fi
# Du Rust (docs/rust.md) : le vrai script de compilation, avec un faux Cargo.
case "$*" in
  binome-recettes*" compiler "*)
    export HOME="${racine:?}" BINOME_FAUX_WASM="$d/module.wasm" PATH="$d/rust:$PATH" ;;
esac
case "$1" in
  binome-documents*)
    # Un faux LibreOffice : son PDF est le document, derrière un en-tête.
    echo "debut $(ls "$document")" >> "$d/documents.log"
    while [ -e "$d/document-lent" ]; do sleep 0.02; done
    sleep 0.05; echo fin >> "$d/documents.log"
    [ -e "$d/document-casse" ] && { echo "Error: illisible" >&2; exit 1; }
    printf '%%PDF-1.7 '; exec cat "$document"/* ;;
  binome-images*)
    # Une retouche (docs/images.md § 3) : le vrai script, sur le PC.
    [ -e "$d/script-lent" ] && { echo $$ > "$d/script.pid"; exec sleep 30; }
    ENTREE="$dossier_image/entree.png" SORTIE="$dossier_sortie/sortie.${SORTIE##*.}"
    export ENTREE SORTIE
    prog="$4"; prog="${prog%% *}"
    "$prog" "$dossier_image/script" >&2 && cat "$SORTIE"; code=$?
    rm -rf "$dossier_sortie"; exit $code ;;
  binome-recettes*)
    # Une recette : le vrai relais, avec la seule entrée vers l'application.
    shift
    cd "$host$dedans" || exit 65
    relais=
    [ "$1" != binome-relais ] || { relais=oui; shift; }
    # Le programme d'un faux Cargo (rust/cargo) dit ce qu'il fait.
    if [ "$1" = ./module ]; then grep -aq ': rend$' module && exec cat; exit 1; fi
    if [ "$1" = binome-ecran ]; then
      s="$ecran/$(basename "$2")"
      shift 2
      exec node "$d/faux-ecran.mjs" "$s" "$@"
    fi
    [ -n "$relais" ] || exec "$@"
    unset BINOME_RELAIS
    [ -z "$BINOME_ENTREES" ] || export BINOME_ENTREES="${BINOME_ENTREES%%=*}=$sockets/app.sock"
    exec node "$d/binome-relais.js" "$@" ;;
esac
shift
[ "$1" = binome-relais ] && shift
shift
cd "$host" || exit 65
PATH="$d:$PATH"
export PATH
exec "$d/opencode" "$@"
"#;
    let path = bin.join(name);
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rust = bin.join("rust");
    std::fs::create_dir_all(&rust).unwrap();
    for (nom, texte) in [
        ("cargo", include_str!("../../../web/e2e/harnais/rust/cargo")),
        ("rustc", include_str!("../../../web/e2e/harnais/rust/rustc")),
    ] {
        std::fs::write(rust.join(nom), texte).unwrap();
        std::fs::set_permissions(rust.join(nom), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(bin.join("module.wasm"), b"\0asm-faux").unwrap();
    // Le pont MCP de l'image : le vrai script, lancé par Node.
    std::fs::write(
        bin.join("binome-mcp.js"),
        binome_agents::container::MCP_BRIDGE,
    )
    .unwrap();
    std::fs::write(
        bin.join("binome-relais.js"),
        binome_agents::container::RELAY,
    )
    .unwrap();
    // Les mêmes faux que pour le test navigateur.
    for (nom, script) in [
        (
            "faux-ecran.mjs",
            include_str!("../../../web/e2e/harnais/faux-ecran.mjs"),
        ),
        (
            "faux-compose.mjs",
            include_str!("../../../web/e2e/harnais/faux-compose.mjs"),
        ),
    ] {
        std::fs::write(bin.join(nom), script).unwrap();
    }
    let shim = bin.join("binome-mcp");
    std::fs::write(
        &shim,
        format!(
            "#!/bin/sh\nexec node \"{}\" \"$@\"\n",
            bin.join("binome-mcp.js").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn agent(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "harness": "opencode" })
}

fn two_agents() -> Vec<Value> {
    vec![agent("a1", "Assistant"), agent("a2", "Critique")]
}

fn three_agents() -> Vec<Value> {
    vec![
        agent("a1", "Assistant"),
        agent("a2", "Critique"),
        agent("a3", "Rédacteur"),
    ]
}

async fn env(agents: Vec<Value>) -> Env {
    env_with(agents, |_| {}).await
}

/// `prepare` règle le dossier des projets avant le démarrage du serveur.
async fn env_with(agents: Vec<Value>, prepare: impl FnOnce(&Store)) -> Env {
    env_full(agents, prepare, false).await
}

/// Comme `env`, avec les outils MCP Binome donnés aux agents.
async fn env_mcp(agents: Vec<Value>) -> Env {
    env_full(agents, |_| {}, true).await
}

async fn env_full(agents: Vec<Value>, prepare: impl FnOnce(&Store), mcp: bool) -> Env {
    build_env(
        agents,
        prepare,
        mcp,
        ContainerPref::Off,
        &[],
        Vec::new(),
        None,
    )
    .await
}

/// Les agents tournent dans des conteneurs, avec les faux moteurs `engines`
/// installés sur le PC (voir [`install_engine`]).
async fn env_container(agents: Vec<Value>, pref: ContainerPref, engines: &[&str]) -> Env {
    build_env(agents, |_| {}, false, pref, engines, Vec::new(), None).await
}

/// Comme `env_container` avec `podman`, et des serveurs de modèles locaux
/// détectés sur le PC.
async fn env_container_with_servers(agents: Vec<Value>, servers: Vec<LocalServerSpec>) -> Env {
    build_env(
        agents,
        |_| {},
        false,
        ContainerPref::Auto,
        &["podman"],
        servers,
        None,
    )
    .await
}

/// Les tests existants vérifient la conversation, pas les conteneurs : ils
/// tournent sur le PC (`containers: off`), sauf demande contraire.
async fn build_env(
    agents: Vec<Value>,
    prepare: impl FnOnce(&Store),
    mcp: bool,
    containers: ContainerPref,
    engines: &[&str],
    servers: Vec<LocalServerSpec>,
    voix: Option<std::sync::Arc<binome_voix::Voice>>,
) -> Env {
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    install_harness(bin.path());
    for engine in engines {
        install_engine(bin.path(), engine);
    }
    let store = Store::open(data.path()).unwrap();
    prepare(&store);
    let mut settings = store.settings().unwrap();
    settings.containers = containers;
    store.save_settings(&settings).unwrap();
    let search = Search {
        // Là où npm installe pour ce compte (`chat/harness.rs`), en dernier.
        dirs: vec![bin.path().into(), home.path().join(".npm-global/bin")],
        home: Some(home.path().to_path_buf()),
        servers,
    };
    let discovery =
        Agents::with_search(store.root(), search).handshake_timeout(Duration::from_secs(10));
    let state = match voix {
        Some(voix) => AppState::with_voice(store, TOKEN, discovery, voix),
        None => AppState::with_agents(store, TOKEN, discovery),
    };
    if mcp {
        state.set_mcp_command(binome_bin());
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(binome_server::serve(listener, state.clone()));

    let c = reqwest::Client::new();
    let project: Value = c
        .post(format!("http://{host}/api/projects"))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "name": "Projet test" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let project = project["id"].as_str().unwrap().to_string();
    let env = Env {
        host,
        state,
        data,
        bin,
        home,
        project,
    };
    env.set_agents(agents).await;
    env.state.agents().scan_and_connect().await;
    env
}

impl Env {
    async fn set_agents(&self, agents: Vec<Value>) {
        let res = reqwest::Client::new()
            .put(format!(
                "http://{}/api/projects/{}/settings",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&json!({ "agents": agents }))
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success());
    }

    async fn join(&self, name: &str) -> Client {
        Client::join(&self.host, &self.project, name).await
    }

    fn flags(&self, flags: &str) {
        std::fs::write(self.bin.path().join("flags"), flags).unwrap();
    }

    /// Les prompts de l'agent `name` : ceux de toutes ses sessions, de la plus
    /// ancienne à la plus récente (chaque session a son fichier, et sa consigne
    /// dit à quel agent elle appartient).
    fn prompts_of(&self, name: &str) -> Vec<Vec<String>> {
        let marker = format!("Tu es l'agent « {name} »");
        let mut files: Vec<_> = std::fs::read_dir(self.bin.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|f| f.file_name().to_string_lossy().starts_with("prompts-"))
            .collect();
        files.sort_by_key(|f| f.metadata().and_then(|m| m.created()).ok());
        let mut mine = Vec::new();
        for file in files {
            let prompts: Vec<Vec<String>> = std::fs::read_to_string(file.path())
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect();
            if prompts[0][0].starts_with(&marker) {
                mine.extend(prompts);
            }
        }
        mine
    }

    /// Processus de harness encore vivants (hors zombies).
    fn alive_pids(&self) -> Vec<u32> {
        std::fs::read_to_string(self.bin.path().join("pids"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.trim().parse::<u32>().ok())
            .filter(|pid| {
                std::fs::read_to_string(format!("/proc/{pid}/stat"))
                    .map(|s| !s.rsplit(") ").next().unwrap_or("").starts_with('Z'))
                    .unwrap_or(false)
            })
            .collect()
    }

    async fn history(&self) -> Value {
        self.join("Observateur").await.history
    }

    /// Attend que `ok` soit vrai de l'historique du projet.
    async fn wait_history(&self, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..100 {
            let h = self.history().await;
            if ok(&h) {
                return h;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what} : {}", self.history().await);
    }

    /// Attend que plus rien ne bouge : tous les agents au repos, plus aucun
    /// message en cours, deux fois de suite.
    async fn quiet(&self) -> Value {
        let calm = |h: &Value| {
            h["agents"]
                .as_array()
                .unwrap()
                .iter()
                .all(|a| a["state"] == "idle")
                && h["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|m| m["status"] != "streaming")
        };
        let mut last = Value::Null;
        for _ in 0..24 {
            let h = self.history().await;
            if calm(&h) && h == last {
                return h;
            }
            last = h;
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        panic!("la conversation ne se calme pas : {last}");
    }
}

fn messages(history: &Value) -> Vec<Value> {
    history["messages"].as_array().unwrap().clone()
}

fn texts(history: &Value, author: &str) -> Vec<String> {
    messages(history)
        .iter()
        .filter(|m| m["authorName"] == author)
        .map(|m| m["text"].as_str().unwrap().to_string())
        .collect()
}

struct Client {
    ws: Ws,
    /// Le type de chaque trame reçue à la connexion, dans l'ordre.
    opening: Vec<String>,
    history: Value,
    /// Le dernier compteur des changements en attente reçu : il peut arriver
    /// avant une autre trame attendue, l'ordre n'est pas garanti.
    pending: Value,
    /// Les exécutions de flux reçues à la connexion.
    flux: Value,
}

impl Client {
    async fn join(host: &str, project: &str, name: &str) -> Client {
        let url = format!("ws://{host}/ws/projects/{project}?token={TOKEN}");
        let (mut ws, _) = connect_async(url).await.unwrap();
        let hello =
            json!({ "type": "hello", "actor": { "id": name, "name": name, "kind": "human" } });
        ws.send(Message::Text(hello.to_string().into()))
            .await
            .unwrap();
        let mut opening = Vec::new();
        let mut history = Value::Null;
        let mut flux = Value::Null;
        loop {
            match next(&mut ws).await {
                Message::Binary(_) => {
                    opening.push("binary".to_string());
                    return Client {
                        ws,
                        opening,
                        history,
                        pending: Value::Null,
                        flux,
                    };
                }
                Message::Text(t) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    opening.push(v["type"].as_str().unwrap().to_string());
                    match v["type"].as_str() {
                        Some("history") => history = v,
                        Some("flux") => flux = v,
                        _ => {}
                    }
                }
                other => panic!("inattendu : {other:?}"),
            }
        }
    }

    async fn send(&mut self, v: Value) {
        self.ws
            .send(Message::Text(v.to_string().into()))
            .await
            .unwrap();
    }

    async fn say(&mut self, text: &str) {
        self.send(json!({ "type": "say", "channel": "fil", "text": text }))
            .await;
    }

    /// Les trames texte jusqu'à la première qui satisfait `pred` (comprise).
    /// Le délai vaut pour l'ensemble : une conversation qui ne s'arrête pas
    /// ne doit pas faire attendre indéfiniment. Large : la fin d'un tour attend
    /// le disque (`ATTENTE` de `code/tours.rs`), lent sur une machine chargée.
    async fn until(&mut self, what: &str, mut pred: impl FnMut(&Value) -> bool) -> Vec<Value> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        let mut seen = Vec::new();
        loop {
            let frame = tokio::time::timeout_at(deadline, self.ws.next())
                .await
                .unwrap_or_else(|_| {
                    let last: Vec<_> = seen.iter().rev().take(5).collect();
                    panic!("rien reçu en attendant : {what} ; dernières trames : {last:#?}")
                })
                .unwrap()
                .unwrap();
            let Message::Text(t) = frame else { continue };
            let v: Value = serde_json::from_str(&t).unwrap();
            if v["type"] == "pending" {
                self.pending = v["counts"].clone();
            }
            let hit = pred(&v);
            seen.push(v);
            if hit {
                return seen;
            }
        }
    }

    async fn expect(&mut self, what: &str, pred: impl FnMut(&Value) -> bool) -> Value {
        self.until(what, pred).await.pop().unwrap()
    }
}

async fn next(ws: &mut Ws) -> Message {
    tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("délai dépassé")
        .unwrap()
        .unwrap()
}

fn is_message(author: &'static str, status: &'static str) -> impl Fn(&Value) -> bool {
    move |v| {
        v["type"] == "message"
            && v["message"]["authorName"] == author
            && v["message"]["status"] == status
    }
}

fn is_state(agent: &'static str, state: &'static str) -> impl Fn(&Value) -> bool {
    move |v| v["type"] == "agentState" && v["agentId"] == agent && v["state"] == state
}

/// L'index de la recherche s'annonce quand il a fini, à côté du tour.
fn du_tour(f: &Value) -> bool {
    f["type"] != "connaissances"
}

fn kinds(frames: &[Value]) -> Vec<String> {
    frames
        .iter()
        .filter(|f| du_tour(f))
        .map(|f| match f["type"].as_str().unwrap() {
            "chunk" => format!("chunk:{}", f["kind"].as_str().unwrap()),
            "activity" => format!("activity:{}", f["activity"]["status"].as_str().unwrap()),
            "agentState" => format!("state:{}", f["state"].as_str().unwrap()),
            "message" => format!(
                "message:{}:{}",
                f["message"]["authorName"].as_str().unwrap(),
                f["message"]["status"].as_str().unwrap()
            ),
            other => other.to_string(),
        })
        .collect()
}

#[tokio::test]
async fn a_message_without_mention_reaches_the_default_agent_and_is_kept() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    assert_eq!(c.opening, ["welcome", "history", "pending", "binary"]);
    assert_eq!(c.history["messages"], json!([]));
    assert_eq!(
        c.history["agents"],
        json!([
            { "agentId": "a1", "state": "idle", "detail": null, "context": null, "commands": [] },
            { "agentId": "a2", "state": "idle", "detail": null, "context": null, "commands": [] }
        ])
    );
    assert_eq!(c.history["permissions"], json!([]));

    c.say("bonjour").await;
    let mut frames = c.until("réponse terminée", is_state("a1", "idle")).await;
    frames.retain(du_tour);
    assert_eq!(
        kinds(&frames),
        [
            "message:Maître:done",
            "state:starting",
            "agentImages",
            "message:Assistant:streaming",
            "state:thinking",
            "chunk:thought",
            "activity:pending",
            "activity:completed",
            "chunk:text",
            "chunk:text",
            "chunk:text",
            "message:Assistant:done",
            "commands",
            "context",
            "costs",
            "state:idle",
        ]
    );
    // La session ouverte a dit que ce harness ne lit pas les images.
    assert_eq!(
        frames.remove(2),
        json!({ "type": "agentImages", "agentId": "a1", "images": false })
    );
    let human = &frames[0]["message"];
    assert_eq!(human["text"], "bonjour");
    assert_eq!(human["authorKind"], "human");
    assert_eq!(human["authorId"], "Maître");
    assert_eq!(human["channel"], "fil");
    assert_eq!(human["thought"], "");
    assert_eq!(human["activities"], json!([]));
    assert!(time_is_rfc3339(human["at"].as_str().unwrap()));

    let start = &frames[2]["message"];
    assert_eq!(start["authorKind"], "agent");
    assert_eq!(start["authorId"], "a1");
    assert_eq!(start["text"], "");
    assert_eq!(start["channel"], "fil");
    assert_eq!(frames[2]["message"]["id"], frames[4]["messageId"]);
    assert_eq!(frames[4]["text"], "Je réfléchis.");
    assert_eq!(
        frames[5]["activity"],
        json!({ "kind": "tool", "id": "t1", "title": "Lecture du canevas", "status": "pending", "category": "read" })
    );
    assert_eq!(frames[6]["activity"]["status"], "completed");
    assert_eq!(frames[6]["activity"]["title"], "Lecture du canevas");
    let chunks: String = frames[7..10]
        .iter()
        .map(|f| f["text"].as_str().unwrap())
        .collect();
    assert_eq!(chunks, "Reçu : bonjour [modèle rapide]");

    let done = &frames[10]["message"];
    assert_eq!(done["id"], start["id"]);
    assert_eq!(done["text"], "Reçu : bonjour [modèle rapide]");
    assert_eq!(done["thought"], "Je réfléchis.");
    assert_eq!(done["activities"].as_array().unwrap().len(), 1);
    assert_eq!(done["activities"][0]["status"], "completed");

    // Une nouvelle connexion relit tout depuis le journal.
    let late = e.join("Autre onglet").await;
    let all = messages(&late.history);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0]["text"], "bonjour");
    assert_eq!(all[1], *done);
    assert_eq!(late.history["agents"][0]["state"], "idle");

    // Les réponses des agents ne réveillent pas l'agent par défaut sans mention.
    assert_eq!(e.history().await["messages"].as_array().unwrap().len(), 2);
    // L'espace de travail des agents existe.
    assert!(
        e.data
            .path()
            .join(&e.project)
            .join("espace-agents")
            .is_dir()
    );
}

fn time_is_rfc3339(s: &str) -> bool {
    // AAAA-MM-JJThh:mm:ss…Z
    s.len() >= 20 && s.as_bytes()[4] == b'-' && s.as_bytes()[10] == b'T' && s.ends_with('Z')
}

#[tokio::test]
async fn a_mention_wakes_the_right_agent_only() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@critique, un avis ?").await;
    c.expect("Critique répond", is_message("Critique", "done"))
        .await;
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Critique"),
        ["Reçu : @critique, un avis ? [modèle rapide]"]
    );
    assert!(texts(&h, "Assistant").is_empty(), "l'agent par défaut dort");
    let states: Vec<_> = h["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["state"].clone())
        .collect();
    assert_eq!(states, ["idle", "idle"]);
}

#[tokio::test]
async fn at_tous_wakes_everyone_but_the_author() {
    let e = env(two_agents()).await;
    e.state
        .store()
        .save_settings(&Settings {
            relay_limit: 1,
            containers: ContainerPref::Off,
            ..Default::default()
        })
        .unwrap();
    let mut c = e.join("Maître").await;
    c.say("@tous salut").await;
    let h = e.quiet().await;
    // Chacun a répondu à l'humain ; leurs réponses se mentionnent entre eux
    // (« @tous » est repris dans l'écho), jusqu'au garde-fou.
    for who in ["Assistant", "Critique"] {
        assert!(
            texts(&h, who).contains(&"Reçu : @tous salut [modèle rapide]".to_string()),
            "{who} : {h}"
        );
    }
    let system = texts(&h, "Binome");
    assert_eq!(
        system,
        ["Les agents ont échangé 1 messages sans toi : écris un message pour les relancer."]
    );
}

#[tokio::test]
async fn an_agent_relays_to_another_with_the_message_format() {
    let e = env(two_agents()).await;
    // Un échange aller et retour : l'écho cite encore Critique, le garde-fou l'arrête.
    limit_relays(&e, 2);
    let mut c = e.join("Maître").await;
    // Le message mentionne aussi Critique : il le reçoit, lui aussi.
    c.say("@Assistant relaie à @Critique").await;
    let relay = c
        .expect("Critique répond au relais", |v| {
            v["type"] == "message"
                && v["message"]["authorName"] == "Critique"
                && v["message"]["status"] == "done"
                && v["message"]["text"] == "Reçu : Je transmets à @Critique. [modèle rapide]"
        })
        .await;
    let h = e.quiet().await;
    // La réponse de Critique revient à Assistant, qui l'avait demandée.
    assert_eq!(
        texts(&h, "Assistant"),
        [
            "Je transmets à @Critique.",
            "Reçu : Reçu : Je transmets à @Critique. [modèle rapide] [modèle rapide]"
        ]
    );
    let last = texts(&h, "Critique").pop().unwrap();
    assert_eq!(last, relay["message"]["text"]);

    // Consigne au premier prompt, puis messages présentés `[fil] auteur : texte`.
    let consigne = |name: &str| {
        format!(
            "Tu es l'agent « {name} » du projet Binome « Projet test ». Participants : l'humain Maître et les agents Assistant, Critique. Pour t'adresser à quelqu'un, écris @Nom ; sans mention, ta réponse reste dans le fil sans réveiller personne."
        )
    };
    let assistant = e.prompts_of("Assistant");
    assert!(assistant[0][0].starts_with(&consigne("Assistant")));
    // Critique, réveillé en même temps, a pu répondre avant qu'Assistant ne
    // démarre : il l'apprend alors « pour information », et rien d'autre.
    let mut recus = assistant[0][1..].to_vec();
    recus.retain(|m| {
        m != "Dit ici sans toi, pour information (n'y réponds pas) :\n[fil] Critique : Je transmets à @Critique."
    });
    assert_eq!(recus, ["[fil] Maître : @Assistant relaie à @Critique"]);
    assert_eq!(
        assistant[1].last().unwrap(),
        "[fil] Critique : Reçu : Je transmets à @Critique. [modèle rapide]"
    );
    let critique: Vec<String> = e.prompts_of("Critique").concat();
    assert!(critique[0].starts_with(&consigne("Critique")));
    assert!(critique.contains(&"[fil] Assistant : Je transmets à @Critique.".to_string()));
    assert!(critique.contains(&"[fil] Maître : @Assistant relaie à @Critique".to_string()));
    assert_eq!(
        critique
            .iter()
            .filter(|b| b.starts_with("Tu es l'agent"))
            .count(),
        1,
        "la consigne n'est donnée qu'une fois par session"
    );
}

#[tokio::test]
async fn the_relay_limit_stops_agents_talking_to_each_other() {
    let e = env(two_agents()).await;
    e.state
        .store()
        .save_settings(&Settings {
            relay_limit: 2,
            containers: ContainerPref::Off,
            ..Default::default()
        })
        .unwrap();
    let mut c = e.join("Maître").await;
    // Chaque écho mentionne l'autre agent : ils se répondraient sans fin.
    c.say("@Assistant @Critique ping").await;
    c.expect("garde-fou", |v| {
        v["type"] == "message" && v["message"]["authorKind"] == "system"
    })
    .await;
    let h = e.quiet().await;
    let system = texts(&h, "Binome");
    assert_eq!(
        system,
        ["Les agents ont échangé 2 messages sans toi : écris un message pour les relancer."],
        "un seul avertissement"
    );

    // Un message humain remet le compteur à zéro : ils repartent, jusqu'à la limite.
    c.say("@Assistant @Critique pong").await;
    c.until("second garde-fou", |v| {
        v["type"] == "message"
            && v["message"]["authorKind"] == "system"
            && v["message"]["id"] != system_id(&h)
    })
    .await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Binome").len(), 2);
}

fn system_id(history: &Value) -> Value {
    messages(history)
        .into_iter()
        .find(|m| m["authorKind"] == "system")
        .unwrap()["id"]
        .clone()
}

#[tokio::test]
async fn stop_cancels_a_slow_agent_and_empties_its_queue() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("sois lent").await;
    c.expect("premier point", |v| {
        v["type"] == "chunk" && v["text"] == "."
    })
    .await;
    // Ce message attend son tour.
    c.say("suite").await;
    c.expect("suite remise", |v| {
        v["type"] == "message" && v["message"]["text"] == "suite"
    })
    .await;
    c.send(json!({ "type": "stop" })).await;
    let cancelled = c
        .expect("annulé", is_message("Assistant", "cancelled"))
        .await;
    assert!(
        cancelled["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with('.')
    );
    c.expect("au repos", is_state("a1", "idle")).await;
    let h = e.quiet().await;
    assert_eq!(messages(&h).len(), 3, "« suite » n'a pas été traité : {h}");
    assert_eq!(messages(&h)[1]["status"], "cancelled");
    // Le texte ne bouge plus.
    let before = messages(&h)[1]["text"].clone();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(messages(&e.history().await)[1]["text"], before);

    // L'agent reste utilisable.
    c.say("ça va ?").await;
    c.expect("répond", is_message("Assistant", "done")).await;
}

#[tokio::test]
async fn stop_one_agent_leaves_the_others_alone() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@Assistant lent").await;
    c.say("@Critique lent").await;
    c.until("deux en cours", {
        let mut chunks = std::collections::HashSet::new();
        move |v| {
            if v["type"] == "chunk" {
                chunks.insert(v["messageId"].as_str().unwrap().to_string());
            }
            chunks.len() == 2
        }
    })
    .await;
    c.send(json!({ "type": "stop", "agentId": "a2" })).await;
    c.expect("Critique annulé", is_message("Critique", "cancelled"))
        .await;
    let h = e.history().await;
    let assistant = messages(&h)
        .into_iter()
        .find(|m| m["authorName"] == "Assistant")
        .unwrap();
    assert_eq!(assistant["status"], "streaming", "l'autre agent continue");
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    c.expect("Assistant annulé", is_message("Assistant", "cancelled"))
        .await;
}

#[tokio::test]
async fn permissions_are_shared_between_tabs_and_the_first_answer_wins() {
    let e = env(two_agents()).await;
    let mut c1 = e.join("Maître").await;
    let mut c2 = e.join("Maître (2)").await;
    c1.say("une permission svp").await;
    let p1 = c1.expect("demande", |v| v["type"] == "permission").await;
    let p2 = c2
        .expect("demande vue par l'autre onglet", |v| {
            v["type"] == "permission"
        })
        .await;
    assert_eq!(p1, p2);
    assert_eq!(p1["agentId"], "a1");
    assert_eq!(p1["title"], "Écrire un fichier");
    assert_eq!(
        p1["options"],
        json!([
            { "optionId": "autoriser", "name": "Autoriser", "kind": "allow_once" },
            { "optionId": "refuser", "name": "Refuser", "kind": "reject_once" }
        ])
    );
    let request = p1["requestId"].as_str().unwrap().to_string();
    c1.expect("l'agent attend", is_state("a1", "waiting")).await;

    // Un onglet qui arrive maintenant voit la demande en attente.
    let late = e.join("Tardif").await;
    assert_eq!(late.history["permissions"], json!([p1_without_type(&p1)]));
    assert_eq!(late.history["agents"][0]["state"], "waiting");
    let streaming = messages(&late.history).pop().unwrap();
    assert_eq!(streaming["status"], "streaming");
    assert_eq!(streaming["id"], p1["messageId"]);

    // Réponses sans effet : demande inconnue, option inconnue.
    c2.send(json!({ "type": "permit", "requestId": "inconnue", "optionId": "autoriser" }))
        .await;
    c2.send(json!({ "type": "permit", "requestId": request, "optionId": "n'importe quoi" }))
        .await;
    // La première vraie réponse gagne.
    c2.send(json!({ "type": "permit", "requestId": request, "optionId": "autoriser" }))
        .await;
    let done1 = c1
        .expect("permissionDone", |v| v["type"] == "permissionDone")
        .await;
    assert_eq!(done1["requestId"], request);
    c2.expect("permissionDone aussi", |v| v["type"] == "permissionDone")
        .await;
    c1.send(json!({ "type": "permit", "requestId": request, "optionId": "refuser" }))
        .await;
    let done = c1.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Autorisé");
    c1.expect("au repos", is_state("a1", "idle")).await;
    assert_eq!(e.history().await["permissions"], json!([]));
}

fn p1_without_type(p: &Value) -> Value {
    let mut p = p.clone();
    p.as_object_mut().unwrap().remove("type");
    p
}

#[tokio::test]
async fn refusing_a_permission() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    for answer in [Some("refuser"), None] {
        c.say("permission").await;
        let p = c.expect("demande", |v| v["type"] == "permission").await;
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": answer }))
            .await;
        let done = c.expect("réponse", is_message("Assistant", "done")).await;
        assert_eq!(done["message"]["text"], "Refusé");
    }
}

#[tokio::test]
async fn stopping_an_agent_withdraws_its_permission_request() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    let done = c.expect("retirée", |v| v["type"] == "permissionDone").await;
    assert_eq!(done["requestId"], p["requestId"]);
    c.expect("annulé", is_message("Assistant", "cancelled"))
        .await;
    assert_eq!(e.quiet().await["permissions"], json!([]));
}

#[tokio::test]
async fn queued_messages_are_sent_together_in_one_prompt() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    c.say("un").await;
    c.say("deux").await;
    c.expect("deux reçu", |v| {
        v["type"] == "message" && v["message"]["text"] == "deux"
    })
    .await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.until("lot traité", |v| {
        v["type"] == "message"
            && v["message"]["status"] == "done"
            && v["message"]["text"] == "Reçu : deux [modèle rapide]"
    })
    .await;
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Assistant"),
        ["Autorisé", "Reçu : deux [modèle rapide]"]
    );
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0].len(), 2);
    assert!(prompts[0][0].starts_with("Tu es l'agent « Assistant »"));
    assert_eq!(prompts[0][1], "[fil] Maître : permission");
    assert_eq!(prompts[1], ["[fil] Maître : un", "[fil] Maître : deux"]);
}

#[tokio::test]
async fn the_chosen_model_is_applied_and_changes_restart_the_session() {
    let mut fort = agent("a1", "Assistant");
    fort["model"] = json!("fort");
    fort["effort"] = json!("haut");
    let e = env(vec![fort.clone(), agent("a2", "Critique")]).await;
    let mut c = e.join("Maître").await;
    c.say("salut").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Reçu : salut [modèle fort]");
    let before = e.alive_pids();
    assert_eq!(before.len(), 1, "une session : {before:?}");

    // Un autre modèle : la session est relancée au message suivant.
    fort["model"] = json!("rapide");
    e.set_agents(vec![fort, agent("a2", "Critique")]).await;
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        e.alive_pids().is_empty(),
        "l'ancienne session est arrêtée tout de suite"
    );
    c.say("encore").await;
    let done = c
        .expect("réponse", |v| {
            v["type"] == "message"
                && v["message"]["status"] == "done"
                && v["message"]["text"]
                    .as_str()
                    .unwrap()
                    .starts_with("Reçu : encore")
        })
        .await;
    assert_eq!(done["message"]["text"], "Reçu : encore [modèle rapide]");
    // La nouvelle session reçoit de nouveau la consigne.
    assert_eq!(e.prompts_of("Assistant").len(), 2);
    assert!(e.prompts_of("Assistant")[1][0].starts_with("Tu es l'agent"));
}

#[tokio::test]
async fn a_removed_agent_loses_its_process() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@Assistant un").await;
    c.expect("Assistant", is_message("Assistant", "done")).await;
    c.say("@Critique deux").await;
    c.expect("Critique", is_message("Critique", "done")).await;
    assert_eq!(e.alive_pids().len(), 2);
    e.set_agents(vec![agent("a2", "Critique")]).await;
    for _ in 0..100 {
        if e.alive_pids().len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(e.alive_pids().len(), 1);
    // Critique, lui, continue de répondre avec sa session.
    c.say("@Critique trois").await;
    c.expect("Critique encore", |v| {
        v["type"] == "message"
            && v["message"]["text"] == "Reçu : @Critique trois [modèle rapide]"
            && v["message"]["status"] == "done"
    })
    .await;
    assert_eq!(e.prompts_of("Critique").len(), 2);
    assert_eq!(e.alive_pids().len(), 1);
}

#[tokio::test]
async fn an_unchanged_agent_keeps_its_session_when_settings_are_saved() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    e.set_agents(two_agents()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.alive_pids().len(), 1);
}

async fn system_text(c: &mut Client) -> String {
    let m = c
        .expect("message système", |v| {
            v["type"] == "message" && v["message"]["authorKind"] == "system"
        })
        .await;
    assert_eq!(m["message"]["authorName"], "Binome");
    assert_eq!(m["message"]["status"], "done");
    m["message"]["text"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_missing_harness_is_reported_in_the_conversation() {
    let mut orphan = agent("a1", "Assistant");
    orphan["harness"] = json!("claude-code");
    let e = env(vec![orphan]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let text = system_text(&mut c).await;
    assert_eq!(
        text,
        "Le harness « claude-code » de l'agent « Assistant » est introuvable sur ce PC."
    );
    let h = e.history().await;
    assert_eq!(h["agents"][0]["state"], "error");
    assert_eq!(h["agents"][0]["detail"], text);
    assert_eq!(messages(&h).len(), 2);
}

#[tokio::test]
async fn a_disabled_harness_is_reported() {
    let e = env_with(two_agents(), |store| {
        let mut s = Settings::default();
        s.harnesses.insert(
            "opencode".into(),
            binome_store::HarnessPrefs {
                enabled: false,
                ..Default::default()
            },
        );
        store.save_settings(&s).unwrap();
    })
    .await;
    // `serve` a appliqué les réglages au démarrage.
    e.state
        .agents()
        .set_disabled(["opencode".to_string()])
        .await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    assert_eq!(
        system_text(&mut c).await,
        "Le harness « opencode » de l'agent « Assistant » est désactivé dans les réglages."
    );
    assert!(e.alive_pids().is_empty(), "rien n'a été lancé");
}

#[tokio::test]
async fn a_project_without_agent_says_so() {
    let e = env(vec![]).await;
    let mut c = e.join("Maître").await;
    c.say("il y a quelqu'un ?").await;
    assert_eq!(
        system_text(&mut c).await,
        "Ce projet n'a aucun agent : ajoutes-en un dans les réglages du projet."
    );
    // Mentionner quelqu'un d'inconnu ne réveille personne non plus.
    c.say("@Fantôme ?").await;
    assert_eq!(
        system_text(&mut c).await,
        "Ce projet n'a aucun agent : ajoutes-en un dans les réglages du projet."
    );
}

#[tokio::test]
async fn an_agent_that_needs_to_log_in_is_flagged() {
    let e = env(two_agents()).await;
    e.flags("--needs-auth");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let frames = c.until("état", is_state("a1", "needsAuth")).await;
    let state = frames.last().unwrap();
    assert_eq!(state["detail"], "authentification requise");
    assert_eq!(
        system_text(&mut c).await,
        "L'agent « Assistant » doit se connecter dans son harness : authentification requise"
    );
    let h = e.history().await;
    assert_eq!(h["agents"][0]["state"], "needsAuth");
    assert_eq!(h["agents"][0]["detail"], "authentification requise");
    assert_eq!(h["agents"][1]["state"], "idle");

    // Une fois connecté, le message suivant passe.
    e.flags("");
    c.say("on réessaie").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.history().await["agents"][0]["state"], "idle");
}

#[tokio::test]
async fn a_crashing_agent_is_reported_then_restarted() {
    let e = env(two_agents()).await;
    e.flags("--crash");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let failed = c
        .expect("message en erreur", is_message("Assistant", "error"))
        .await;
    assert_eq!(failed["message"]["text"], "");
    let text = system_text(&mut c).await;
    assert!(text.ends_with(". Binome le relance."), "{text}");
    // Relancé une fois, il plante encore : Binome s'arrête là.
    let text = system_text(&mut c).await;
    assert!(!text.contains("relance"), "{text}");
    assert!(
        text.starts_with("L'agent « Assistant » a rencontré une erreur : "),
        "{text}"
    );
    let h = e.quiet_errors().await;
    assert_eq!(h["agents"][0]["state"], "error");
    assert!(
        h["agents"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("arrêté")
    );

    e.flags("");
    c.say("ça repart ?").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(
        done["message"]["text"],
        "Reçu : ça repart ? [modèle rapide]"
    );
    assert_eq!(e.quiet().await["agents"][0]["state"], "idle");
}

impl Env {
    /// Comme `quiet`, mais l'état d'erreur de l'agent en panne est attendu.
    async fn quiet_errors(&self) -> Value {
        self.wait_history("agent en erreur", |h| {
            h["agents"][0]["state"] == "error"
                && messages(h).iter().all(|m| m["status"] != "streaming")
        })
        .await
    }
}

#[tokio::test]
async fn processes_stop_when_the_project_is_deleted() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.alive_pids().len(), 1);
    let res = reqwest::Client::new()
        .delete(format!("http://{}/api/projects/{}", e.host, e.project))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "confirm": "supprimer projet" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    // L'arrêt des agents et des flux se dit avant ; `closed` arrive toujours,
    // puis la connexion se ferme proprement.
    c.expect("fermeture", |v| v["type"] == "closed").await;
    assert!(matches!(next(&mut c.ws).await, Message::Close(_)));
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("des processus tournent encore : {:?}", e.alive_pids());
}

#[tokio::test]
async fn unfinished_messages_of_a_previous_run_become_errors() {
    let mut project = String::new();
    let e = env_with(vec![], |store| {
        let info = store.create_project("Ancien").unwrap();
        project = info.id.clone();
        let journal = store.journal(&info.id).unwrap();
        journal
            .add_message(&binome_core::protocol::ChatMessage {
                id: "m1".into(),
                channel: "fil".into(),
                author_id: "a1".into(),
                author_name: "Assistant".into(),
                author_kind: binome_core::ActorKind::Agent,
                text: "à moitié".into(),
                thought: String::new(),
                at: "2026-01-01T00:00:00Z".into(),
                status: binome_core::protocol::MessageStatus::Streaming,
                activities: vec![],
                context: vec![],
                images: vec![],
                dictee: None,
            })
            .unwrap();
    })
    .await;
    let c = Client::join(&e.host, &project, "Maître").await;
    let all = messages(&c.history);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["text"], "à moitié");
    assert_eq!(all[0]["status"], "error");
}

#[tokio::test]
async fn nothing_is_said_on_other_channels_or_with_empty_text() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.send(json!({ "type": "say", "channel": "prive", "text": "chut" }))
        .await;
    c.say("   ").await;
    c.say("").await;
    c.say("vrai message").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Maître"), ["vrai message"]);
}

#[tokio::test]
async fn only_the_last_200_messages_are_sent() {
    let mut project = String::new();
    let e = env_with(vec![], |store| {
        let info = store.create_project("Long").unwrap();
        project = info.id.clone();
        let journal = store.journal(&info.id).unwrap();
        for i in 0..205 {
            journal
                .add_message(&binome_core::protocol::ChatMessage {
                    id: format!("m{i}"),
                    channel: "fil".into(),
                    author_id: "h".into(),
                    author_name: "Maître".into(),
                    author_kind: binome_core::ActorKind::Human,
                    text: format!("{i}"),
                    thought: String::new(),
                    at: "2026-01-01T00:00:00Z".into(),
                    status: binome_core::protocol::MessageStatus::Done,
                    activities: vec![],
                    context: vec![],
                    images: vec![],
                    dictee: None,
                })
                .unwrap();
        }
    })
    .await;
    let c = Client::join(&e.host, &project, "Maître").await;
    let all = messages(&c.history);
    assert_eq!(all.len(), 200);
    assert_eq!(all[0]["text"], "5");
    assert_eq!(all[199]["text"], "204");
}

/// Un harness en shell : il écrit « @Critique viens vite », puis attend.
/// `end` dit comment il termine le tour.
fn install_talkative(bin: &Path, command: &str, end: &str) {
    let script = format!(
        r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo 1.0; exit 0; fi
read l; echo '{{"jsonrpc":"2.0","id":0,"result":{{"protocolVersion":1}}}}'
read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{"sessionId":"s"}}}}'
read l; id=$(echo "$l" | sed 's/.*"id":\([0-9]*\).*/\1/')
echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"@Critique viens vite"}}}}}}}}'
{end}
sleep 30
"#
    );
    let path = bin.join(command);
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn only_finished_messages_wake_the_agents_they_mention() {
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    install_harness(bin.path());
    // Interrompu après avoir parlé.
    install_talkative(
        bin.path(),
        "qwen",
        r#"read l; echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"stopReason\":\"cancelled\"}}""#,
    );
    // En erreur après avoir parlé.
    install_talkative(
        bin.path(),
        "gemini",
        r#"echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32603,\"message\":\"panne\"}}""#,
    );
    let store = Store::open(data.path()).unwrap();
    store
        .save_settings(&Settings {
            containers: ContainerPref::Off,
            ..Default::default()
        })
        .unwrap();
    let discovery = Agents::with_search(
        store.root(),
        Search {
            dirs: vec![bin.path().to_path_buf()],
            ..Default::default()
        },
    )
    .handshake_timeout(Duration::from_secs(10));
    let state = AppState::with_agents(store, TOKEN, discovery);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(binome_server::serve(listener, state.clone()));
    let project: Value = reqwest::Client::new()
        .post(format!("http://{host}/api/projects"))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "name": "Bavards" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let project = project["id"].as_str().unwrap().to_string();
    let agents = json!([
        { "id": "a1", "name": "Bavard", "harness": "qwen-code" },
        { "id": "a2", "name": "Fautif", "harness": "gemini" },
        { "id": "a3", "name": "Critique", "harness": "opencode" }
    ]);
    let res = reqwest::Client::new()
        .put(format!("http://{host}/api/projects/{project}/settings"))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "agents": agents }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    state.agents().scan_and_connect().await;

    let mut c = Client::join(&host, &project, "Maître").await;
    c.say("@Bavard parle").await;
    c.expect("il parle", |v| v["type"] == "chunk").await;
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    let cancelled = c
        .expect("interrompu", is_message("Bavard", "cancelled"))
        .await;
    assert_eq!(cancelled["message"]["text"], "@Critique viens vite");

    c.say("@Fautif parle").await;
    let failed = c.expect("en erreur", is_message("Fautif", "error")).await;
    assert_eq!(failed["message"]["text"], "@Critique viens vite");

    // Ni l'un ni l'autre n'a réveillé Critique.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let h = Client::join(&host, &project, "Maître").await.history;
    assert!(texts(&h, "Critique").is_empty(), "{h}");
}

#[tokio::test]
async fn a_session_that_died_while_idle_is_restarted() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let pids = e.alive_pids();
    assert_eq!(pids.len(), 1);
    std::process::Command::new("kill")
        .arg(pids[0].to_string())
        .status()
        .unwrap();
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    c.say("deux").await;
    let done = c
        .expect("réponse", |v| {
            v["type"] == "message" && v["message"]["text"] == "Reçu : deux [modèle rapide]"
        })
        .await;
    assert_eq!(done["message"]["status"], "done");
    assert_eq!(e.prompts_of("Assistant").len(), 2);
}

#[tokio::test]
async fn a_change_made_during_a_turn_applies_to_the_next_one() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    let mut fort = agent("a1", "Assistant");
    fort["model"] = json!("fort");
    e.set_agents(vec![fort, agent("a2", "Critique")]).await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.expect("fini", is_message("Assistant", "done")).await;
    c.say("et maintenant").await;
    let done = c
        .expect("réponse", |v| {
            v["type"] == "message"
                && v["message"]["status"] == "done"
                && v["message"]["text"]
                    .as_str()
                    .unwrap()
                    .starts_with("Reçu : et")
        })
        .await;
    assert_eq!(
        done["message"]["text"],
        "Reçu : et maintenant [modèle fort]"
    );
}

// ---------------------------------------------------------------------------
// Canaux privés, outils MCP et contexte joint (PR 6).
// ---------------------------------------------------------------------------

impl Client {
    /// Ouvre un canal et attend son annonce.
    async fn open_channel(&mut self, name: Option<&str>, members: &[&str]) -> Value {
        let mut open = json!({ "type": "openChannel", "members": members });
        if let Some(name) = name {
            open["name"] = json!(name);
        }
        self.send(open).await;
        let frame = self
            .expect("canal annoncé", |v| v["type"] == "channel")
            .await;
        frame["channel"].clone()
    }

    async fn say_in(&mut self, channel: &str, text: &str) {
        self.send(json!({ "type": "say", "channel": channel, "text": text }))
            .await;
    }
}

/// Un message terminé de `author`, dans le canal `channel`.
fn is_done_in(author: &'static str, channel: String) -> impl Fn(&Value) -> bool {
    move |v| {
        v["type"] == "message"
            && v["message"]["authorName"] == author
            && v["message"]["status"] == "done"
            && v["message"]["channel"] == channel
    }
}

fn limit_relays(e: &Env, limit: u32) {
    let store = e.state.store();
    let mut settings = store.settings().unwrap();
    settings.relay_limit = limit;
    store.save_settings(&settings).unwrap();
}

/// Les messages d'un canal, avec leur auteur et leur texte.
fn in_channel(history: &Value, channel: &str) -> Vec<(String, String)> {
    messages(history)
        .iter()
        .filter(|m| m["channel"] == channel)
        .map(|m| {
            (
                m["authorName"].as_str().unwrap().to_string(),
                m["text"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_channel_opened_by_the_human_reaches_only_its_members() {
    let e = env(three_agents()).await;
    limit_relays(&e, 1);
    let mut c = e.join("Maître").await;
    let mut other_tab = e.join("Autre onglet").await;

    let channel = c.open_channel(None, &["a2", "a3"]).await;
    assert_eq!(channel["name"], "Critique · Rédacteur");
    assert_eq!(channel["members"], json!(["a2", "a3"]));
    assert_eq!(channel["createdBy"], "Maître");
    assert!(time_is_rfc3339(channel["at"].as_str().unwrap()));
    let id = channel["id"].as_str().unwrap().to_string();
    assert!(!id.is_empty() && id != "fil");
    // Tous les onglets l'apprennent.
    let seen = other_tab
        .expect("annonce vue ailleurs", |v| v["type"] == "channel")
        .await;
    assert_eq!(seen["channel"], channel);

    // Sans mention, les deux membres reçoivent le message, et l'agent par
    // défaut (qui n'en est pas) l'ignore.
    c.say_in(&id, "bonjour vous deux").await;
    let mut answered = std::collections::HashSet::new();
    c.until("les deux membres répondent", |v| {
        if v["type"] == "message"
            && v["message"]["status"] == "done"
            && v["message"]["channel"] == id.as_str()
            && v["message"]["authorKind"] == "agent"
        {
            answered.insert(v["message"]["authorName"].as_str().unwrap().to_string());
        }
        answered.len() == 2
    })
    .await;
    let h = e.quiet().await;
    assert!(texts(&h, "Assistant").is_empty());
    assert!(e.prompts_of("Assistant").is_empty());
    let human = &in_channel(&h, &id)[0];
    assert_eq!(
        human,
        &("Maître".to_string(), "bonjour vous deux".to_string())
    );
    for who in ["Critique", "Rédacteur"] {
        let first = &e.prompts_of(who).concat();
        assert!(
            first.contains(&"[#Critique · Rédacteur] Maître : bonjour vous deux".to_string()),
            "{who} : {first:?}"
        );
        for m in messages(&h).iter().filter(|m| m["authorName"] == who) {
            assert_eq!(m["channel"], id.as_str(), "la réponse reste dans le canal");
        }
    }
    // Le garde-fou (ici 1 relais) parle dans le fil.
    let system: Vec<_> = messages(&h)
        .into_iter()
        .filter(|m| m["authorKind"] == "system")
        .collect();
    assert_eq!(system.len(), 1);
    assert_eq!(system[0]["channel"], "fil");

    // Une mention d'un non-membre ne le réveille pas dans un canal privé.
    c.say_in(&id, "@Assistant tu es là ?").await;
    c.expect("réponse suivante", |v| {
        v["type"] == "message"
            && v["message"]["channel"] == id.as_str()
            && v["message"]["status"] == "done"
            && v["message"]["text"]
                .as_str()
                .is_some_and(|t| t.starts_with("Reçu : @Assistant"))
    })
    .await;
    let h = e.quiet().await;
    assert!(texts(&h, "Assistant").is_empty());
    assert!(e.prompts_of("Assistant").is_empty());

    // Un onglet qui arrive plus tard voit le canal et ses messages.
    let late = e.join("Tardif").await;
    assert_eq!(late.history["channels"], json!([channel]));
    assert!(
        messages(&late.history)
            .iter()
            .any(|m| m["channel"] == id.as_str())
    );
}

#[tokio::test]
async fn opening_a_channel_checks_members_and_makes_names_unique() {
    let e = env(three_agents()).await;
    let mut c = e.join("Maître").await;
    // Sans membre valide, rien ne se passe.
    c.send(json!({ "type": "openChannel", "members": [] }))
        .await;
    c.send(json!({ "type": "openChannel", "name": "Vide", "members": ["zzz"] }))
        .await;
    let first = c.open_channel(None, &["zzz", "a2", "a2"]).await;
    assert_eq!(first["members"], json!(["a2"]));
    assert_eq!(first["name"], "Critique");
    // Un nom déjà pris (casse ignorée, « fil » compris) reçoit un numéro.
    let second = c.open_channel(None, &["a2"]).await;
    assert_eq!(second["name"], "Critique 2");
    let third = c.open_channel(Some("critique"), &["a1", "a3"]).await;
    assert_eq!(third["name"], "critique 3");
    assert_eq!(third["members"], json!(["a1", "a3"]));
    let fil = c.open_channel(Some("FIL"), &["a1"]).await;
    assert_eq!(fil["name"], "FIL 2");
    let blank = c.open_channel(Some("   "), &["a3", "a1"]).await;
    assert_eq!(blank["name"], "Rédacteur · Assistant");
    let long = c.open_channel(Some(&"x".repeat(100)), &["a1"]).await;
    assert_eq!(long["name"], "x".repeat(64));
    let spaced = c.open_channel(Some("  Revue  "), &["a1"]).await;
    assert_eq!(spaced["name"], "Revue");

    let h = e.history().await;
    let names: Vec<_> = h["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "Critique",
            "Critique 2",
            "critique 3",
            "FIL 2",
            "Rédacteur · Assistant",
            &"x".repeat(64),
            "Revue"
        ]
    );
    let ids: std::collections::HashSet<_> = h["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids.len(), 7);
}

#[tokio::test]
async fn saying_in_a_channel_that_does_not_exist_is_ignored() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let channel = c.open_channel(Some("Revue"), &["a2"]).await;
    // Le nom d'un canal n'est pas son identifiant.
    c.say_in("Revue", "par le nom").await;
    c.say_in("inconnu", "nulle part").await;
    c.say_in(channel["id"].as_str().unwrap(), "par l'id").await;
    c.expect("réponse de Critique", is_message("Critique", "done"))
        .await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Maître"), ["par l'id"]);
}

#[tokio::test]
async fn an_agent_opens_a_channel_with_a_tool() {
    let e = env_mcp(two_agents()).await;
    limit_relays(&e, 2);
    let mut c = e.join("Maître").await;
    c.say("outil:ouvrir Critique message").await;
    let channel = c.expect("canal annoncé", |v| v["type"] == "channel").await["channel"].clone();
    assert_eq!(channel["name"], "Assistant · Critique");
    assert_eq!(channel["members"], json!(["a1", "a2"]));
    assert_eq!(channel["createdBy"], "a1");
    let id = channel["id"].as_str().unwrap().to_string();

    // Critique reçoit le message et répond dans le canal.
    let reply = c
        .expect("Critique répond", is_done_in("Critique", id.clone()))
        .await;
    assert_eq!(reply["message"]["text"], "Reçu : message [modèle rapide]");
    let h = e.quiet().await;
    assert_eq!(
        in_channel(&h, &id)[0],
        ("Assistant".to_string(), "message".to_string())
    );
    assert_eq!(
        messages(&h)
            .iter()
            .find(|m| m["channel"] == id.as_str())
            .unwrap()["authorKind"],
        "agent"
    );
    // L'agent qui a ouvert le canal répond à l'humain dans le fil.
    let fil: Vec<_> = in_channel(&h, "fil");
    assert!(fil.contains(&(
        "Assistant".to_string(),
        "Outil : Assistant · Critique".to_string()
    )));

    // Critique a la consigne enrichie, puis le message du canal.
    let critique = e.prompts_of("Critique").concat();
    assert!(critique[0].starts_with("Tu es l'agent « Critique »"));
    assert!(critique[0].contains(
        "Tu as des outils MCP Binome : ecrire, ouvrir_canal, lire_canal, lister_canaux, lister_agents. Dans un canal privé, tes réponses vont à tous ses membres. Le projet a un canevas infini"
    ));
    assert_eq!(critique[1], "[#Assistant · Critique] Assistant : message");
    // Le canal est dans l'historique, et le garde-fou compte ce relais.
    assert_eq!(e.join("Tardif").await.history["channels"], json!([channel]));
    assert_eq!(
        texts(&h, "Binome"),
        ["Les agents ont échangé 2 messages sans toi : écris un message pour les relancer."]
    );
}

#[tokio::test]
async fn an_agent_writes_in_the_main_channel_with_a_tool() {
    let e = env_mcp(two_agents()).await;
    limit_relays(&e, 1);
    let mut c = e.join("Maître").await;
    // Dans un canal privé, la mention de Critique n'est pas lue : seul
    // Assistant reçoit la demande, et c'est lui qui écrit dans le fil.
    let channel = c.open_channel(Some("Atelier"), &["a1"]).await;
    let id = channel["id"].as_str().unwrap();
    c.say_in(id, "outil:ecrire fil @Critique salut").await;
    c.expect(
        "Critique répond dans le fil",
        is_done_in("Critique", "fil".to_string()),
    )
    .await;
    let h = e.quiet().await;
    let fil = in_channel(&h, "fil");
    assert_eq!(
        fil,
        [
            ("Assistant".to_string(), "@Critique salut".to_string()),
            (
                "Critique".to_string(),
                "Reçu : @Critique salut [modèle rapide]".to_string()
            ),
            (
                "Binome".to_string(),
                "Les agents ont échangé 1 messages sans toi : écris un message pour les relancer."
                    .to_string()
            ),
        ]
    );
    // La réponse de l'agent à sa demande retourne dans le canal de la demande.
    assert_eq!(
        in_channel(&h, id)[1],
        (
            "Assistant".to_string(),
            "Outil : Message publié dans fil.".to_string()
        )
    );
    // Le message de l'outil est bien celui de l'agent, présenté comme tel.
    let critique = e.prompts_of("Critique").concat();
    assert!(critique.contains(&"[fil] Assistant : @Critique salut".to_string()));
}

#[tokio::test]
async fn an_answer_comes_back_to_the_agent_who_asked_and_the_exchange_ends() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    let channel = c.open_channel(Some("Atelier"), &["a1"]).await;
    let id = channel["id"].as_str().unwrap();
    // « oubli » se répond sans mention : seule la demande fait revenir la réponse.
    c.say_in(id, "outil:ecrire fil @Critique oubli").await;
    c.expect(
        "Assistant reçoit la réponse",
        is_done_in("Assistant", "fil".to_string()),
    )
    .await;
    c.expect("il conclut", |v| {
        is_done_in("Assistant", "fil".to_string())(v)
            && v["message"]["text"] == "Demandé puis oublié"
    })
    .await;
    let h = e.quiet().await;
    let fil: Vec<_> = in_channel(&h, "fil");
    let voulu = [
        ("Assistant", "@Critique oubli"),
        ("Critique", "Demandé puis oublié"),
        ("Assistant", "Demandé puis oublié"),
    ];
    assert_eq!(fil, voulu.map(|(a, t)| (a.to_string(), t.to_string())));
}

#[tokio::test]
async fn an_agent_called_late_learns_what_was_said_and_who_is_there() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@Assistant un").await;
    c.expect("Assistant", is_message("Assistant", "done")).await;
    c.say("@Critique deux").await;
    c.expect("Critique", is_message("Critique", "done")).await;
    c.say("@Critique trois").await;
    c.expect("Critique", is_message("Critique", "done")).await;
    e.set_agents(three_agents()).await;
    c.say("@Assistant quatre").await;
    c.expect("Assistant", is_message("Assistant", "done")).await;
    c.say("@Assistant cinq").await;
    c.expect("Assistant", is_message("Assistant", "done")).await;

    let critique = e.prompts_of("Critique");
    assert_eq!(
        critique[0][1..],
        [
            "Dit ici sans toi, pour information (n'y réponds pas) :\n[fil] Maître : @Assistant un\n[fil] Assistant : Reçu : @Assistant un [modèle rapide]",
            "[fil] Maître : @Critique deux"
        ]
    );
    assert_eq!(critique[1], ["[fil] Maître : @Critique trois"]);
    let assistant = e.prompts_of("Assistant");
    assert_eq!(assistant[1].len(), 3, "{assistant:?}");
    assert_eq!(
        assistant[1][0],
        "Les agents du projet sont maintenant : Assistant, Critique, Rédacteur."
    );
    assert!(assistant[1][1].contains("[fil] Critique : Reçu : @Critique trois"));
    assert!(!assistant[1][1].contains("Assistant un"));
    assert_eq!(assistant[2], ["[fil] Maître : @Assistant cinq"]);
}

#[tokio::test]
async fn a_turn_is_told_step_by_step() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("raconte").await;
    let frames = c.until("fini", is_message("Assistant", "done")).await;
    let done = &frames.last().unwrap()["message"];
    // Un paragraphe après chaque outil, et l'outil à sa place dans le texte.
    assert_eq!(
        done["text"],
        "Je regarde le canevas.\n\nIl est vide. J'écris le plan.\n\nLe plan est prêt."
    );
    assert_eq!(
        done["activities"],
        json!([
            {
                "kind": "tool", "id": "r1", "title": "Lit le canevas", "status": "completed",
                "category": "other", "detail": "Canevas vide", "at": 22
            },
            {
                "kind": "tool", "id": "e1", "title": "Edit plan.md", "status": "completed",
                "category": "edit", "detail": "plan.md\n- vide\n+ 1. Lire\n+ 2. Écrire", "at": 53,
                "files": ["plan.md"]
            }
        ])
    );
    let seen = frames.iter().filter(|f| f["type"] == "activity").count();
    assert_eq!(
        seen, 4,
        "une notification qui ne change rien n'est pas rediffusée"
    );
}

#[tokio::test]
async fn binome_tools_do_not_wait_for_the_harness_permission() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("permission:mcp__binome__ajouter_note").await;
    let frames = c.until("fini", is_message("Assistant", "done")).await;
    assert!(frames.iter().all(|f| f["type"] != "permission"));
    assert_eq!(frames.last().unwrap()["message"]["text"], "Autorisé");
    // Lancer un programme se demande toujours, en clair.
    c.say("permission:mcp__binome__lancer_recette").await;
    let asked = c.expect("demande", |v| v["type"] == "permission").await;
    assert_eq!(asked["title"], "Lance une recette");
    c.say("permission:Bash").await;
    c.send(json!({ "type": "permit", "requestId": asked["requestId"], "optionId": "refuser" }))
        .await;
    let asked = c.expect("demande", |v| v["type"] == "permission").await;
    assert_eq!(asked["title"], "Bash");
}

/// `[hh:mm] suite` : l'heure sur cinq caractères, puis un espace.
fn after_clock(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('[')?;
    let (clock, tail) = rest.split_once("] ")?;
    let ok = clock.len() == 5
        && clock.as_bytes()[2] == b':'
        && clock
            .bytes()
            .enumerate()
            .all(|(i, b)| i == 2 || b.is_ascii_digit());
    ok.then_some(tail)
}

#[tokio::test]
async fn an_agent_reads_a_channel_with_a_tool() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("outil:lire fil").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    let text = done["message"]["text"].as_str().unwrap();
    let lines = text.strip_prefix("Outil : ").unwrap();
    // Le message en cours d'écriture de l'agent lui-même n'y est pas.
    assert_eq!(
        after_clock(lines),
        Some("Maître : outil:lire fil"),
        "{text}"
    );
}

#[tokio::test]
async fn an_agent_lists_the_agents_with_a_tool() {
    let mut fort = agent("a2", "Critique");
    fort["model"] = json!("fort");
    let e = env_mcp(vec![agent("a1", "Assistant"), fort]).await;
    let mut c = e.join("Maître").await;
    c.say("outil:agents").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(
        done["message"]["text"],
        "Outil : - Assistant : harness opencode, modèle par défaut (toi)\n- Critique : harness opencode, fort, libre"
    );
}

#[tokio::test]
async fn an_agent_cannot_write_in_a_channel_it_is_not_a_member_of() {
    let e = env_mcp(three_agents()).await;
    let mut c = e.join("Maître").await;
    let channel = c.open_channel(None, &["a2", "a3"]).await;
    let id = channel["id"].as_str().unwrap();
    c.say(&format!("outil:ecrire {id} coucou")).await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(
        done["message"]["text"],
        "Outil : Tu n'es pas membre du canal « Critique · Rédacteur »."
    );
    let h = e.quiet().await;
    assert!(in_channel(&h, id).is_empty(), "rien n'a été publié");
    assert!(e.prompts_of("Critique").is_empty());
}

#[tokio::test]
async fn each_channel_has_its_own_queue_and_its_replies_go_back_to_it() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = c.open_channel(None, &["a2"]).await;
    let y = c.open_channel(Some("Revue"), &["a2"]).await;
    let (x, y) = (
        x["id"].as_str().unwrap().to_string(),
        y["id"].as_str().unwrap().to_string(),
    );
    // Critique attend une autorisation : les messages suivants font la queue.
    c.say("@Critique permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    c.say_in(&x, "un").await;
    c.say_in(&y, "deux").await;
    c.say_in(&x, "trois").await;
    c.expect("trois remis", |v| {
        v["type"] == "message" && v["message"]["text"] == "trois"
    })
    .await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.until("Revue répond", is_done_in("Critique", y.clone()))
        .await;
    let h = e.quiet().await;

    // Un tour par canal : le plus ancien d'abord, ses messages groupés.
    let prompts = e.prompts_of("Critique");
    assert_eq!(prompts.len(), 3, "{prompts:?}");
    assert_eq!(prompts[0][1], "[fil] Maître : @Critique permission");
    assert_eq!(
        prompts[1],
        ["[#Critique] Maître : un", "[#Critique] Maître : trois"]
    );
    assert_eq!(prompts[2], ["[#Revue] Maître : deux"]);
    assert_eq!(
        in_channel(&h, &x),
        [
            ("Maître".to_string(), "un".to_string()),
            ("Maître".to_string(), "trois".to_string()),
            (
                "Critique".to_string(),
                "Reçu : trois [modèle rapide]".to_string()
            ),
        ]
    );
    assert_eq!(
        in_channel(&h, &y),
        [
            ("Maître".to_string(), "deux".to_string()),
            (
                "Critique".to_string(),
                "Reçu : deux [modèle rapide]".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn the_relay_limit_counts_every_channel_together() {
    let e = env_mcp(three_agents()).await;
    limit_relays(&e, 3);
    let mut c = e.join("Maître").await;
    let x = c.open_channel(Some("Revue"), &["a1", "a2"]).await;
    let y = c.open_channel(Some("Texte"), &["a2", "a3"]).await;
    let (x, y) = (x["id"].as_str().unwrap(), y["id"].as_str().unwrap());
    // Assistant écrit dans Revue de quoi faire écrire Critique dans Texte.
    c.say(&format!("outil:ecrire {x} outil:ecrire {y} coucou"))
        .await;
    c.expect("garde-fou", |v| {
        v["type"] == "message" && v["message"]["authorKind"] == "system"
    })
    .await;
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Binome"),
        ["Les agents ont échangé 3 messages sans toi : écris un message pour les relancer."]
    );
    // Trois messages d'agents ont été remis à d'autres agents, en tout.
    let relayed: Vec<String> = ["Assistant", "Critique", "Rédacteur"]
        .iter()
        .flat_map(|who| e.prompts_of(who).concat())
        .filter(|block| {
            block.starts_with('[')
                && ["] Assistant : ", "] Critique : ", "] Rédacteur : "]
                    .iter()
                    .any(|p| block.contains(p))
        })
        .collect();
    assert_eq!(relayed.len(), 3, "{relayed:?}");
    assert!(relayed.contains(&format!("[#Revue] Assistant : outil:ecrire {y} coucou")));
    assert!(relayed.contains(&"[#Texte] Critique : coucou".to_string()));
}

#[tokio::test]
async fn attached_context_reaches_the_agent_and_is_kept_with_the_message() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let context = json!([
        { "id": "n1", "kind": "note", "title": "Idée", "text": "Un texte\nsur deux lignes" },
        { "id": "c1", "kind": "canvas", "title": "Plan", "text": "Autre" }
    ]);
    c.send(json!({ "type": "say", "channel": "fil", "text": "question", "context": context }))
        .await;
    let sent = c
        .expect("message diffusé", |v| {
            v["type"] == "message" && v["message"]["authorKind"] == "human"
        })
        .await;
    assert_eq!(sent["message"]["context"], context);
    let reply = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(
        reply["message"]["text"],
        "Reçu : question [modèle rapide] Contexte : 2 élément(s)"
    );
    assert_eq!(reply["message"]["context"], json!([]));

    assert_eq!(
        e.prompts_of("Assistant")[0][1],
        "[fil] Maître : question\n\nContexte joint :\n- note « Idée » (n1) :\nUn texte\nsur deux lignes\n- canvas « Plan » (c1) :\nAutre"
    );
    // Conservé dans le journal.
    let late = e.join("Tardif").await;
    assert_eq!(messages(&late.history)[0]["context"], context);
    assert_eq!(messages(&late.history)[1]["context"], json!([]));

    // Sans contexte joint, un message n'en a pas.
    c.say("simple").await;
    c.expect("réponse suivante", |v| {
        v["type"] == "message" && v["message"]["text"] == "Reçu : simple [modèle rapide]"
    })
    .await;
    assert_eq!(e.prompts_of("Assistant")[1], ["[fil] Maître : simple"]);
}

#[tokio::test]
async fn context_can_be_attached_in_a_private_channel() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let channel = c.open_channel(Some("Revue"), &["a2"]).await;
    c.send(json!({
        "type": "say", "channel": channel["id"], "text": "regarde",
        "context": [{ "id": "d1", "kind": "document", "title": "Notes", "text": "abc" }]
    }))
    .await;
    c.expect("réponse", is_message("Critique", "done")).await;
    assert_eq!(
        e.prompts_of("Critique")[0][1],
        "[#Revue] Maître : regarde\n\nContexte joint :\n- document « Notes » (d1) :\nabc"
    );
}

// --- La route MCP -----------------------------------------------------------

fn http() -> reqwest::Client {
    // Un vrai moteur de conteneurs prend son temps (chat/maitre.rs).
    let vrai = std::env::var_os("BINOME_ESSAI_MOTEUR").is_some();
    reqwest::Client::builder()
        .timeout(Duration::from_secs(if vrai { 150 } else { 20 }))
        .build()
        .unwrap()
}

impl Env {
    fn mcp_url(&self, agent: &str) -> String {
        format!(
            "http://{}/api/projects/{}/mcp?agent={agent}",
            self.host, self.project
        )
    }

    /// Un message JSON-RPC au serveur MCP de `agent` ; la réponse JSON.
    async fn rpc(&self, agent: &str, body: Value) -> Value {
        let res = http()
            .post(self.mcp_url(agent))
            .header("x-binome-token", TOKEN)
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200, "{body}");
        res.json().await.unwrap()
    }

    /// Appelle un outil : le texte du résultat et `isError`.
    async fn tool(&self, agent: &str, name: &str, arguments: Value) -> (String, bool) {
        let answer = self
            .rpc(
                agent,
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                        "params": { "name": name, "arguments": arguments } }),
            )
            .await;
        let result = &answer["result"];
        assert_eq!(result["content"][0]["type"], "text", "{answer}");
        (
            result["content"][0]["text"].as_str().unwrap().to_string(),
            result["isError"].as_bool().unwrap(),
        )
    }
}

#[tokio::test]
async fn the_mcp_route_needs_a_token_a_known_project_and_a_known_agent() {
    let e = env(two_agents()).await;
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
    let post = |url: String, token: Option<&'static str>| {
        let ping = ping.clone();
        async move {
            let mut req = http().post(url).body(ping);
            if let Some(t) = token {
                req = req.header("x-binome-token", t);
            }
            req.send().await.unwrap().status().as_u16()
        }
    };
    assert_eq!(post(e.mcp_url("a1"), None).await, 401);
    assert_eq!(post(e.mcp_url("a1"), Some("mauvais")).await, 401);
    assert_eq!(post(e.mcp_url("a1"), Some(TOKEN)).await, 200);
    assert_eq!(post(e.mcp_url("a2"), Some(TOKEN)).await, 200);
    assert_eq!(post(e.mcp_url("fantome"), Some(TOKEN)).await, 404);
    assert_eq!(post(e.mcp_url(""), Some(TOKEN)).await, 404);
    let no_agent = format!("http://{}/api/projects/{}/mcp", e.host, e.project);
    assert_eq!(post(no_agent, Some(TOKEN)).await, 404);
    let no_project = format!("http://{}/api/projects/inexistant/mcp?agent=a1", e.host);
    assert_eq!(post(no_project, Some(TOKEN)).await, 404);
    // Le jeton peut aussi venir de l'adresse, comme pour le reste de l'API.
    let by_query = format!("{}&token={TOKEN}", e.mcp_url("a1"));
    assert_eq!(post(by_query, None).await, 200);
    // Un agent retiré du projet n'a plus de serveur MCP.
    e.set_agents(vec![agent("a2", "Critique")]).await;
    assert_eq!(post(e.mcp_url("a1"), Some(TOKEN)).await, 404);
}

#[tokio::test]
async fn the_mcp_server_speaks_json_rpc() {
    let e = env(two_agents()).await;
    // Une notification n'a pas de réponse : 202 sans corps.
    let res = http()
        .post(e.mcp_url("a1"))
        .header("x-binome-token", TOKEN)
        .body(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 202);
    assert_eq!(res.text().await.unwrap(), "");
    // Même une notification d'une méthode inconnue.
    let res = http()
        .post(e.mcp_url("a1"))
        .header("x-binome-token", TOKEN)
        .body(json!({ "jsonrpc": "2.0", "method": "bidule" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 202);

    let init = e
        .rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": 7, "method": "initialize",
                    "params": { "protocolVersion": "2025-03-26", "capabilities": {},
                                "clientInfo": { "name": "t", "version": "1" } } }),
        )
        .await;
    assert_eq!(init["jsonrpc"], "2.0");
    assert_eq!(init["id"], 7);
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init["result"]["capabilities"], json!({ "tools": {} }));
    assert_eq!(init["result"]["serverInfo"]["name"], "binome");
    assert!(
        !init["result"]["serverInfo"]["version"]
            .as_str()
            .unwrap()
            .is_empty()
    );
    let default = e
        .rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": "x", "method": "initialize" }),
        )
        .await;
    assert_eq!(default["id"], "x", "l'identifiant est rendu tel quel");
    assert_eq!(default["result"]["protocolVersion"], "2025-06-18");

    let ping = e
        .rpc("a1", json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }))
        .await;
    assert_eq!(ping, json!({ "jsonrpc": "2.0", "id": 2, "result": {} }));

    let unknown = e
        .rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }),
        )
        .await;
    assert_eq!(unknown["id"], 3);
    assert_eq!(unknown["error"]["code"], -32601);
    assert!(unknown.get("result").is_none());

    let list = e
        .rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }),
        )
        .await;
    let names: Vec<_> = list["result"]["tools"]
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
            "relire_dictee",
            "lister_canaux",
            "lister_agents",
            "lister_dossiers",
            "lister_canevas",
            "lire_canevas",
            "ajouter_note",
            "modifier_element",
            "supprimer_element",
            "creer_sous_canevas",
            "creer_cadre",
            "modifier_cadre",
            "ranger",
            "creer_carte",
            "modifier_carte",
            "lire_carte",
            "erreurs_carte",
            "historique_carte",
            "revenir_carte",
            "backend_carte",
            "finir_tache",
            "lister_modeles",
            "lire_modele",
            "enregistrer_modele",
            "guide_echanges",
            "publier_evenement",
            "lire_evenements",
            "lister_sujets",
            "appeler_carte",
            "observer_element",
            "ne_plus_observer",
            "lister_observations",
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
            "remettre_donnees",
            "creer_sous_agent",
            "tuer_sous_agent"
        ]
    );
    assert_eq!(
        list["result"]["tools"][1]["inputSchema"]["required"],
        json!(["agents", "texte"])
    );

    // Un outil inconnu ou une requête sans nom sont des erreurs de protocole.
    let call = |params: Value| {
        e.rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": params }),
        )
    };
    assert_eq!(
        call(json!({ "name": "inconnu" })).await["error"]["code"],
        -32602
    );
    assert_eq!(call(json!({})).await["error"]["code"], -32602);

    // Du JSON invalide, ou qui n'est pas un objet.
    let res = http()
        .post(e.mcp_url("a1"))
        .header("x-binome-token", TOKEN)
        .body("{pas du json")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32700);
    assert_eq!(body["id"], Value::Null);
    let array = e.rpc("a1", json!([1, 2])).await;
    assert_eq!(array["error"]["code"], -32600);
    // Une réponse (sans méthode) venue du client n'attend rien en retour.
    let res = http()
        .post(e.mcp_url("a1"))
        .header("x-binome-token", TOKEN)
        .body(json!({ "jsonrpc": "2.0", "result": {} }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 202);
    let no_method = e
        .rpc("a1", json!({ "jsonrpc": "2.0", "id": 9, "params": {} }))
        .await;
    assert_eq!(no_method["error"]["code"], -32600);
    assert_eq!(no_method["id"], 9);
}

#[tokio::test]
async fn the_write_tool_publishes_as_the_agent_and_checks_membership() {
    let e = env(three_agents()).await;
    let mut c = e.join("Maître").await;
    // Publier dans le fil, sans mention : personne n'est réveillé.
    let (text, error) = e
        .tool(
            "a1",
            "ecrire",
            json!({ "canal": "fil", "texte": "bonjour le fil" }),
        )
        .await;
    assert_eq!((text.as_str(), error), ("Message publié dans fil.", false));
    let sent = c
        .expect("diffusé", |v| {
            v["type"] == "message" && v["message"]["authorName"] == "Assistant"
        })
        .await;
    assert_eq!(sent["message"]["authorId"], "a1");
    assert_eq!(sent["message"]["authorKind"], "agent");
    assert_eq!(sent["message"]["channel"], "fil");
    assert_eq!(sent["message"]["status"], "done");
    assert_eq!(sent["message"]["text"], "bonjour le fil");
    // « FIL » vaut « fil ».
    let (_, error) = e
        .tool(
            "a1",
            "ecrire",
            json!({ "canal": " FIL ", "texte": "encore" }),
        )
        .await;
    assert!(!error);

    // Dans un canal : par le nom (casse ignorée) ou par l'id.
    let channel = c.open_channel(Some("Revue"), &["a1", "a2"]).await;
    let id = channel["id"].as_str().unwrap();
    limit_relays(&e, 1);
    for reference in ["revue", id] {
        let (text, error) = e
            .tool(
                "a1",
                "ecrire",
                json!({ "canal": reference, "texte": "salut" }),
            )
            .await;
        assert_eq!(
            (text.as_str(), error),
            ("Message publié dans Revue.", false)
        );
    }
    c.expect("message de l'agent dans le canal", |v| {
        v["type"] == "message"
            && v["message"]["channel"] == id
            && v["message"]["authorName"] == "Assistant"
    })
    .await;

    // Refus : non-membre, canal inconnu, texte ou argument manquant.
    let other = c.open_channel(Some("Privé"), &["a2", "a3"]).await;
    let (text, error) = e
        .tool(
            "a1",
            "ecrire",
            json!({ "canal": other["id"], "texte": "intrus" }),
        )
        .await;
    assert!(error);
    assert_eq!(text, "Tu n'es pas membre du canal « Privé ».");
    let (text, error) = e
        .tool(
            "a1",
            "ecrire",
            json!({ "canal": "Privé", "texte": "intrus" }),
        )
        .await;
    assert!(error, "{text}");
    let (text, error) = e
        .tool(
            "a1",
            "ecrire",
            json!({ "canal": "nulle part", "texte": "x" }),
        )
        .await;
    assert!(error);
    assert!(
        text.starts_with("Canal introuvable : « nulle part »"),
        "{text}"
    );
    let (text, error) = e
        .tool("a1", "ecrire", json!({ "canal": "fil", "texte": "   " }))
        .await;
    assert!(error);
    assert_eq!(text, "Le texte du message est vide.");
    let (text, error) = e.tool("a1", "ecrire", json!({ "canal": "fil" })).await;
    assert!(error);
    assert!(text.contains("texte"), "{text}");
    let (text, error) = e.tool("a1", "ecrire", json!({ "texte": "x" })).await;
    assert!(error);
    assert!(text.contains("canal"), "{text}");
    let (_, error) = e
        .tool("a1", "ecrire", json!({ "canal": 3, "texte": "x" }))
        .await;
    assert!(error);
    let h = e.quiet().await;
    assert!(in_channel(&h, other["id"].as_str().unwrap()).is_empty());
}

#[tokio::test]
async fn the_open_channel_tool_creates_or_reuses_a_channel() {
    let e = env(three_agents()).await;
    limit_relays(&e, 1);
    let mut c = e.join("Maître").await;
    let (name, error) = e
        .tool(
            "a1",
            "ouvrir_canal",
            json!({ "agents": ["critique"], "texte": "premier", "nom": "Revue" }),
        )
        .await;
    assert_eq!((name.as_str(), error), ("Revue", false));
    let announced = c.expect("canal annoncé", |v| v["type"] == "channel").await;
    assert_eq!(announced["channel"]["members"], json!(["a1", "a2"]));
    assert_eq!(announced["channel"]["createdBy"], "a1");
    let id = announced["channel"]["id"].as_str().unwrap().to_string();
    c.expect("premier message", |v| {
        v["type"] == "message"
            && v["message"]["channel"] == id.as_str()
            && v["message"]["text"] == "premier"
            && v["message"]["authorId"] == "a1"
    })
    .await;

    // Mêmes membres (dans un autre ordre, avec soi-même et un doublon) : le canal est réutilisé.
    let (again, error) = e
        .tool(
            "a1",
            "ouvrir_canal",
            json!({ "agents": ["Critique", "assistant", "CRITIQUE"], "texte": "second", "nom": "Autre" }),
        )
        .await;
    assert_eq!((again.as_str(), error), ("Revue", false));
    c.expect("second message dans le même canal", |v| {
        v["type"] == "message"
            && v["message"]["channel"] == id.as_str()
            && v["message"]["text"] == "second"
    })
    .await;
    // Critique, lui, retrouve le même canal en nommant l'agent qui l'a ouvert.
    let (from_critique, _) = e
        .tool(
            "a2",
            "ouvrir_canal",
            json!({ "agents": ["Assistant"], "texte": "retour" }),
        )
        .await;
    assert_eq!(from_critique, "Revue");

    // Un nom pris par un autre canal est numéroté ; sans nom, les membres s'enchaînent.
    let (taken, _) = e
        .tool(
            "a1",
            "ouvrir_canal",
            json!({ "agents": ["Rédacteur"], "texte": "trio", "nom": "REVUE" }),
        )
        .await;
    assert_eq!(taken, "REVUE 2");
    let (trio, _) = e
        .tool(
            "a1",
            "ouvrir_canal",
            json!({ "agents": ["Critique", "Rédacteur"], "texte": "tous" }),
        )
        .await;
    assert_eq!(trio, "Assistant · Critique · Rédacteur");

    // Refus.
    for (arguments, expected) in [
        (
            json!({ "agents": ["Fantôme"], "texte": "x" }),
            "Agent inconnu : « Fantôme ». Utilise lister_agents pour connaître les noms.",
        ),
        (
            json!({ "agents": [], "texte": "x" }),
            "Nomme au moins un autre agent que toi.",
        ),
        (
            json!({ "agents": ["Assistant"], "texte": "x" }),
            "Nomme au moins un autre agent que toi.",
        ),
        (
            json!({ "agents": ["Critique"], "texte": " " }),
            "Le texte du message est vide.",
        ),
    ] {
        let (text, error) = e.tool("a1", "ouvrir_canal", arguments.clone()).await;
        assert!(error, "{arguments}");
        assert_eq!(text, expected, "{arguments}");
    }
    for arguments in [
        json!({ "texte": "x" }),
        json!({ "agents": "Critique", "texte": "x" }),
        json!({ "agents": [3], "texte": "x" }),
        json!({ "agents": ["Critique"] }),
    ] {
        let (text, error) = e.tool("a1", "ouvrir_canal", arguments.clone()).await;
        assert!(error, "{arguments} : {text}");
    }
    let channels = e.history().await["channels"].as_array().unwrap().len();
    assert_eq!(channels, 3, "les refus n'ont rien créé");
}

#[tokio::test]
async fn the_read_tool_returns_the_latest_messages_of_a_channel() {
    let e = env(three_agents()).await;
    for text in ["un", "deux", "trois"] {
        e.tool("a1", "ecrire", json!({ "canal": "fil", "texte": text }))
            .await;
    }
    let (all, error) = e.tool("a2", "lire_canal", json!({ "canal": "fil" })).await;
    assert!(!error);
    let tails: Vec<_> = all.lines().map(|l| after_clock(l).unwrap()).collect();
    assert_eq!(
        tails,
        ["Assistant : un", "Assistant : deux", "Assistant : trois"]
    );
    let (two, _) = e
        .tool("a2", "lire_canal", json!({ "canal": "FIL", "nombre": 2 }))
        .await;
    let tails: Vec<_> = two.lines().map(|l| after_clock(l).unwrap()).collect();
    assert_eq!(tails, ["Assistant : deux", "Assistant : trois"]);
    let (one, _) = e
        .tool("a2", "lire_canal", json!({ "canal": "fil", "nombre": 0 }))
        .await;
    assert_eq!(one.lines().count(), 1, "au moins un message");

    // Au plus 100, vingt par défaut.
    for i in 0..110 {
        e.tool(
            "a1",
            "ecrire",
            json!({ "canal": "fil", "texte": format!("m{i}") }),
        )
        .await;
    }
    let (default, _) = e.tool("a2", "lire_canal", json!({ "canal": "fil" })).await;
    assert_eq!(default.lines().count(), 20);
    assert!(
        default
            .lines()
            .last()
            .unwrap()
            .ends_with("Assistant : m109")
    );
    let (most, _) = e
        .tool("a2", "lire_canal", json!({ "canal": "fil", "nombre": 500 }))
        .await;
    assert_eq!(most.lines().count(), 100);
    assert!(most.lines().next().unwrap().ends_with("Assistant : m10"));

    // Un canal vide, un canal inconnu, un canal dont on n'est pas membre.
    let mut c = e.join("Maître").await;
    let channel = c.open_channel(Some("Privé"), &["a2", "a3"]).await;
    let (empty, error) = e
        .tool("a2", "lire_canal", json!({ "canal": channel["id"] }))
        .await;
    assert_eq!((empty.as_str(), error), ("(aucun message)", false));
    let (text, error) = e
        .tool("a1", "lire_canal", json!({ "canal": "Privé" }))
        .await;
    assert!(error);
    assert_eq!(text, "Tu n'es pas membre du canal « Privé ».");
    let (_, error) = e.tool("a1", "lire_canal", json!({ "canal": "rien" })).await;
    assert!(error);
    let (_, error) = e.tool("a1", "lire_canal", json!({})).await;
    assert!(error);
    let (_, error) = e
        .tool(
            "a1",
            "lire_canal",
            json!({ "canal": "fil", "nombre": "beaucoup" }),
        )
        .await;
    assert!(error);
}

#[tokio::test]
async fn an_agent_sees_who_is_busy_and_who_is_free() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("sois lent").await;
    c.expect("au travail", |v| v["type"] == "chunk").await;
    let (agents, _) = e.tool("a2", "lister_agents", json!({})).await;
    assert!(
        agents.starts_with("- Assistant : harness opencode, modèle par défaut, au travail\n"),
        "{agents}"
    );
    // Son tour fini, il est de nouveau libre.
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    e.quiet().await;
    let (agents, _) = e.tool("a2", "lister_agents", json!({})).await;
    assert!(
        agents.starts_with("- Assistant : harness opencode, modèle par défaut, libre\n"),
        "{agents}"
    );
}

#[tokio::test]
async fn the_list_tools_show_what_the_agent_can_reach() {
    let mut fort = agent("a2", "Critique");
    fort["model"] = json!("fort");
    let e = env(vec![
        agent("a1", "Assistant"),
        fort,
        agent("a3", "Rédacteur"),
    ])
    .await;
    let mut c = e.join("Maître").await;
    let (agents, error) = e.tool("a2", "lister_agents", json!({})).await;
    assert!(!error);
    assert_eq!(
        agents,
        "- Assistant : harness opencode, modèle par défaut, libre\n- Critique : harness opencode, fort (toi)\n- Rédacteur : harness opencode, modèle par défaut, libre"
    );

    let (alone, _) = e.tool("a1", "lister_canaux", json!({})).await;
    assert_eq!(
        alone,
        "- fil : le fil commun, avec l'humain et tous les agents"
    );
    let duo = c.open_channel(Some("Duo"), &["a2", "a3"]).await;
    let all = c.open_channel(None, &["a1", "a2", "a3"]).await;
    let (a2, _) = e.tool("a2", "lister_canaux", json!({})).await;
    assert_eq!(
        a2,
        format!(
            "- fil : le fil commun, avec l'humain et tous les agents\n- Duo (id {}) : Critique, Rédacteur\n- Assistant · Critique · Rédacteur (id {}) : Assistant, Critique, Rédacteur",
            duo["id"].as_str().unwrap(),
            all["id"].as_str().unwrap()
        )
    );
    // Assistant n'est pas dans « Duo ».
    let (a1, _) = e.tool("a1", "lister_canaux", json!({})).await;
    assert!(!a1.contains("Duo"), "{a1}");
    assert!(a1.contains("Assistant · Critique · Rédacteur"));
    // Un agent retiré n'a plus rien à lister.
    e.set_agents(vec![agent("a2", "Critique")]).await;
    assert_eq!(
        e.tool_status("a1", "lister_canaux").await,
        404,
        "plus de serveur MCP pour lui"
    );
}

impl Env {
    async fn tool_status(&self, agent: &str, name: &str) -> u16 {
        http()
            .post(self.mcp_url(agent))
            .header("x-binome-token", TOKEN)
            .body(
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                        "params": { "name": name, "arguments": {} } })
                .to_string(),
            )
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    }
}

// --- Le pont stdio ----------------------------------------------------------

/// Échéance de chaque attente : un pont qui bloque doit faire échouer le test vite.
async fn within<T>(fut: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), fut)
        .await
        .expect("délai dépassé")
}

/// Fait passer `input` (des lignes) par `mcp_bridge` et rend les lignes écrites.
async fn bridge(url: &str, token: &str, input: &str) -> Vec<Value> {
    let mut out: Vec<u8> = Vec::new();
    within(binome_server::mcp_bridge(
        input.as_bytes(),
        &mut out,
        url,
        token,
    ))
    .await
    .unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[tokio::test]
async fn the_bridge_relays_each_line_and_writes_the_answers() {
    let e = env(two_agents()).await;
    let url = e.mcp_url("a1");
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }).to_string(),
        String::new(),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
        "   ".to_string(),
        json!({ "jsonrpc": "2.0", "id": "deux", "method": "tools/call",
                "params": { "name": "lister_agents", "arguments": {} } })
        .to_string(),
        "pas du json".to_string(),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "inconnue" }).to_string(),
    ]
    .join("\n");
    let answers = bridge(&url, TOKEN, &input).await;
    // Une ligne par réponse, dans l'ordre ; ni la notification ni les lignes vides n'en ont.
    assert_eq!(answers.len(), 4, "{answers:?}");
    assert_eq!(answers[0]["id"], 1);
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], "binome");
    assert_eq!(answers[1]["id"], "deux");
    assert!(
        answers[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Assistant : harness opencode, modèle par défaut (toi)")
    );
    assert_eq!(answers[2]["error"]["code"], -32700);
    assert_eq!(answers[3]["id"], 4);
    assert_eq!(answers[3]["error"]["code"], -32601);

    // Une entrée vide, ou sans retour à la ligne final : rien d'étonnant.
    assert!(bridge(&url, TOKEN, "").await.is_empty());
    let last = json!({ "jsonrpc": "2.0", "id": 8, "method": "ping" }).to_string();
    assert_eq!(bridge(&url, TOKEN, &last).await[0]["id"], 8);
}

#[tokio::test]
async fn the_bridge_turns_http_failures_into_json_rpc_errors() {
    let e = env(two_agents()).await;
    let request = json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" }).to_string();
    let notification =
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
    let input = format!("{request}\n{notification}\n{request}");

    // Mauvais jeton, agent inconnu : une erreur -32603 par requête, rien pour la notification.
    for (url, token, reason) in [
        (e.mcp_url("a1"), "mauvais", "401"),
        (e.mcp_url("fantome"), TOKEN, "404"),
    ] {
        let answers = bridge(&url, token, &input).await;
        assert_eq!(answers.len(), 2, "{answers:?}");
        for answer in &answers {
            assert_eq!(answer["id"], 5);
            assert_eq!(answer["error"]["code"], -32603);
            assert!(
                answer["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(reason),
                "{answer}"
            );
        }
    }

    // Moteur arrêté : même chose.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/api/projects/x/mcp?agent=a1",
        closed.local_addr().unwrap()
    );
    drop(closed);
    let answers = bridge(&url, TOKEN, &input).await;
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0]["error"]["code"], -32603);
    assert_eq!(answers[0]["id"], 5);
}

/// Le pont dans son propre processus, ses entrées et ses sorties.
struct BridgeProcess {
    child: tokio::process::Child,
    stdin: Option<tokio::process::ChildStdin>,
    stdout: tokio::io::BufReader<tokio::process::ChildStdout>,
    /// Le dossier du script, pour le pont lancé par Node.
    _dir: Option<tempfile::TempDir>,
}

impl BridgeProcess {
    fn spawn(url: &str, token: &str) -> Self {
        let mut child = tokio::process::Command::new(binome_bin())
            .args(["mcp", "--url", url, "--token", token])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = tokio::io::BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            _dir: None,
        }
    }

    async fn send(&mut self, msg: &Value) {
        use tokio::io::AsyncWriteExt;
        let stdin = self.stdin.as_mut().unwrap();
        stdin
            .write_all(format!("{msg}\n").as_bytes())
            .await
            .unwrap();
        stdin.flush().await.unwrap();
    }

    async fn line(&mut self) -> Value {
        use tokio::io::AsyncBufReadExt;
        let mut line = String::new();
        let n = within(self.stdout.read_line(&mut line)).await.unwrap();
        assert!(n > 0, "le pont s'est arrêté");
        serde_json::from_str(&line).unwrap()
    }
}

#[tokio::test]
async fn the_binome_mcp_command_bridges_stdio_to_the_engine() {
    let e = env(two_agents()).await;
    let mut p = BridgeProcess::spawn(&e.mcp_url("a2"), TOKEN);
    p.send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": { "protocolVersion": "2025-06-18" } }))
        .await;
    let init = p.line().await;
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "binome");
    // Une notification ne produit aucune ligne : la suivante est la réponse à l'appel d'outil.
    p.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await;
    p.send(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                    "params": { "name": "ecrire",
                                "arguments": { "canal": "fil", "texte": "par le pont" } } }))
        .await;
    let call = p.line().await;
    assert_eq!(call["id"], 2);
    assert_eq!(call["result"]["isError"], false);
    assert_eq!(
        call["result"]["content"][0]["text"],
        "Message publié dans fil."
    );
    let h = e.history().await;
    assert!(in_channel(&h, "fil").contains(&("Critique".to_string(), "par le pont".to_string())));

    // À la fin de l'entrée, le pont se termine.
    p.stdin = None;
    let status = within(p.child.wait()).await.unwrap();
    assert!(status.success());

    // Un mauvais jeton donne une erreur JSON-RPC, pas un arrêt.
    let mut bad = BridgeProcess::spawn(&e.mcp_url("a2"), "mauvais");
    bad.send(&json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }))
        .await;
    let answer = bad.line().await;
    assert_eq!(answer["id"], 3);
    assert_eq!(answer["error"]["code"], -32603);
}

#[tokio::test]
async fn the_agents_reach_the_engine_on_its_real_port() {
    // Le port est celui que `serve` a vraiment ouvert (ici, choisi par le
    // système) : l'agent qui appelle un outil le prouve.
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("outil:agents").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(
        done["message"]["text"]
            .as_str()
            .unwrap()
            .contains("- Critique : harness opencode"),
        "{done}"
    );
    assert_eq!(e.state.mcp_command().as_deref(), Some(binome_bin()));
}

#[tokio::test]
async fn without_a_mcp_command_agents_get_no_tools() {
    let e = env(two_agents()).await;
    assert_eq!(e.state.mcp_command(), None);
    let mut c = e.join("Maître").await;
    c.say("outil:agents").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Outil : aucun serveur MCP");
    // Et la consigne n'en parle pas.
    assert!(
        !e.prompts_of("Assistant")[0][0].contains("outils MCP"),
        "{:?}",
        e.prompts_of("Assistant")
    );
}

// --- Les agents dans des conteneurs ----------------------------------------

impl Env {
    /// Les appels au faux moteur de conteneurs : `<nom> <arguments>`.
    fn engine_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.bin.path().join("moteur.log"))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    fn engine_calls_starting(&self, prefix: &str) -> Vec<String> {
        self.engine_calls()
            .into_iter()
            .filter(|l| l.starts_with(prefix))
            .collect()
    }

    /// Les `session/new` reçus par les faux harness, du plus ancien au plus récent.
    fn sessions(&self) -> Vec<Value> {
        // La poignée de main de détection ouvre aussi une session, dans le
        // dossier des projets : ce n'est pas celle d'un agent.
        let handshake = self.data.path().to_str().unwrap().to_string();
        let mut files: Vec<_> = std::fs::read_dir(self.bin.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|f| f.file_name().to_string_lossy().starts_with("session-"))
            .collect();
        files.sort_by_key(|f| f.metadata().and_then(|m| m.created()).ok());
        files
            .iter()
            .flat_map(|f| {
                std::fs::read_to_string(f.path())
                    .unwrap()
                    .lines()
                    .map(|l| serde_json::from_str::<Value>(l).unwrap())
                    .collect::<Vec<_>>()
            })
            .filter(|session| session["cwd"] != handshake.as_str())
            .collect()
    }

    /// Le dossier de travail du projet sur le PC, monté sur `/projet`.
    fn workspace(&self) -> PathBuf {
        self.data
            .path()
            .canonicalize()
            .unwrap()
            .join(&self.project)
            .join("espace-agents")
    }

    async fn wait_for_call(&self, what: &str, prefix: &str) -> String {
        for _ in 0..100 {
            if let Some(call) = self.engine_calls_starting(prefix).pop() {
                return call;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what} : {:#?}", self.engine_calls());
    }
}

fn opencode_recipe() -> binome_agents::ContainerRecipe {
    binome_agents::catalog::agent("opencode")
        .unwrap()
        .container
        .unwrap()
}

fn node_is_installed() -> bool {
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok()
}

#[tokio::test]
async fn an_agent_answers_from_a_container_that_only_shares_its_workspace() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Reçu : bonjour [modèle rapide]");

    let tag = binome_agents::container::image_tag(
        "opencode",
        &opencode_recipe(),
        false,
        &Default::default(),
    );
    let calls = e.engine_calls();
    assert_eq!(calls.len(), 3, "{calls:#?}");
    assert_eq!(calls[0], format!("podman image inspect {tag}"));
    assert!(
        calls[1].starts_with(&format!("podman build -t {tag} -f ")),
        "{}",
        calls[1]
    );

    // La commande de lancement : aucun réseau (liste blanche par défaut), le
    // projet sur /projet, la copie de la configuration sur /root, les sockets
    // du proxy et des relais sur /run/binome, rien d'autre.
    let run: Vec<&str> = calls[2].split_whitespace().collect();
    assert_eq!(run[..2], ["podman", "run"]);
    assert!(run[2..6] == ["--rm", "-i", "--init", "--name"], "{run:?}");
    assert!(
        run[6].starts_with(&format!("binome-{}-a1-", e.project)),
        "nom du conteneur : {}",
        run[6]
    );
    // L'étiquette du projet et les limites par défaut (docs/securite.md).
    let label = format!("fr.binome.projet={}", e.project);
    let cpus = (std::thread::available_parallelism().map_or(1, |n| n.get()) / 2)
        .max(1)
        .to_string();
    let work = format!("{}:/projet", e.workspace().display());
    let home = format!(
        "{}:/root",
        e.data
            .path()
            .canonicalize()
            .unwrap()
            .join(".conteneurs/opencode/home")
            .display()
    );
    assert_eq!(
        run[7..19],
        [
            "--label",
            label.as_str(),
            "--network",
            "none",
            "--security-opt",
            "label=disable",
            "--cpus",
            cpus.as_str(),
            "--memory",
            "4096m",
            "-v",
            work.as_str(),
        ]
    );
    assert_eq!(run[19..22], ["-v", home.as_str(), "-v"]);
    assert!(run[22].ends_with(":/run/binome"), "{run:?}");
    assert_eq!(run[23..25], ["-w", "/projet"]);
    assert_eq!(
        run[run.len() - 4..],
        [tag.as_str(), "binome-relais", "opencode", "acp"]
    );
    assert!(e.workspace().is_dir());

    // Le harness voit /projet ; le pont MCP est celui de l'image ; la consigne
    // dit où il travaille.
    let sessions = e.sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["cwd"], "/projet");
    let server = &sessions[0]["mcpServers"][0];
    assert_eq!(server["name"], "binome");
    assert_eq!(server["command"], "binome-mcp");
    assert_eq!(server["env"], json!([]));
    assert_eq!(
        server["args"][0],
        format!("http://{}/api/projects/{}/mcp?agent=a1", e.host, e.project)
    );
    // Le jeton de l'agent n'ouvre que ses outils : ni ceux d'un autre, ni les
    // réglages, ni un terminal.
    let jeton = server["args"][1].as_str().unwrap();
    assert_ne!(jeton, TOKEN);
    let demander = async |methode: reqwest::Method, adresse: String| {
        let req = http()
            .request(methode, adresse)
            .header("x-binome-token", jeton);
        let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
        req.json(&ping).send().await.unwrap().status().as_u16()
    };
    let post = reqwest::Method::POST;
    assert_eq!(demander(post.clone(), e.mcp_url("a1")).await, 200);
    assert_eq!(demander(post.clone(), e.mcp_url("a2")).await, 401);
    for route in ["settings", "projects"] {
        let adresse = format!("http://{}/api/{route}", e.host);
        assert_eq!(
            demander(reqwest::Method::GET, adresse).await,
            401,
            "{route}"
        );
    }
    let instruction = &e.prompts_of("Assistant")[0][0];
    assert!(
        instruction.contains(
            " Tu travailles dans un conteneur où tu es root : tu peux installer des paquets et lancer des commandes. Seul /projet est partagé avec le PC de l'humain ; ce que tu mets ailleurs disparaît à la fin de la session. Le réseau du conteneur est filtré"
        ),
        "{instruction}"
    );
    assert!(
        instruction.contains("Tu as des outils MCP Binome"),
        "{instruction}"
    );
}

#[tokio::test]
async fn the_discovery_lists_the_container_engines() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["docker", "podman"]).await;
    let found: Value = reqwest::Client::new()
        .get(format!("http://{}/api/harnesses", e.host))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        found["containerRuntimes"],
        json!([
            { "kind": "podman", "path": e.bin.path().join("podman") },
            { "kind": "docker", "path": e.bin.path().join("docker") },
        ])
    );
}

#[tokio::test]
async fn the_image_of_a_harness_is_built_only_once() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    // Les réponses se mentionnent : on coupe leurs échanges au plus tôt.
    limit_relays(&e, 1);
    let mut c = e.join("Maître").await;
    // Les deux agents démarrent ensemble : une seule construction.
    c.say("@tous salut").await;
    e.wait_history("deux réponses", |h| {
        !texts(h, "Assistant").is_empty() && !texts(h, "Critique").is_empty()
    })
    .await;
    e.quiet().await;
    assert_eq!(e.engine_calls_starting("podman build").len(), 1);
    assert_eq!(e.engine_calls_starting("podman run").len(), 2);

    // Un agent relancé retrouve l'image.
    let mut changed = agent("a1", "Assistant");
    changed["model"] = json!("fort");
    e.set_agents(vec![changed, agent("a2", "Critique")]).await;
    c.say("@Assistant encore").await;
    let h = e
        .wait_history("nouvelle réponse", |h| {
            texts(h, "Assistant")
                .iter()
                .any(|t| t.contains("encore") && t.contains("[modèle fort]"))
        })
        .await;
    assert!(!messages(&h).is_empty());
    e.quiet().await;
    assert_eq!(e.engine_calls_starting("podman build").len(), 1);
    assert_eq!(e.engine_calls_starting("podman run").len(), 3);
}

#[tokio::test]
async fn the_container_is_removed_when_its_session_ends() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(e.engine_calls_starting("podman rm").is_empty());
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    let name = run.split_whitespace().nth(6).unwrap().to_string();

    // L'agent est retiré du projet : sa session s'arrête, son conteneur part.
    e.set_agents(vec![agent("a2", "Critique")]).await;
    let removed = e.wait_for_call("conteneur retiré", "podman rm").await;
    assert_eq!(removed, format!("podman rm -f {name}"));
}

impl Env {
    /// Le serveur n'offre plus que `milliemes` de cœur, pour tous.
    fn offrir(&self, milliemes: u32) {
        let machine = binome_machines::Machine {
            coeurs: binome_machines::Coeurs::milliemes(milliemes),
            memoire_mo: 100_000,
            gpu: false,
            allumee: true,
            plafonds: Default::default(),
            projets: Some([self.project.clone()].into()),
        };
        let places = self.state.agents().places();
        places
            .regler_machine(binome_machines::SERVEUR, machine)
            .unwrap();
    }
}

/// Sans place, un agent attend, dit pourquoi, et part dès qu'une se libère.
/// Un agent au repos n'en occupe pas : il reprend la sienne à son tour suivant.
#[tokio::test]
async fn an_agent_waits_for_room_on_the_machine() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.offrir(500);
    let raison = "En attente d'une place : « serveur » n'a plus que 0 cœurs libres, il en faut 0,5";
    let attend = |id: &'static str| {
        move |v: &Value| v["type"] == "agentState" && v["agentId"] == id && v["detail"] == raison
    };
    let mut c = e.join("Maître").await;
    c.say("lent").await;
    c.expect("le premier travaille", is_message("Assistant", "streaming"))
        .await;
    c.say("@Critique, un avis ?").await;
    c.expect("le second attend", attend("a2")).await;
    assert_eq!(e.engine_calls_starting("podman run").len(), 1);

    // Le premier a fini : sa place sert au second, sans fermer sa session.
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    c.expect("réponse du second", is_message("Critique", "done"))
        .await;
    assert_eq!(e.engine_calls_starting("podman run").len(), 2);

    // Session déjà ouverte : il attend aussi avant de reprendre.
    c.say("@Critique, lent").await;
    c.expect("le second travaille", is_message("Critique", "streaming"))
        .await;
    c.say("@Assistant, bonjour").await;
    c.expect("le premier attend", attend("a1")).await;
    c.send(json!({ "type": "stop", "agentId": "a2" })).await;
    c.expect("réponse du premier", is_message("Assistant", "done"))
        .await;
    assert_eq!(e.engine_calls_starting("podman run").len(), 2);

    // Son résumé de passation est un travail comme un autre.
    c.say("@Critique, lent").await;
    c.expect("le second travaille", is_message("Critique", "streaming"))
        .await;
    c.say("@Assistant /compacter").await;
    c.expect("le résumé attend", attend("a1")).await;
    c.send(json!({ "type": "stop", "agentId": "a2" })).await;
    c.expect("le résumé s'écrit", |v| {
        v["type"] == "agentState" && v["agentId"] == "a1" && v["detail"] == "Résumé de passation…"
    })
    .await;
}

/// Au lancement aussi, avant que quiconque ouvre les Réglages.
#[tokio::test]
async fn what_the_computer_offers_is_known_from_the_start() {
    let e = env(two_agents()).await;
    let mut reglages = e.state.store().settings().unwrap();
    reglages.machine_cores = binome_store::heritage::Limit::Fixed(1);
    e.state.store().save_settings(&reglages).unwrap();
    let search = Search {
        dirs: vec![],
        home: None,
        servers: Vec::new(),
    };
    let store = Store::open(e.data.path()).unwrap();
    let agents = Agents::with_search(store.root(), search);
    let relance = AppState::with_agents(store, TOKEN, agents);
    relance.init().await;
    let demande = serde_json::from_value(json!({
        "projet": e.project, "genre": "fil", "image": "image", "vie": "ouverte",
        "besoins": { "coeurs": 2, "memoire_mo": 100 },
    }))
    .unwrap();
    let refus = relance.agents().places().prendre(demande, |_| {}).await;
    assert!(refus.unwrap_err().contains("offre 1 cœurs"));
}

/// « Arrêter » vaut tout de suite, même pour un agent qui attend une place.
#[tokio::test]
async fn stopping_an_agent_that_waits_for_room_takes_effect_at_once() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.offrir(500);
    let attend = |v: &Value| {
        v["type"] == "agentState"
            && v["agentId"] == "a2"
            && v["detail"].as_str().unwrap_or("").starts_with("En attente")
    };
    let mut c = e.join("Maître").await;
    c.say("lent").await;
    c.expect("le premier travaille", is_message("Assistant", "streaming"))
        .await;
    c.say("@Critique, un avis ?").await;
    c.expect("le second attend", attend).await;
    // Arrêter l'autre ne le concerne pas : il attend toujours, puis part.
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    c.expect("le second répond", is_message("Critique", "done"))
        .await;

    let lancements = e.engine_calls_starting("podman run").len();
    c.say("@Assistant, lent").await;
    c.expect("le premier travaille", is_message("Assistant", "streaming"))
        .await;
    for message in ["@Critique, un avis ?", "@Critique /compacter"] {
        c.say(message).await;
        c.expect("le second attend", attend).await;
        c.send(json!({ "type": "stop", "agentId": "a2" })).await;
        c.expect("le second est au repos", is_state("a2", "idle"))
            .await;
    }
    let h = e.history().await;
    assert_eq!(h["agents"][0]["state"], "thinking", "le premier continue");
    let dits = texts(&h, "Binome").join("\n");
    assert!(!dits.contains("Attente"), "{dits}");
    assert!(dits.contains("Compactage de « Critique » annulé"), "{dits}");

    // Sans session non plus.
    e.set_agents(vec![agent("a1", "Assistant"), agent("a3", "Neuf")])
        .await;
    c.say("@Neuf, bonjour").await;
    c.expect("le troisième attend", |v| {
        v["type"] == "agentState"
            && v["agentId"] == "a3"
            && v["state"] == "starting"
            && v["detail"].as_str().unwrap_or("").starts_with("En attente")
    })
    .await;
    c.send(json!({ "type": "stop", "agentId": "a3" })).await;
    c.expect("le troisième est au repos", is_state("a3", "idle"))
        .await;
    assert_eq!(e.engine_calls_starting("podman run").len(), lancements);
}

#[tokio::test]
async fn offering_more_in_the_settings_serves_who_waits() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let regler = async |cores: Value| {
        let mut reglages = serde_json::to_value(e.state.store().settings().unwrap()).unwrap();
        reglages["machineCores"] = cores;
        let r = reqwest::Client::new()
            .put(format!("http://{}/api/settings", e.host))
            .header("x-binome-token", TOKEN)
            .json(&reglages)
            .send()
            .await
            .unwrap();
        r.status().as_u16()
    };
    assert_eq!(regler(json!(0)).await, 400);
    assert_eq!(regler(json!(1)).await, 200);
    e.recettes(json!({ "tester": { "commande": "echo fait > temoin" } }));
    let mut c = e.join("Maître").await;
    c.say("lent").await;
    c.expect("il travaille", is_message("Assistant", "streaming"))
        .await;
    // Un agent au travail compte 0,5 cœur, une recette 1.
    assert_eq!(e.recettes_api("POST", "/tester/lancer").await.0, 202);
    e.attendre_journal("tester", "« serveur » n'a plus que 0,5 cœurs libres")
        .await;
    assert!(!e.travail().join("temoin").exists());
    assert_eq!(regler(json!("none")).await, 200);
    e.attendre_execution("elle part", recettes::etat("reussie"))
        .await;
    assert!(e.travail().join("temoin").exists());
}

#[tokio::test]
async fn without_any_engine_the_automatic_choice_fails_clearly() {
    let e = env_container(two_agents(), ContainerPref::Auto, &[]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let message = "Aucun moteur de conteneurs trouvé : installe Podman (ou Docker), ou choisis « Sur le PC, sans conteneur » dans les Réglages.";
    assert_eq!(system_text(&mut c).await, message);
    let h = e.history().await;
    assert_eq!(h["agents"][0]["state"], "error");
    assert_eq!(h["agents"][0]["detail"], message);
    assert!(e.alive_pids().is_empty(), "rien n'a été lancé sur le PC");
}

#[tokio::test]
async fn a_named_engine_is_used_or_reported_missing() {
    let e = env_container(two_agents(), ContainerPref::Docker, &["podman", "docker"]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let calls = e.engine_calls();
    assert!(!calls.is_empty());
    assert!(calls.iter().all(|l| l.starts_with("docker ")), "{calls:#?}");

    let e = env_container(two_agents(), ContainerPref::Podman, &["docker"]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let text = system_text(&mut c).await;
    assert!(text.starts_with("Podman n'est pas installé"), "{text}");
    assert!(e.engine_calls().is_empty());
}

#[tokio::test]
async fn a_harness_without_a_container_recipe_says_so() {
    let e = env_container(vec![], ContainerPref::Auto, &["podman"]).await;
    // Un harness du catalogue qui n'a pas encore de recette : goose.
    let goose = e.bin.path().join("goose");
    std::fs::write(&goose, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&goose, std::fs::Permissions::from_mode(0o755)).unwrap();
    e.state.agents().scan_and_connect().await;
    e.set_agents(vec![
        json!({ "id": "a1", "name": "Assistant", "harness": "goose" }),
    ])
    .await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    assert_eq!(
        system_text(&mut c).await,
        "goose ne sait pas encore tourner en conteneur ; choisis « Sur le PC » dans les Réglages pour l'utiliser."
    );
    assert!(e.engine_calls().is_empty());
}

#[tokio::test]
async fn changing_the_container_setting_restarts_the_session() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("première réponse", is_message("Assistant", "done"))
        .await;
    assert_eq!(e.engine_calls_starting("podman run").len(), 1);

    let store = e.state.store();
    let mut settings = store.settings().unwrap();
    settings.containers = ContainerPref::Off;
    store.save_settings(&settings).unwrap();
    c.say("deux").await;
    c.expect("seconde réponse", |v| {
        is_message("Assistant", "done")(v)
            && v["message"]["text"]
                .as_str()
                .is_some_and(|t| t.contains("deux"))
    })
    .await;

    // Un second processus, sur le PC cette fois, avec sa propre consigne.
    assert_eq!(e.engine_calls_starting("podman run").len(), 1);
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert!(prompts[0][0].contains("dans un conteneur"));
    assert!(prompts[1][0].starts_with("Tu es l'agent « Assistant »"));
    assert!(!prompts[1][0].contains("conteneur"), "{}", prompts[1][0]);
    let sessions = e.sessions();
    assert_eq!(sessions[0]["cwd"], "/projet");
    assert_eq!(
        sessions[1]["cwd"],
        e.workspace().to_str().unwrap(),
        "sur le PC : le vrai dossier"
    );
    assert_eq!(
        sessions[1]["mcpServers"],
        json!([]),
        "sans pont MCP du PC ici"
    );
}

#[tokio::test]
async fn the_config_of_the_pc_is_copied_for_the_container_and_never_touched() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let pc = |rel: &str| e.home.path().join(rel);
    std::fs::create_dir_all(pc(".config/opencode")).unwrap();
    std::fs::create_dir_all(pc(".local/share/opencode")).unwrap();
    std::fs::create_dir_all(pc(".ssh")).unwrap();
    std::fs::write(
        pc(".config/opencode/opencode.json"),
        "{\"model\":\"local\"}",
    )
    .unwrap();
    std::fs::write(pc(".local/share/opencode/auth.json"), "{\"cle\":1}").unwrap();
    std::fs::write(pc(".ssh/id_ed25519"), "secret").unwrap();

    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;

    let copy = e.data.path().join(".conteneurs/opencode/home");
    assert_eq!(
        std::fs::read_to_string(copy.join(".config/opencode/opencode.json")).unwrap(),
        "{\"model\":\"local\"}"
    );
    assert_eq!(
        std::fs::read_to_string(copy.join(".local/share/opencode/auth.json")).unwrap(),
        "{\"cle\":1}"
    );
    assert!(
        !copy.join(".ssh").exists(),
        "seule la configuration du harness"
    );
    assert_eq!(
        std::fs::read_to_string(pc(".ssh/id_ed25519")).unwrap(),
        "secret"
    );
}

#[tokio::test]
async fn in_a_container_the_agent_reaches_the_engine_through_the_node_bridge() {
    if !node_is_installed() {
        eprintln!("node absent : test ignoré");
        return;
    }
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("outil:agents").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(
        done["message"]["text"],
        "Outil : - Assistant : harness opencode, modèle par défaut (toi)\n- Critique : harness opencode, modèle par défaut, libre"
    );
    c.say("outil:ecrire fil coucou").await;
    c.expect("réponse", |v| {
        is_message("Assistant", "done")(v)
            && v["message"]["text"] == "Outil : Message publié dans fil."
    })
    .await;
    let h = e.quiet().await;
    assert!(in_channel(&h, "fil").contains(&("Assistant".to_string(), "coucou".to_string())));
}

// --- Le pont Node de l'image ------------------------------------------------

impl BridgeProcess {
    /// Le pont de l'image, `binome-mcp.js`, lancé par Node.
    fn node(url: &str, token: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("binome-mcp.js");
        std::fs::write(&script, binome_agents::container::MCP_BRIDGE).unwrap();
        let mut child = tokio::process::Command::new("node")
            .arg(&script)
            .args([url, token])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = tokio::io::BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            _dir: Some(dir),
        }
    }

    /// Envoie du texte brut, tel quel (une ligne, ou pas du JSON).
    async fn send_raw(&mut self, text: &str) {
        use tokio::io::AsyncWriteExt;
        let stdin = self.stdin.as_mut().unwrap();
        stdin
            .write_all(format!("{text}\n").as_bytes())
            .await
            .unwrap();
        stdin.flush().await.unwrap();
    }
}

#[tokio::test]
async fn the_node_bridge_speaks_mcp_to_the_engine() {
    if !node_is_installed() {
        eprintln!("node absent : test ignoré");
        return;
    }
    let e = env(two_agents()).await;
    let mut p = BridgeProcess::node(&e.mcp_url("a2"), TOKEN);
    p.send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": { "protocolVersion": "2025-06-18" } }))
        .await;
    let init = p.line().await;
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "binome");

    // Une notification et les lignes vides ne produisent aucune réponse.
    p.send_raw("").await;
    p.send_raw("   ").await;
    p.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await;
    p.send(&json!({ "jsonrpc": "2.0", "id": "liste", "method": "tools/list" }))
        .await;
    let list = p.line().await;
    assert_eq!(list["id"], "liste");
    let names: Vec<&str> = list["result"]["tools"]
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
            "relire_dictee",
            "lister_canaux",
            "lister_agents",
            "lister_dossiers",
            "lister_canevas",
            "lire_canevas",
            "ajouter_note",
            "modifier_element",
            "supprimer_element",
            "creer_sous_canevas",
            "creer_cadre",
            "modifier_cadre",
            "ranger",
            "creer_carte",
            "modifier_carte",
            "lire_carte",
            "erreurs_carte",
            "historique_carte",
            "revenir_carte",
            "backend_carte",
            "finir_tache",
            "lister_modeles",
            "lire_modele",
            "enregistrer_modele",
            "guide_echanges",
            "publier_evenement",
            "lire_evenements",
            "lister_sujets",
            "appeler_carte",
            "observer_element",
            "ne_plus_observer",
            "lister_observations",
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
            "remettre_donnees",
            "creer_sous_agent",
            "tuer_sous_agent"
        ]
    );

    p.send(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                    "params": { "name": "ecrire",
                                "arguments": { "canal": "fil", "texte": "par Node" } } }))
        .await;
    let call = p.line().await;
    assert_eq!(call["id"], 2);
    assert_eq!(call["result"]["isError"], false);
    assert_eq!(
        call["result"]["content"][0]["text"],
        "Message publié dans fil."
    );
    assert!(
        in_channel(&e.history().await, "fil")
            .contains(&("Critique".to_string(), "par Node".to_string()))
    );

    // Une ligne illisible : l'erreur du moteur, pas un arrêt.
    p.send_raw("pas du json").await;
    assert_eq!(p.line().await["error"]["code"], -32700);
    p.send(&json!({ "jsonrpc": "2.0", "id": 4, "method": "inconnue" }))
        .await;
    let unknown = p.line().await;
    assert_eq!(unknown["id"], 4);
    assert_eq!(unknown["error"]["code"], -32601);

    // À la fin de l'entrée, le pont se termine.
    p.stdin = None;
    assert!(within(p.child.wait()).await.unwrap().success());
}

#[tokio::test]
async fn the_node_bridge_turns_failures_into_json_rpc_errors() {
    if !node_is_installed() {
        eprintln!("node absent : test ignoré");
        return;
    }
    let e = env(two_agents()).await;
    let request = json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" });
    let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let down = format!(
        "http://{}/api/projects/x/mcp?agent=a1",
        closed.local_addr().unwrap()
    );
    drop(closed);

    for (url, token, reason) in [
        (
            e.mcp_url("a1"),
            "mauvais",
            "Binome ne répond pas : HTTP 401 Unauthorized",
        ),
        (
            e.mcp_url("fantome"),
            TOKEN,
            "Binome ne répond pas : HTTP 404 Not Found",
        ),
        (down, TOKEN, "Binome ne répond pas : connect ECONNREFUSED"),
    ] {
        let mut p = BridgeProcess::node(&url, token);
        p.send(&request).await;
        let answer = p.line().await;
        assert_eq!(answer["id"], 5);
        assert_eq!(answer["error"]["code"], -32603);
        let message = answer["error"]["message"].as_str().unwrap();
        assert!(message.starts_with(reason), "{message}");
        // Une notification qui échoue ne reçoit rien : la réponse suivante est celle de la requête.
        p.send(&notification).await;
        p.send(&json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" }))
            .await;
        assert_eq!(p.line().await["id"], 6);
    }

    // Sans adresse ni jeton, il refuse de démarrer.
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("binome-mcp.js");
    std::fs::write(&script, binome_agents::container::MCP_BRIDGE).unwrap();
    let status = tokio::process::Command::new("node")
        .arg(&script)
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .unwrap();
    assert_eq!(status.code(), Some(2));
}

// --- Canevas éditable par les agents ----------------------------------------

impl Env {
    /// Lit le document du projet.
    fn doc<T>(&self, f: impl FnOnce(&binome_core::loro::LoroDoc) -> T) -> T {
        self.state.room(&self.project).unwrap().read(f)
    }

    /// Appelle un outil qui doit réussir : son texte.
    async fn ok(&self, agent: &str, name: &str, arguments: Value) -> String {
        let (text, error) = self.tool(agent, name, arguments).await;
        assert!(!error, "{name} a échoué : {text}");
        text
    }

    /// Appelle un outil qui doit échouer : le texte de l'erreur.
    async fn fails(&self, agent: &str, name: &str, arguments: Value) -> String {
        let (text, error) = self.tool(agent, name, arguments).await;
        assert!(error, "{name} aurait dû échouer : {text}");
        text
    }

    /// Les agents du projet, tels que le moteur les garde.
    fn agents_now(&self) -> Vec<Value> {
        let agents = self.state.store().project(&self.project).unwrap().agents;
        serde_json::from_value(serde_json::to_value(agents).unwrap()).unwrap()
    }

    fn journal_tail(&self) -> binome_store::JournalEntry {
        self.state
            .store()
            .journal(&self.project)
            .unwrap()
            .recent(1)
            .unwrap()
            .remove(0)
    }

    fn element(&self, id: &str) -> binome_core::ops::ElementInfo {
        self.doc(|d| binome_core::ops::element_info(d, id).unwrap())
    }
}

impl Client {
    /// La prochaine trame binaire (mise à jour du document).
    async fn next_update(&mut self) -> binome_core::protocol::Frame {
        loop {
            if let Message::Binary(bytes) = next(&mut self.ws).await {
                return binome_core::protocol::Frame::decode(&bytes).unwrap();
            }
        }
    }
}

/// `Note {id} ajoutée…` → l'identifiant (le deuxième mot).
fn second_word(text: &str) -> String {
    text.split(' ').nth(1).unwrap().to_string()
}

#[tokio::test]
async fn an_agent_adds_a_note_that_everyone_sees_and_that_is_attributed() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let text = e
        .ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "Idée", "x": 10, "y": 20 }),
        )
        .await;
    let id = second_word(&text);
    assert_eq!(
        text,
        format!("Note {id} ajoutée sur « Canevas principal » en (10, 20).")
    );
    // Diffusée en direct à l'onglet ouvert.
    assert!(matches!(
        c.next_update().await,
        binome_core::protocol::Frame::Update(_)
    ));
    // Puis dite, avec de quoi l'annuler : les versions autour d'elle.
    let dites = c.until("l'écriture", |v| v["type"] == "ecriture").await;
    let ecriture = dites.last().unwrap();
    assert_eq!(ecriture["actor"]["name"], "Assistant");
    assert_eq!(ecriture["summary"], "note ajoutée");
    let version = |cle: &str| -> Vec<(u64, i32)> {
        ecriture[cle]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let peer = v["peer"].as_str().unwrap().parse().unwrap();
                (peer, v["counter"].as_i64().unwrap() as i32)
            })
            .collect()
    };
    let maintenant = e.doc(|d| {
        d.oplog_frontiers()
            .iter()
            .map(|i| (i.peer, i.counter))
            .collect::<Vec<_>>()
    });
    assert_eq!(version("apres"), maintenant);
    assert_ne!(version("avant"), maintenant);
    let info = e.element(&id);
    assert_eq!(
        (info.kind.as_str(), info.canvas.as_str(), info.text.as_str()),
        ("note", "root", "Idée")
    );
    assert_eq!((info.x, info.y, info.w, info.h), (10.0, 20.0, 220.0, 140.0));
    // Journalisée au nom de l'agent.
    let entry = e.journal_tail();
    assert_eq!(
        (
            entry.actor_kind.as_str(),
            entry.actor_id.as_str(),
            entry.actor_name.as_str(),
            entry.summary.as_str()
        ),
        ("agent", "a1", "Assistant", "note ajoutée")
    );

    // Sans position : la première place libre, à droite.
    let second = e
        .ok("a1", "ajouter_note", json!({ "texte": "Suite" }))
        .await;
    assert!(second.ends_with("en (270, 20)."), "{second}");
    // Un x ou un y donné seul est gardé, l'autre est calculé.
    let only_x = e
        .ok("a1", "ajouter_note", json!({ "texte": "x", "x": 5 }))
        .await;
    assert!(only_x.ends_with("en (5, 200)."), "{only_x}");
    let only_y = e
        .ok("a1", "ajouter_note", json!({ "texte": "y", "y": 99.4 }))
        .await;
    assert!(only_y.ends_with("en (530, 99)."), "{only_y}");
    // Taille personnalisée, décimaux gardés dans le document.
    let sized = e
        .ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "gros", "x": 1.6, "y": 2, "largeur": 300, "hauteur": 50.5 }),
        )
        .await;
    // Posée sur les autres : l'agent l'apprend.
    assert!(
        sized.contains("en (2, 2). Attention : il recouvre la note « Idée » ("),
        "{sized}"
    );
    let info = e.element(&second_word(&sized));
    assert_eq!((info.x, info.y, info.w, info.h), (1.6, 2.0, 300.0, 50.5));
    // Un texte vide est accepté.
    e.ok("a1", "ajouter_note", json!({ "texte": "" })).await;
}

#[tokio::test]
async fn adding_a_note_checks_its_arguments() {
    let e = env(two_agents()).await;
    let before = e.doc(|d| binome_core::ops::elements_of(d, "root").len());
    assert_eq!(
        e.fails("a1", "ajouter_note", json!({})).await,
        "Argument « texte » manquant ou invalide (texte attendu)."
    );
    assert_eq!(
        e.fails("a1", "ajouter_note", json!({ "texte": "t", "x": "dix" }))
            .await,
        "Argument « x » invalide (nombre attendu)."
    );
    assert_eq!(
        e.fails("a1", "ajouter_note", json!({ "texte": "t", "y": true }))
            .await,
        "Argument « y » invalide (nombre attendu)."
    );
    assert_eq!(
        e.fails("a1", "ajouter_note", json!({ "texte": "t", "canevas": 3 }))
            .await,
        "Argument « canevas » invalide (texte attendu)."
    );
    assert_eq!(
        e.fails(
            "a1",
            "ajouter_note",
            json!({ "texte": "t", "canevas": "Ailleurs" })
        )
        .await,
        "Canevas introuvable : « Ailleurs ». Utilise lister_canevas pour voir les canevas."
    );
    for (key, value) in [("largeur", 19), ("hauteur", 0)] {
        let error = e
            .fails("a1", "ajouter_note", json!({ "texte": "t", key: value }))
            .await;
        assert!(error.contains("au moins 20"), "{error}");
    }
    assert_eq!(
        e.doc(|d| binome_core::ops::elements_of(d, "root").len()),
        before,
        "rien n'a été ajouté"
    );
}

#[tokio::test]
async fn an_agent_lists_and_reads_the_canvases() {
    let e = env(two_agents()).await;
    assert_eq!(
        e.ok("a1", "lister_canevas", json!({})).await,
        "- Canevas principal (id root) : 0 élément"
    );
    assert_eq!(
        e.ok("a1", "lire_canevas", json!({})).await,
        "Canevas « Canevas principal » (id root)\n(canevas vide)"
    );
    let bas = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "en bas\nsur deux lignes", "x": 0, "y": 200 }),
        )
        .await,
    );
    let haut = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "en haut", "x": 300.4, "y": 10.6 }),
        )
        .await,
    );
    let made = e
        .ok(
            "a1",
            "creer_sous_canevas",
            json!({ "nom": "Détails", "x": 50, "y": 10.6 }),
        )
        .await;
    let sub = made
        .split("(id ")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .to_string();
    let portal = made
        .split("portail ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .to_string();
    let inner = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "dedans", "canevas": "détails" }),
        )
        .await,
    );
    assert_eq!(
        e.ok("a2", "lire_canevas", json!({})).await,
        format!(
            "Canevas « Canevas principal » (id root)\n\
             - portail {portal} en (50, 11), 200×120 → sous-canevas « Détails » (id {sub})\n\
             - note {haut} en (300, 11), 220×140 : en haut\n\
             - note {bas} en (0, 200), 220×140 : en bas / sur deux lignes"
        )
    );
    // Désigné par son nom, ou par son id.
    for reference in [" DÉTAILS ", sub.as_str()] {
        assert_eq!(
            e.ok("a1", "lire_canevas", json!({ "canevas": reference }))
                .await,
            format!(
                "Canevas « Détails » (id {sub}), dans « Canevas principal »\n- note {inner} en (0, 0), 220×140 : dedans"
            )
        );
    }
    for alias in ["root", "principal", "Canevas principal"] {
        let text = e
            .ok("a1", "lire_canevas", json!({ "canevas": alias }))
            .await;
        assert!(
            text.starts_with("Canevas « Canevas principal » (id root)\n"),
            "{text}"
        );
    }
    assert_eq!(
        e.ok("a1", "lister_canevas", json!({})).await,
        format!("- Canevas principal (id root) : 3 éléments\n  - Détails (id {sub}) : 1 élément")
    );
    assert_eq!(
        e.fails("a1", "lire_canevas", json!({ "canevas": "Nulle part" }))
            .await,
        "Canevas introuvable : « Nulle part ». Utilise lister_canevas pour voir les canevas."
    );
}

#[tokio::test]
async fn an_agent_modifies_and_deletes_elements() {
    let e = env(two_agents()).await;
    securite::auto_delete(&e);
    let id = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "avant", "x": 10, "y": 20 }),
        )
        .await,
    );
    let mut c = e.join("Maître").await;
    assert_eq!(
        e.ok(
            "a2",
            "modifier_element",
            json!({ "id": id, "texte": "après" })
        )
        .await,
        format!("Élément {id} modifié.")
    );
    assert!(matches!(
        c.next_update().await,
        binome_core::protocol::Frame::Update(_)
    ));
    let entry = e.journal_tail();
    assert_eq!(
        (entry.actor_id.as_str(), entry.summary.as_str()),
        ("a2", "élément modifié")
    );
    let info = e.element(&id);
    assert_eq!((info.text.as_str(), info.x, info.y), ("après", 10.0, 20.0));
    // Un seul des deux : l'autre garde sa valeur.
    e.ok("a1", "modifier_element", json!({ "id": id, "x": 50 }))
        .await;
    let info = e.element(&id);
    assert_eq!((info.x, info.y), (50.0, 20.0));
    e.ok("a1", "modifier_element", json!({ "id": id, "y": -4.5 }))
        .await;
    let info = e.element(&id);
    assert_eq!((info.x, info.y), (50.0, -4.5));
    e.ok(
        "a1",
        "modifier_element",
        json!({ "id": id, "largeur": 400 }),
    )
    .await;
    let info = e.element(&id);
    assert_eq!((info.w, info.h, info.x), (400.0, 140.0, 50.0));
    e.ok("a1", "modifier_element", json!({ "id": id, "hauteur": 60 }))
        .await;
    let info = e.element(&id);
    assert_eq!((info.w, info.h, info.text.as_str()), (400.0, 60.0, "après"));
    // Un texte vide remplace tout.
    e.ok("a1", "modifier_element", json!({ "id": id, "texte": "" }))
        .await;
    assert_eq!(e.element(&id).text, "");

    // Les erreurs.
    assert_eq!(
        e.fails("a1", "modifier_element", json!({ "id": id })).await,
        "Rien à modifier : donne texte, x, y, largeur ou hauteur."
    );
    assert_eq!(
        e.fails("a1", "modifier_element", json!({ "id": "absent", "x": 1 }))
            .await,
        "Élément introuvable : « absent ». Utilise lire_canevas pour voir les ids."
    );
    assert_eq!(
        e.fails("a1", "modifier_element", json!({ "texte": "x" }))
            .await,
        "Argument « id » manquant ou invalide (texte attendu)."
    );
    for (key, value) in [("largeur", 19.9), ("hauteur", -3.0)] {
        let error = e
            .fails("a1", "modifier_element", json!({ "id": id, key: value }))
            .await;
        assert!(error.contains("au moins 20"), "{error}");
    }
    assert_eq!(e.element(&id).h, 60.0, "rien n'a bougé");

    // Supprimer.
    assert_eq!(
        e.ok("a2", "supprimer_element", json!({ "id": id })).await,
        format!("Élément {id} supprimé.")
    );
    assert_eq!(e.journal_tail().summary, "élément supprimé");
    assert!(e.doc(|d| binome_core::ops::element_info(d, &id).is_err()));
    assert_eq!(
        e.fails("a1", "supprimer_element", json!({ "id": id }))
            .await,
        format!("Élément introuvable : « {id} ». Utilise lire_canevas pour voir les ids.")
    );
    assert_eq!(
        e.fails("a1", "supprimer_element", json!({})).await,
        "Argument « id » manquant ou invalide (texte attendu)."
    );
}

#[tokio::test]
async fn an_agent_creates_subcanvases_and_a_deleted_portal_keeps_its_canvas() {
    let e = env(two_agents()).await;
    securite::auto_delete(&e);
    let made = e
        .ok(
            "a1",
            "creer_sous_canevas",
            json!({ "nom": " Détails ", "x": 5, "y": 6 }),
        )
        .await;
    let sub = made
        .split("(id ")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .to_string();
    let portal = made
        .split("portail ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .to_string();
    assert_eq!(
        made,
        format!(
            "Sous-canevas « Détails » créé (id {sub}), portail {portal} sur « Canevas principal » en (5, 6)."
        )
    );
    assert_eq!(e.journal_tail().summary, "sous-canevas créé");
    let info = e.element(&portal);
    assert_eq!(info.kind, "portal");
    assert_eq!(info.target.as_deref(), Some(sub.as_str()));
    assert_eq!((info.x, info.y, info.w, info.h), (5.0, 6.0, 200.0, 120.0));
    assert_eq!(
        e.doc(|d| binome_core::ops::canvas_name(d, &sub).unwrap()),
        "Détails"
    );

    // Un sous-canevas dans un sous-canevas, désigné par son nom, placé à droite.
    let nested = e
        .ok(
            "a1",
            "creer_sous_canevas",
            json!({ "nom": "Profond", "parent": "détails" }),
        )
        .await;
    assert!(nested.ends_with("sur « Détails » en (0, 0)."), "{nested}");
    let deep = nested
        .split("(id ")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .to_string();
    assert_eq!(
        e.doc(|d| binome_core::ops::canvas_parent(d, &deep).unwrap())
            .as_deref(),
        Some(sub.as_str())
    );
    // Placement automatique dans un canevas vide : (0, 0).
    let nested_portal = nested
        .split("portail ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap();
    let info = e.element(nested_portal);
    assert_eq!(
        (info.x, info.y, info.canvas.as_str()),
        (0.0, 0.0, sub.as_str())
    );
    assert_eq!(
        e.ok("a1", "lister_canevas", json!({})).await,
        format!(
            "- Canevas principal (id root) : 1 élément\n  - Détails (id {sub}) : 1 élément\n    - Profond (id {deep}) : 0 élément"
        )
    );

    // Supprimer le portail ne supprime pas le sous-canevas.
    e.ok("a1", "supprimer_element", json!({ "id": portal }))
        .await;
    assert_eq!(
        e.doc(|d| binome_core::ops::canvas_name(d, &sub).unwrap()),
        "Détails"
    );
    assert!(
        e.ok("a1", "lire_canevas", json!({ "canevas": sub }))
            .await
            .contains("Profond")
    );
    // Le titre d'un portail se modifie comme un texte.
    e.ok(
        "a1",
        "modifier_element",
        json!({ "id": nested_portal, "texte": "Fond" }),
    )
    .await;
    assert_eq!(e.element(nested_portal).text, "Fond");

    assert_eq!(
        e.fails("a1", "creer_sous_canevas", json!({ "nom": "  " }))
            .await,
        "Le nom du sous-canevas est vide."
    );
    assert_eq!(
        e.fails("a1", "creer_sous_canevas", json!({})).await,
        "Argument « nom » manquant ou invalide (texte attendu)."
    );
    assert_eq!(
        e.fails(
            "a1",
            "creer_sous_canevas",
            json!({ "nom": "x", "parent": "Absent" })
        )
        .await,
        "Canevas introuvable : « Absent ». Utilise lister_canevas pour voir les canevas."
    );
    assert_eq!(
        e.fails("a1", "creer_sous_canevas", json!({ "nom": "x", "x": "a" }))
            .await,
        "Argument « x » invalide (nombre attendu)."
    );
}

#[tokio::test]
async fn the_canvas_tools_work_through_the_harness() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say(r#"outil:json ajouter_note {"texte":"via le harness","x":1,"y":2}"#)
        .await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    let text = done["message"]["text"].as_str().unwrap();
    assert!(
        text.starts_with("Outil : Note ")
            && text.ends_with(" ajoutée sur « Canevas principal » en (1, 2)."),
        "{text}"
    );
    let id = second_word(text.strip_prefix("Outil : ").unwrap());
    assert_eq!(e.element(&id).text, "via le harness");
    // Le harness peut aussi relire le canevas.
    c.say(r#"outil:json lire_canevas {}"#).await;
    let done = c
        .expect("lecture", |v| {
            v["type"] == "message"
                && v["message"]["status"] == "done"
                && v["message"]["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("via le harness"))
        })
        .await;
    assert!(
        done["message"]["text"]
            .as_str()
            .unwrap()
            .contains("en (1, 2), 220×140 : via le harness")
    );
    // Un JSON illisible n'est pas un outil : le message est simplement répété.
    c.say("outil:json lire_canevas {pas du json").await;
    let echo = c
        .expect("écho", |v| {
            v["type"] == "message"
                && v["message"]["status"] == "done"
                && v["message"]["text"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("Reçu : outil:json"))
        })
        .await;
    assert!(
        echo["message"]["text"]
            .as_str()
            .unwrap()
            .contains("{pas du json")
    );
}

// --- Dupliquables et sous-agents --------------------------------------------

fn duplicable(id: &str, name: &str) -> Value {
    let mut a = agent(id, name);
    a["duplicable"] = json!(true);
    a
}

/// Chef (ordinaire), Ouvrier (dupliquable, modèle « fort »), Scribe (ordinaire).
fn crew() -> Vec<Value> {
    let mut worker = duplicable("a2", "Ouvrier");
    worker["model"] = json!("fort");
    worker["folders"] = json!(["Docs"]);
    vec![agent("a1", "Chef"), worker, agent("a3", "Scribe")]
}

fn limit_subagents(e: &Env, limit: u32) {
    e.state
        .store()
        .save_settings(&Settings {
            subagent_limit: limit,
            containers: ContainerPref::Off,
            ..Default::default()
        })
        .unwrap();
}

fn tool_names(list: &Value) -> Vec<String> {
    list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn an_ordinary_agent_creates_a_subagent_from_a_duplicable_one() {
    let e = env(crew()).await;
    let mut c = e.join("Maître").await;
    let answer = e
        .ok("a1", "creer_sous_agent", json!({ "base": " ouvrier " }))
        .await;
    assert_eq!(
        answer,
        "Sous-agent « Ouvrier 2 » créé à partir de « Ouvrier »."
    );
    // Tous les onglets reçoivent la liste complète.
    let frame = c.expect("agents", |v| v["type"] == "agents").await;
    let agents = frame["agents"].as_array().unwrap();
    assert_eq!(agents.len(), 4);
    let copy = agents.last().unwrap();
    assert_eq!(copy["name"], "Ouvrier 2");
    assert_eq!(copy["harness"], "opencode");
    assert_eq!(copy["model"], "fort", "la copie reprend le modèle");
    assert_eq!(
        copy["folders"],
        json!(["Docs"]),
        "et les dossiers qu'il voit"
    );
    assert_eq!(copy["spawnedBy"], "a1");
    assert_eq!(copy["basedOn"], "a2");
    assert!(copy.get("duplicable").is_none());
    assert!(!copy["id"].as_str().unwrap().is_empty());
    assert_eq!(frame["agents"], json!(e.agents_now()));
    // Le fil le raconte.
    let h = e.history().await;
    assert_eq!(
        texts(&h, "Binome"),
        ["Chef a créé le sous-agent « Ouvrier 2 » (copie de Ouvrier)."]
    );
    // Les noms suivants : premier libre, ou celui qu'on donne.
    let third = e
        .ok("a1", "creer_sous_agent", json!({ "base": "Ouvrier" }))
        .await;
    assert!(
        third.starts_with("Sous-agent « Ouvrier 3 » créé"),
        "{third}"
    );
    let named = e
        .ok(
            "a3",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "nom": " Rapide " }),
        )
        .await;
    assert_eq!(named, "Sous-agent « Rapide » créé à partir de « Ouvrier ».");
    let agents = e.agents_now();
    assert_eq!(agents.len(), 6);
    assert_eq!(agents[5]["spawnedBy"], "a3");
    // Un nom pris (casse ignorée), vide ou absent.
    assert_eq!(
        e.fails(
            "a1",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "nom": "rapide" })
        )
        .await,
        "Le nom « rapide » est déjà pris."
    );
    assert_eq!(
        e.fails(
            "a1",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "nom": "chef" })
        )
        .await,
        "Le nom « chef » est déjà pris."
    );
    let blank = e
        .ok(
            "a1",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "nom": "  " }),
        )
        .await;
    assert!(blank.starts_with("Sous-agent « Ouvrier 4 »"), "{blank}");
    assert_eq!(e.agents_now().len(), 7);
    // Les sous-agents sont dans les réglages du projet, comme n'importe quel agent.
    let stored = e.state.store().project(&e.project).unwrap().agents;
    assert!(stored[3].is_subagent() && !stored[3].duplicable);
    assert_eq!(stored[3].based_on.as_deref(), Some("a2"));
}

#[tokio::test]
async fn creating_a_subagent_checks_its_base() {
    let e = env(crew()).await;
    assert_eq!(
        e.fails("a1", "creer_sous_agent", json!({ "base": "Fantôme" }))
            .await,
        "Agent inconnu : « Fantôme ». Utilise lister_agents pour connaître les noms."
    );
    assert_eq!(
        e.fails("a1", "creer_sous_agent", json!({ "base": "Scribe" }))
            .await,
        "« Scribe » n'est pas dupliquable. Dupliquables : Ouvrier."
    );
    assert_eq!(
        e.fails("a1", "creer_sous_agent", json!({})).await,
        "Argument « base » manquant ou invalide (texte attendu)."
    );
    assert_eq!(
        e.fails(
            "a1",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "nom": 4 })
        )
        .await,
        "Argument « nom » invalide (texte attendu)."
    );
    assert_eq!(
        e.fails(
            "a1",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "mission": 4 })
        )
        .await,
        "Argument « mission » invalide (texte attendu)."
    );
    // Plusieurs dupliquables : tous sont nommés.
    let mut agents = crew();
    agents[2] = duplicable("a3", "Scribe");
    e.set_agents(agents).await;
    assert_eq!(
        e.fails("a1", "creer_sous_agent", json!({ "base": "Chef" }))
            .await,
        "« Chef » n'est pas dupliquable. Dupliquables : Ouvrier, Scribe."
    );
    // Aucun dupliquable.
    e.set_agents(vec![agent("a1", "Chef"), agent("a2", "Ouvrier")])
        .await;
    assert_eq!(
        e.fails("a1", "creer_sous_agent", json!({ "base": "Ouvrier" }))
            .await,
        "« Ouvrier » n'est pas dupliquable. Aucun agent n'est dupliquable dans ce projet."
    );
    assert_eq!(e.agents_now().len(), 2, "rien n'a été créé");
}

#[tokio::test]
async fn a_mission_wakes_the_subagent_in_a_private_channel() {
    let e = env_mcp(crew()).await;
    let mut c = e.join("Maître").await;
    let answer = e
        .ok(
            "a1",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "nom": "Copie", "mission": "fais le travail" }),
        )
        .await;
    assert_eq!(
        answer,
        "Sous-agent « Copie » créé à partir de « Ouvrier ». Mission envoyée dans le canal « Chef · Copie »."
    );
    let channel = c.expect("canal", |v| v["type"] == "channel").await["channel"].clone();
    assert_eq!(channel["name"], "Chef · Copie");
    assert_eq!(channel["createdBy"], "a1");
    let id = channel["id"].as_str().unwrap().to_string();
    let copy_id = e.agents_now()[3]["id"].as_str().unwrap().to_string();
    assert_eq!(channel["members"], json!(["a1", copy_id]));
    // Le sous-agent répond avec le modèle de sa base.
    let reply = c.expect("réponse", is_done_in("Copie", id.clone())).await;
    assert_eq!(
        reply["message"]["text"],
        "Reçu : fais le travail [modèle fort]"
    );
    let h = e.quiet().await;
    assert_eq!(
        in_channel(&h, &id)[0],
        ("Chef".to_string(), "fais le travail".to_string())
    );
    // Sa consigne dit ce qu'il est, puis vient la mission.
    let prompts = e.prompts_of("Copie").concat();
    assert!(
        prompts[0].starts_with("Tu es l'agent « Copie »"),
        "{}",
        prompts[0]
    );
    assert!(
        prompts[0].contains(
            " Tu es un sous-agent créé par Chef à partir de « Ouvrier » : ta mission arrive dans un canal privé avec Chef, à qui tu rends compte. Tu ne peux pas créer de sous-agents."
        ),
        "{}",
        prompts[0]
    );
    assert_eq!(prompts[1], "[#Chef · Copie] Chef : fais le travail");
    // Une mission vide n'ouvre aucun canal.
    let quiet = e
        .ok(
            "a1",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "mission": "  " }),
        )
        .await;
    assert_eq!(
        quiet,
        "Sous-agent « Ouvrier 2 » créé à partir de « Ouvrier »."
    );
    assert_eq!(
        e.join("Tardif").await.history["channels"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn the_subagent_limit_counts_the_living_subagents_of_each_agent() {
    let e = env(crew()).await;
    limit_subagents(&e, 2);
    e.ok("a1", "creer_sous_agent", json!({ "base": "Ouvrier" }))
        .await;
    e.ok("a1", "creer_sous_agent", json!({ "base": "Ouvrier" }))
        .await;
    assert_eq!(
        e.fails("a1", "creer_sous_agent", json!({ "base": "Ouvrier" }))
            .await,
        "Tu as déjà 2 sous-agents (limite 2) : tue ceux qui ont fini avec tuer_sous_agent."
    );
    assert_eq!(e.agents_now().len(), 5);
    // Un autre agent a sa propre limite.
    e.ok("a3", "creer_sous_agent", json!({ "base": "Ouvrier" }))
        .await;
    // Tuer un sous-agent libère une place.
    e.ok("a1", "tuer_sous_agent", json!({ "nom": "Ouvrier 2" }))
        .await;
    let again = e
        .ok("a1", "creer_sous_agent", json!({ "base": "Ouvrier" }))
        .await;
    assert!(
        again.starts_with("Sous-agent « Ouvrier 2 » créé"),
        "{again}"
    );
    // 0 : aucun.
    limit_subagents(&e, 0);
    assert_eq!(
        e.fails(
            "a3",
            "creer_sous_agent",
            json!({ "base": "Ouvrier", "nom": "Z" })
        )
        .await,
        "Tu as déjà 1 sous-agents (limite 0) : tue ceux qui ont fini avec tuer_sous_agent."
    );
    let mut fresh = crew();
    fresh.push(agent("a4", "Neuf"));
    e.set_agents(fresh).await;
    assert_eq!(
        e.fails("a4", "creer_sous_agent", json!({ "base": "Ouvrier" }))
            .await,
        "Tu as déjà 0 sous-agents (limite 0) : tue ceux qui ont fini avec tuer_sous_agent."
    );
}

#[tokio::test]
async fn duplicable_agents_and_subagents_can_neither_create_nor_kill() {
    let e = env(crew()).await;
    e.ok(
        "a1",
        "creer_sous_agent",
        json!({ "base": "Ouvrier", "nom": "Copie" }),
    )
    .await;
    let copy = e.agents_now()[3]["id"].as_str().unwrap().to_string();
    let duplicable_error = "Tu es dupliquable : tu ne peux pas créer ni tuer de sous-agents.";
    let subagent_error = "Tu es un sous-agent : tu ne peux pas créer ni tuer de sous-agents.";
    assert_eq!(
        e.fails("a2", "creer_sous_agent", json!({ "base": "Ouvrier" }))
            .await,
        duplicable_error
    );
    assert_eq!(
        e.fails("a2", "tuer_sous_agent", json!({ "nom": "Copie" }))
            .await,
        duplicable_error
    );
    assert_eq!(
        e.fails(&copy, "creer_sous_agent", json!({ "base": "Ouvrier" }))
            .await,
        subagent_error
    );
    assert_eq!(
        e.fails(&copy, "tuer_sous_agent", json!({ "nom": "Copie" }))
            .await,
        subagent_error
    );
    assert_eq!(e.agents_now().len(), 4, "rien n'a changé");
    // Un sous-agent garde les outils de canevas et de canaux.
    e.ok(&copy, "ajouter_note", json!({ "texte": "du sous-agent" }))
        .await;
    e.ok(&copy, "lister_agents", json!({})).await;
}

#[tokio::test]
async fn the_tool_list_depends_on_the_role() {
    let e = env(crew()).await;
    e.ok(
        "a1",
        "creer_sous_agent",
        json!({ "base": "Ouvrier", "nom": "Copie" }),
    )
    .await;
    let copy = e.agents_now()[3]["id"].as_str().unwrap().to_string();
    let list = |agent: String| {
        let e = &e;
        async move {
            tool_names(
                &e.rpc(
                    &agent,
                    json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }),
                )
                .await,
            )
        }
    };
    let common = [
        "ecrire",
        "ouvrir_canal",
        "lire_canal",
        "relire_dictee",
        "lister_canaux",
        "lister_agents",
        "lister_dossiers",
        "lister_canevas",
        "lire_canevas",
        "ajouter_note",
        "modifier_element",
        "supprimer_element",
        "creer_sous_canevas",
        "creer_cadre",
        "modifier_cadre",
        "ranger",
        "creer_carte",
        "modifier_carte",
        "lire_carte",
        "erreurs_carte",
        "historique_carte",
        "revenir_carte",
        "backend_carte",
        "finir_tache",
        "lister_modeles",
        "lire_modele",
        "enregistrer_modele",
        "guide_echanges",
        "publier_evenement",
        "lire_evenements",
        "lister_sujets",
        "appeler_carte",
        "observer_element",
        "ne_plus_observer",
        "lister_observations",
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
        "remettre_donnees",
    ];
    let mut ordinary = common.to_vec();
    ordinary.extend(["creer_sous_agent", "tuer_sous_agent"]);
    assert_eq!(list("a1".into()).await, ordinary);
    assert_eq!(list("a3".into()).await, ordinary);
    assert_eq!(list("a2".into()).await, common, "dupliquable");
    assert_eq!(list(copy).await, common, "sous-agent");
    // Chaque outil a une description française et un schéma d'objet.
    let all = e
        .rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }),
        )
        .await;
    for tool in all["result"]["tools"].as_array().unwrap() {
        assert!(!tool["description"].as_str().unwrap().is_empty());
        assert_eq!(tool["inputSchema"]["type"], "object");
    }
    let by_name = |name: &str| {
        all["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        by_name("ajouter_note")["inputSchema"]["required"],
        json!(["texte"])
    );
    assert_eq!(
        by_name("modifier_element")["inputSchema"]["required"],
        json!(["id"])
    );
    assert_eq!(
        by_name("supprimer_element")["inputSchema"]["required"],
        json!(["id"])
    );
    assert_eq!(
        by_name("creer_sous_canevas")["inputSchema"]["required"],
        json!(["nom"])
    );
    assert_eq!(
        by_name("creer_sous_agent")["inputSchema"]["required"],
        json!(["base"])
    );
    assert_eq!(
        by_name("tuer_sous_agent")["inputSchema"]["required"],
        json!(["nom"])
    );
    for (tool, key) in [
        ("ajouter_note", "largeur"),
        ("modifier_element", "hauteur"),
        ("creer_sous_canevas", "parent"),
        ("lire_canevas", "canevas"),
        ("creer_sous_agent", "mission"),
    ] {
        assert!(
            by_name(tool)["inputSchema"]["properties"]
                .get(key)
                .is_some(),
            "{tool} sans {key}"
        );
    }
}

#[tokio::test]
async fn the_agent_list_shows_who_is_duplicable_and_who_is_a_subagent() {
    let e = env(crew()).await;
    e.ok(
        "a1",
        "creer_sous_agent",
        json!({ "base": "Ouvrier", "nom": "Copie" }),
    )
    .await;
    assert_eq!(
        e.ok("a1", "lister_agents", json!({})).await,
        "- Chef : harness opencode, modèle par défaut (toi)\n- Ouvrier : harness opencode, fort — dupliquable, libre\n- Scribe : harness opencode, modèle par défaut, libre\n- Copie : harness opencode, fort — sous-agent de Chef (copie de Ouvrier), libre\nRôles à donner à un sous-agent : Architecte, Relecteur, Testeur, Avocat du diable, Chercheur."
    );
    let copy = e.agents_now()[3]["id"].as_str().unwrap().to_string();
    let seen = e.ok(&copy, "lister_agents", json!({})).await;
    assert!(
        seen.contains(
            "- Copie : harness opencode, fort — sous-agent de Chef (copie de Ouvrier) (toi)"
        ),
        "{seen}"
    );
}

#[tokio::test]
async fn killing_a_subagent_stops_its_turn_and_removes_it() {
    let e = env_mcp(crew()).await;
    let mut c = e.join("Maître").await;
    e.ok(
        "a1",
        "creer_sous_agent",
        json!({ "base": "Ouvrier", "nom": "Copie", "mission": "sois lent" }),
    )
    .await;
    let channel = c.expect("canal", |v| v["type"] == "channel").await["channel"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    c.expect("il travaille", |v| v["type"] == "chunk" && v["text"] == ".")
        .await;
    // Un deuxième message attend dans sa file.
    e.ok(
        "a1",
        "ecrire",
        json!({ "canal": channel, "texte": "suite" }),
    )
    .await;
    assert_eq!(e.alive_pids().len(), 1);
    let copy_id = e.agents_now()[3]["id"].as_str().unwrap().to_string();

    assert_eq!(
        e.ok("a3", "tuer_sous_agent", json!({ "nom": " COPIE " }))
            .await,
        "Sous-agent « Copie » tué."
    );
    // Le message en cours est annulé, la liste des agents rediffusée.
    let frames = c
        .until("liste sans lui", |v| {
            v["type"] == "agents" && v["agents"].as_array().unwrap().len() == 3
        })
        .await;
    assert!(
        frames.iter().any(|v| is_message("Copie", "cancelled")(v)),
        "{frames:#?}"
    );
    assert!(e.agents_now().iter().all(|a| a["name"] != "Copie"));
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(e.alive_pids().is_empty(), "son processus est arrêté");
    // L'historique garde les messages et le canal ; le fil raconte la mise à mort.
    let h = e.history().await;
    let mine: Vec<_> = messages(&h)
        .into_iter()
        .filter(|m| m["authorName"] == "Copie")
        .collect();
    assert_eq!(mine.len(), 1, "« suite » n'a pas été traité : {h}");
    assert_eq!(mine[0]["status"], "cancelled");
    assert!(mine[0]["text"].as_str().unwrap().starts_with('.'));
    assert_eq!(
        texts(&h, "Binome").last().unwrap(),
        "Scribe a tué le sous-agent « Copie »."
    );
    assert_eq!(h["channels"].as_array().unwrap().len(), 1);
    assert_eq!(
        in_channel(&h, &channel)
            .iter()
            .map(|(author, _)| author.as_str())
            .collect::<Vec<_>>(),
        ["Chef", "Copie", "Chef"]
    );
    assert!(
        h["agents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["agentId"] != copy_id.as_str())
    );
    // Le texte ne bouge plus, et rien ne revient.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let later = e.history().await;
    assert_eq!(messages(&later), messages(&h));
    // Plus de sous-agent de ce nom, ni dans les outils.
    assert!(
        !e.ok("a1", "lister_agents", json!({}))
            .await
            .contains("Copie")
    );
    assert!(
        e.fails("a1", "tuer_sous_agent", json!({ "nom": "Copie" }))
            .await
            .starts_with("« Copie » n'est pas un sous-agent")
    );
}

#[tokio::test]
async fn killing_an_idle_subagent_by_id_stops_its_process_too() {
    let e = env_mcp(crew()).await;
    // La mission compte pour un échange : la réponse de Copie ne relance personne.
    limit_relays(&e, 1);
    let mut c = e.join("Maître").await;
    e.ok(
        "a1",
        "creer_sous_agent",
        json!({ "base": "Ouvrier", "nom": "Copie", "mission": "bonjour" }),
    )
    .await;
    c.expect("il répond", is_message("Copie", "done")).await;
    e.quiet().await;
    assert_eq!(e.alive_pids().len(), 1);
    let copy_id = e.agents_now()[3]["id"].as_str().unwrap().to_string();
    assert_eq!(
        e.ok("a1", "tuer_sous_agent", json!({ "nom": copy_id }))
            .await,
        "Sous-agent « Copie » tué."
    );
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(e.alive_pids().is_empty());
    let h = e.history().await;
    let mine: Vec<_> = messages(&h)
        .into_iter()
        .filter(|m| m["authorName"] == "Copie")
        .collect();
    assert_eq!(mine[0]["status"], "done", "un message fini reste fini");
}

#[tokio::test]
async fn killing_a_subagent_closes_its_permission_request() {
    let e = env_mcp(crew()).await;
    let mut c = e.join("Maître").await;
    e.ok(
        "a1",
        "creer_sous_agent",
        json!({ "base": "Ouvrier", "nom": "Copie", "mission": "demande une permission" }),
    )
    .await;
    let asked = c.expect("demande", |v| v["type"] == "permission").await;
    let request = asked["requestId"].as_str().unwrap().to_string();
    e.ok("a1", "tuer_sous_agent", json!({ "nom": "Copie" }))
        .await;
    let done = c
        .expect("demande close", |v| v["type"] == "permissionDone")
        .await;
    assert_eq!(done["requestId"], request.as_str());
}

#[tokio::test]
async fn only_subagents_can_be_killed() {
    let e = env(crew()).await;
    e.ok(
        "a1",
        "creer_sous_agent",
        json!({ "base": "Ouvrier", "nom": "Copie" }),
    )
    .await;
    for target in ["Ouvrier", "Chef", "Fantôme", "a2"] {
        assert_eq!(
            e.fails("a1", "tuer_sous_agent", json!({ "nom": target }))
                .await,
            format!("« {target} » n'est pas un sous-agent : tu ne peux tuer que des sous-agents.")
        );
    }
    assert_eq!(
        e.fails("a1", "tuer_sous_agent", json!({})).await,
        "Argument « nom » manquant ou invalide (texte attendu)."
    );
    assert_eq!(e.agents_now().len(), 4, "personne n'a été tué");
}

#[tokio::test]
async fn an_agent_removed_by_the_human_in_mid_turn_is_killed_at_once() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@Critique sois lent").await;
    c.expect("il travaille", |v| v["type"] == "chunk" && v["text"] == ".")
        .await;
    assert_eq!(e.alive_pids().len(), 1);
    e.set_agents(vec![agent("a1", "Assistant")]).await;
    // Sans cela, il faudrait attendre la fin du tour (vingt secondes).
    let cancelled = c
        .expect("annulé", is_message("Critique", "cancelled"))
        .await;
    assert!(
        cancelled["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with('.')
    );
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(e.alive_pids().is_empty());
    let h = e.history().await;
    assert_eq!(messages(&h)[1]["status"], "cancelled");
    // L'agent qui reste continue de répondre.
    c.say("ça va ?").await;
    c.expect("répond", is_message("Assistant", "done")).await;
}

#[tokio::test]
async fn the_first_prompt_tells_each_agent_its_role() {
    let e = env_mcp(crew()).await;
    let mut c = e.join("Maître").await;
    c.say("@Chef bonjour").await;
    c.expect("Chef", is_message("Chef", "done")).await;
    c.say("@Ouvrier bonjour").await;
    c.expect("Ouvrier", is_message("Ouvrier", "done")).await;
    let chef = e.prompts_of("Chef")[0][0].clone();
    assert!(
        chef.contains("Le projet a un canevas infini : le canevas principal (id root)"),
        "{chef}"
    );
    assert!(
        chef.contains(
            " Tu peux créer jusqu'à 10 sous-agents à partir des agents dupliquables (Ouvrier) avec creer_sous_agent (donne-lui une mission : elle arrive dans un canal privé entre vous) et les arrêter avec tuer_sous_agent quand ils ont fini ; observer_element avec l'action sous_agent en envoie un quand l'humain a fini de modifier ce que tu observes."
        ),
        "{chef}"
    );
    let worker = e.prompts_of("Ouvrier")[0][0].clone();
    assert!(
        worker.contains(
            " Tu es dupliquable : d'autres agents peuvent créer des copies de toi. Tu ne peux pas créer de sous-agents."
        ),
        "{worker}"
    );
    // La limite du réglage figure dans la consigne.
    let e = env_mcp(crew()).await;
    limit_subagents(&e, 3);
    let mut c = e.join("Maître").await;
    c.say("@Chef bonjour").await;
    c.expect("Chef", is_message("Chef", "done")).await;
    assert!(e.prompts_of("Chef")[0][0].contains("Tu peux créer jusqu'à 3 sous-agents"));
    // Sans dupliquable, rien n'est dit des sous-agents.
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("Assistant", is_message("Assistant", "done")).await;
    let first = e.prompts_of("Assistant")[0][0].clone();
    assert!(
        first.contains(
            "n'écris pas dans ceux qu'un autre a réservés. Pour garder ou publier du code avec Git, sers-toi de commiter, de pousser et de recuperer (git pull), qui demandent l'accord de l'humain, jamais de git commit ni de git push."
        ),
        "{first}"
    );
    assert!(!first.contains("sous-agent"), "{first}");
}

#[tokio::test]
async fn the_project_settings_keep_the_duplicable_flag_and_refuse_a_duplicable_subagent() {
    let e = env(crew()).await;
    let stored = e.state.store().project(&e.project).unwrap().agents;
    assert!(stored[1].duplicable && !stored[0].duplicable);
    let mut bad = agent("a9", "Copie");
    bad["spawnedBy"] = json!("a1");
    bad["duplicable"] = json!(true);
    let res = reqwest::Client::new()
        .put(format!(
            "http://{}/api/projects/{}/settings",
            e.host, e.project
        ))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "agents": [agent("a1", "Chef"), bad] }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    assert!(
        res.text()
            .await
            .unwrap()
            .contains("un sous-agent ne peut pas être dupliquable")
    );
    assert_eq!(e.agents_now().len(), 3, "les réglages n'ont pas changé");
}

// --- Dossiers supplémentaires et dossier de travail ---------------------------

impl Env {
    /// Un dossier créé dans le « dossier personnel » du PC, normalisé.
    fn home_dir(&self, rel: &str) -> PathBuf {
        let path = self.home.path().join(rel);
        std::fs::create_dir_all(&path).unwrap();
        path.canonicalize().unwrap()
    }

    /// `PUT /api/settings` : les réglages actuels, modifiés par `change`.
    async fn put_settings(&self, change: impl FnOnce(&mut Value)) -> reqwest::Response {
        let mut settings = serde_json::to_value(self.state.store().settings().unwrap()).unwrap();
        change(&mut settings);
        http()
            .put(format!("http://{}/api/settings", self.host))
            .header("x-binome-token", TOKEN)
            .json(&settings)
            .send()
            .await
            .unwrap()
    }

    /// `PUT /api/projects/{id}/settings` avec ce corps.
    async fn put_project(&self, body: Value) -> reqwest::Response {
        http()
            .put(format!(
                "http://{}/api/projects/{}/settings",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    /// Les montages vus par le faux moteur, dans l'ordre, sans le dossier des
    /// sockets du réseau filtré (ce n'est pas un dossier partagé).
    fn mounts(&self) -> Vec<String> {
        std::fs::read_to_string(self.bin.path().join("montages.log"))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.ends_with(":/run/binome"))
            .map(String::from)
            .collect()
    }

    /// `GET /api/folders`, avec ou sans chemin : le statut et le corps.
    async fn browse(&self, path: Option<&str>) -> (u16, String) {
        let mut req = http()
            .get(format!("http://{}/api/folders", self.host))
            .header("x-binome-token", TOKEN);
        if let Some(path) = path {
            req = req.query(&[("path", path)]);
        }
        let res = req.send().await.unwrap();
        (res.status().as_u16(), res.text().await.unwrap())
    }
}

fn folder(path: &Path, name: &str, write: bool) -> Value {
    json!({ "path": path, "name": name, "write": write })
}

/// Le texte de `-v` qui suit `volume` dans la commande `run`, dans l'ordre.
/// Les dossiers montés par un `run`, sans le dossier des sockets du réseau
/// filtré (ce n'est pas un dossier partagé).
fn volumes_of(run: &str) -> Vec<String> {
    let words: Vec<&str> = run.split_whitespace().collect();
    words
        .windows(2)
        .filter(|w| w[0] == "-v" && !w[1].ends_with(":/run/binome"))
        .map(|w| w[1].to_string())
        .collect()
}

#[tokio::test]
async fn extra_folders_are_mounted_read_only_unless_writable() {
    for (engine, pref) in [
        ("podman", ContainerPref::Podman),
        ("docker", ContainerPref::Docker),
    ] {
        let e = env_container(two_agents(), pref, &[engine]).await;
        let docs = e.home_dir("Documents");
        let code = e.home_dir("Code");
        // Réglages : un dossier pour tous les projets, donné par un détour.
        let res = e
            .put_settings(|s| {
                s["extraFolders"] = json!([folder(&docs.join("../Documents"), " Docs ", false)]);
            })
            .await;
        assert_eq!(res.status(), 200);
        let saved: Value = res.json().await.unwrap();
        assert_eq!(
            saved["extraFolders"],
            json!([folder(&docs, "Docs", false)]),
            "chemin normalisé, nom nettoyé"
        );
        // Projet : un dossier de plus, en écriture.
        let res = e
            .put_project(
                json!({ "agents": two_agents(), "extraFolders": [folder(&code, "Code", true)] }),
            )
            .await;
        assert_eq!(res.status(), 200);

        let mut c = e.join("Maître").await;
        c.say("bonjour").await;
        c.expect("réponse", is_message("Assistant", "done")).await;
        let run = e
            .engine_calls_starting(&format!("{engine} run"))
            .pop()
            .unwrap();
        let volumes = volumes_of(&run);
        assert_eq!(volumes.len(), 4, "{run}");
        assert_eq!(
            volumes[2..],
            [
                format!("{}:/dossiers/Docs:ro", docs.display()),
                format!("{}:/dossiers/Code", code.display()),
            ]
        );
        assert!(
            run.contains(&format!("{}:/dossiers/Code -w /projet ", code.display())),
            "après la configuration, avant le dossier de travail : {run}"
        );
        // Le faux moteur a vérifié que chaque dossier du PC existe.
        assert_eq!(e.mounts(), volumes, "{engine}");

        let instruction = &e.prompts_of("Assistant")[0][0];
        assert!(
            instruction.contains(
                " Seuls /projet et les dossiers de /dossiers sont partagés avec le PC de l'humain ; ce que tu mets ailleurs disparaît à la fin de la session. Dossiers partagés : /dossiers/Docs (lecture seule), /dossiers/Code (lecture et écriture). lister_dossiers les rappelle."
            ),
            "{instruction}"
        );
    }
}

#[tokio::test]
async fn an_agent_sees_its_selection_and_a_change_restarts_its_session() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let docs = e.home_dir("Documents");
    let code = e.home_dir("Code");
    let mut a1 = agent("a1", "Assistant");
    a1["folders"] = json!(["code"]);
    let project = |a1: &Value, write: bool| {
        json!({
            "agents": [a1, agent("a2", "Critique")],
            "extraFolders": [folder(&docs, "Docs", false), folder(&code, "Code", write)],
        })
    };
    assert_eq!(e.put_project(project(&a1, false)).await.status(), 200);
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("première réponse", is_message("Assistant", "done"))
        .await;
    let runs = e.engine_calls_starting("podman run");
    assert_eq!(runs.len(), 1);
    assert_eq!(
        volumes_of(&runs[0])[2..],
        [format!("{}:/dossiers/Code:ro", code.display())],
        "seulement la sélection"
    );

    // Le même réglage, enregistré à nouveau : la session reste.
    assert_eq!(e.put_project(project(&a1, false)).await.status(), 200);
    c.say("deux").await;
    e.wait_history("deuxième réponse", |h| {
        texts(h, "Assistant").iter().any(|t| t.contains("deux"))
    })
    .await;
    assert_eq!(e.engine_calls_starting("podman run").len(), 1);

    // Le droit change : la session est relancée au prochain message.
    assert_eq!(e.put_project(project(&a1, true)).await.status(), 200);
    c.say("trois").await;
    e.wait_history("troisième réponse", |h| {
        texts(h, "Assistant").iter().any(|t| t.contains("trois"))
    })
    .await;
    let runs = e.engine_calls_starting("podman run");
    assert_eq!(runs.len(), 2);
    assert_eq!(
        volumes_of(&runs[1])[2..],
        [format!("{}:/dossiers/Code", code.display())]
    );
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts.len(), 3, "deux tours, puis une nouvelle session");
    assert!(prompts[2][0].contains("/dossiers/Code (lecture et écriture)"));

    // Retirer la sélection : tous les dossiers, nouvelle session.
    assert_eq!(
        e.put_project(project(&agent("a1", "Assistant"), true))
            .await
            .status(),
        200
    );
    c.say("quatre").await;
    e.wait_history("quatrième réponse", |h| {
        texts(h, "Assistant").iter().any(|t| t.contains("quatre"))
    })
    .await;
    let runs = e.engine_calls_starting("podman run");
    assert_eq!(runs.len(), 3);
    assert_eq!(volumes_of(&runs[2]).len(), 4);
}

#[tokio::test]
async fn the_agent_lists_its_folders_with_a_tool() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    assert_eq!(
        e.ok("a1", "lister_dossiers", json!({})).await,
        "Dossier de travail : /projet (lecture et écriture)\nAucun dossier supplémentaire."
    );
    let docs = e.home_dir("Documents");
    let code = e.home_dir("Code");
    let gone = e.home.path().join("Disque");
    // Un dossier enregistré puis débranché : il n'est plus monté.
    let store = e.state.store();
    let mut settings = store.settings().unwrap();
    settings.extra_folders = vec![
        serde_json::from_value(folder(&docs, "Docs", false)).unwrap(),
        serde_json::from_value(folder(&gone, "Disque", false)).unwrap(),
    ];
    store.save_settings(&settings).unwrap();
    assert_eq!(
        e.put_project(
            json!({ "agents": two_agents(), "extraFolders": [folder(&code, "Code", true)] })
        )
        .await
        .status(),
        200
    );
    let expected = format!(
        "Dossier de travail : /projet (lecture et écriture)\n- Docs : /dossiers/Docs, lecture seule\n- Disque : indisponible (« {} » n'existe pas)\n- Code : /dossiers/Code, lecture et écriture",
        gone.display()
    );
    // Avant toute session : d'après les réglages.
    assert_eq!(e.ok("a1", "lister_dossiers", json!({})).await, expected);
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    // Pendant la session : ce qui est vraiment monté.
    assert_eq!(e.ok("a1", "lister_dossiers", json!({})).await, expected);
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    assert!(!run.contains("Disque"), "{run}");
    let instruction = &e.prompts_of("Assistant")[0][0];
    assert!(
        instruction.contains(" Dossiers partagés : /dossiers/Docs (lecture seule), /dossiers/Code (lecture et écriture). Indisponible pour l'instant : Disque. lister_dossiers les rappelle. Le réseau du conteneur est filtré"),
        "{instruction}"
    );
}

#[tokio::test]
async fn the_guidance_follows_the_three_levels_and_counts_during_a_session() {
    let e = env(two_agents()).await;
    let mut critique = agent("a2", "Critique");
    critique["agentGuidance"] = json!("Relis tout, {humain} compte dessus.");
    e.put_project(json!({ "agents": [agent("a1", "Assistant"), critique] }))
        .await;
    let mut c = e.join("Maître").await;
    for a in ["@Assistant bonjour", "@Critique bonjour"] {
        c.say(a).await;
        e.quiet().await;
    }
    // Celle de Binome d'office : le vrai canevas, pas de banc à côté.
    let premier = &e.prompts_of("Assistant")[0][0];
    assert!(
        premier.contains("\n\nTu travailles avec Maître, pas à sa place")
            && premier.contains("ni banc d'essai qui imite Binome")
            && premier.contains("\n\nMontre tôt. ")
            && !premier.contains("{humain}"),
        "{premier}"
    );
    let de_l_agent = &e.prompts_of("Critique")[0][0];
    assert!(
        de_l_agent.contains("\n\nRelis tout, Maître compte dessus.\n\n")
            && de_l_agent.contains("banc d'essai"),
        "{de_l_agent}"
    );
    // Changée en cours de route, elle est redite une fois.
    e.put_settings(|s| {
        s["agentGuidance"] = json!("Sois bref.");
        s["previewFirst"] = json!(false);
    })
    .await;
    c.say("@Assistant un").await;
    e.quiet().await;
    c.say("@Assistant deux").await;
    e.quiet().await;
    let suivants = e.prompts_of("Assistant");
    assert_eq!(
        suivants[1][0],
        "Ta façon de travailler a changé, suis maintenant ceci :\n\nSois bref."
    );
    assert!(
        suivants[2].iter().all(|b| !b.contains("Sois bref.")),
        "{suivants:?}"
    );
}

#[tokio::test]
async fn on_the_pc_the_instruction_only_gives_the_paths() {
    let e = env_mcp(two_agents()).await;
    let docs = e.home_dir("Documents");
    let code = e.home_dir("Code");
    assert_eq!(
        e.put_project(json!({
            "agents": two_agents(),
            "extraFolders": [folder(&docs, "Docs", false), folder(&code, "Code", true)],
        }))
        .await
        .status(),
        200
    );
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let instruction = &e.prompts_of("Assistant")[0][0];
    assert!(
        instruction.contains(&format!(
            " L'humain te confie aussi ces dossiers de son PC : {} (lecture seule), {} (lecture et écriture). Tu tournes sur le PC, sans conteneur : ces droits ne sont pas imposés, respecte-les. lister_dossiers les rappelle.",
            docs.display(),
            code.display()
        )),
        "{instruction}"
    );
    // Pas de point de montage (la phrase des cartes écrit seulement /dossiers/<nom>/…).
    assert!(!instruction.contains("/dossiers/Docs"), "{instruction}");
    assert_eq!(
        e.ok("a1", "lister_dossiers", json!({})).await,
        format!(
            "Dossier de travail : {} (lecture et écriture)\n- Docs : {}, lecture seule\n- Code : {}, lecture et écriture\nSur le PC, sans conteneur, ces droits ne sont pas imposés : respecte-les.",
            e.workspace().display(),
            docs.display(),
            code.display()
        )
    );
}

#[tokio::test]
async fn the_human_chooses_the_workdir_of_the_project() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let work = e.home_dir("Travail");
    let res = e
        .put_project(json!({ "agents": two_agents(), "workdir": work.join("../Travail") }))
        .await;
    assert_eq!(res.status(), 200);
    let saved: Value = res.json().await.unwrap();
    assert_eq!(saved["workdir"], json!(work), "normalisé");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    assert_eq!(volumes_of(&run)[0], format!("{}:/projet", work.display()));
    assert!(!e.workspace().exists(), "espace-agents n'est pas créé");
    assert_eq!(
        e.ok("a1", "lister_dossiers", json!({})).await,
        "Dossier de travail : /projet (lecture et écriture)\nAucun dossier supplémentaire."
    );

    // Sur le PC : la session s'ouvre dans ce dossier.
    let store = e.state.store();
    let mut settings = store.settings().unwrap();
    settings.containers = ContainerPref::Off;
    store.save_settings(&settings).unwrap();
    c.say("deux").await;
    e.wait_history("deuxième réponse", |h| {
        texts(h, "Assistant").iter().any(|t| t.contains("deux"))
    })
    .await;
    assert_eq!(e.sessions().last().unwrap()["cwd"], work.to_str().unwrap());
    assert_eq!(
        e.ok("a1", "lister_dossiers", json!({})).await,
        format!(
            "Dossier de travail : {} (lecture et écriture)\nAucun dossier supplémentaire.",
            work.display()
        )
    );

    // Le dossier disparaît : l'agent ne démarre pas, et le dit.
    e.quiet().await;
    std::fs::remove_dir(&work).unwrap();
    assert_eq!(
        e.put_project(json!({ "agents": two_agents(), "workdir": work }))
            .await
            .status(),
        200,
        "inchangé : pas revérifié"
    );
    c.say("trois").await;
    assert_eq!(
        system_text(&mut c).await,
        format!(
            "Le dossier de travail du projet est inutilisable : « {} » n'existe pas. Choisis-en un autre dans les réglages du projet.",
            work.display()
        )
    );

    // Revenir à espace-agents.
    assert_eq!(
        e.put_project(json!({ "agents": two_agents() }))
            .await
            .status(),
        200
    );
    assert!(
        e.state
            .store()
            .project(&e.project)
            .unwrap()
            .workdir
            .is_none()
    );
}

#[tokio::test]
async fn refused_folders_are_not_saved() {
    let e = env(two_agents()).await;
    let docs = e.home_dir("Documents");
    let ssh = e.home_dir(".ssh");
    let home = e.home.path().canonicalize().unwrap();
    let data = e.data.path().canonicalize().unwrap();
    let link = home.join("Documents/cles");
    std::os::unix::fs::symlink(&ssh, &link).unwrap();
    let cases = [
        (
            folder(Path::new("/"), "Tout", false),
            "tout le PC".to_string(),
        ),
        (
            folder(&home, "Maison", false),
            "le dossier personnel entier".into(),
        ),
        (folder(&ssh, "Clés", false), "les clés et secrets".into()),
        (folder(&link, "Clés", false), "les clés et secrets".into()),
        (
            folder(&docs.join("../.ssh"), "Clés", false),
            "les clés et secrets".into(),
        ),
        (
            folder(&data, "Projets", false),
            "le dossier des projets Binome".into(),
        ),
        (
            folder(&data.join(&e.project), "Projet", false),
            "le dossier des projets Binome".into(),
        ),
        (
            folder(&home.join("absent"), "Absent", false),
            "n'existe pas".into(),
        ),
        (folder(&docs, "a/b", false), "ne peut contenir ni /".into()),
        (folder(&docs, "..", false), "commencer par un point".into()),
    ];
    for (bad, reason) in &cases {
        let res = e.put_settings(|s| s["extraFolders"] = json!([bad])).await;
        assert_eq!(res.status(), 400, "{bad}");
        let text = res.text().await.unwrap();
        assert!(text.contains(reason.as_str()), "{bad} : {text}");
        let res = e
            .put_project(json!({ "agents": two_agents(), "extraFolders": [bad] }))
            .await;
        assert_eq!(res.status(), 400, "{bad}");
        // Le même chemin, comme dossier de travail (le nom n'y compte pas).
        if !reason.contains("point") && !reason.contains("ni /") {
            let res = e
                .put_project(json!({ "agents": two_agents(), "workdir": bad["path"] }))
                .await;
            assert_eq!(res.status(), 400, "dossier de travail {bad}");
        }
    }
    let twice = [folder(&docs, "Docs", false), folder(&docs, "docs", true)];
    let res = e.put_settings(|s| s["extraFolders"] = json!(twice)).await;
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.text().await.unwrap(),
        "deux dossiers s'appellent « docs »"
    );
    // Rien n'a été enregistré.
    assert!(e.state.store().settings().unwrap().extra_folders.is_empty());
    let project = e.state.store().project(&e.project).unwrap();
    assert!(project.extra_folders.is_empty());
    assert!(project.workdir.is_none());

    // Un dossier déjà enregistré puis débranché n'empêche pas de changer un
    // autre réglage.
    let gone = home.join("Disque");
    let store = e.state.store();
    let mut settings = store.settings().unwrap();
    settings.extra_folders = vec![serde_json::from_value(folder(&gone, "Disque", false)).unwrap()];
    store.save_settings(&settings).unwrap();
    let res = e.put_settings(|s| s["relayLimit"] = json!(3)).await;
    assert_eq!(res.status(), 200);
    assert_eq!(e.state.store().settings().unwrap().relay_limit, 3);
}

#[tokio::test]
async fn the_folder_picker_browses_the_home_only() {
    let e = env(two_agents()).await;
    let docs = e.home_dir("Documents");
    e.home_dir("Documents/notes");
    e.home_dir(".ssh");
    std::fs::write(e.home.path().join("fichier.txt"), "x").unwrap();
    let home = e.home.path().canonicalize().unwrap();

    let (status, body) = e.browse(None).await;
    assert_eq!(status, 200, "{body}");
    let listing: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        listing,
        json!({
            "path": home,
            "parent": null,
            "refused": format!("« {} » : le dossier personnel entier ne peut pas être partagé", home.display()),
            "entries": [{ "name": "Documents", "path": docs, "refused": null }],
        })
    );
    let (status, body) = e.browse(docs.to_str()).await;
    assert_eq!(status, 200);
    let listing: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(listing["parent"], json!(home));
    assert_eq!(listing["refused"], Value::Null);
    assert_eq!(listing["entries"][0]["name"], "notes");

    let (status, body) = e.browse(Some("/")).await;
    assert_eq!(status, 400);
    assert_eq!(body, "« / » est hors du dossier personnel");
    let (status, _) = e.browse(e.data.path().to_str()).await;
    assert_eq!(status, 400);

    let res = http()
        .get(format!("http://{}/api/folders", e.host))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401, "le jeton est exigé");
}

#[tokio::test]
async fn the_folder_tool_follows_the_selection_of_the_calling_agent() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let docs = e.home_dir("Documents");
    let code = e.home_dir("Code");
    let mut a2 = agent("a2", "Critique");
    a2["folders"] = json!(["Code"]);
    assert_eq!(
        e.put_project(json!({
            "agents": [agent("a1", "Assistant"), a2],
            "extraFolders": [folder(&docs, "Docs", false), folder(&code, "Code", true)],
        }))
        .await
        .status(),
        200
    );
    // Sans session ouverte : d'après les réglages de chaque agent.
    assert_eq!(
        e.ok("a2", "lister_dossiers", json!({})).await,
        "Dossier de travail : /projet (lecture et écriture)\n- Code : /dossiers/Code, lecture et écriture"
    );
    assert!(
        e.ok("a1", "lister_dossiers", json!({}))
            .await
            .contains("- Docs : /dossiers/Docs, lecture seule")
    );
}
