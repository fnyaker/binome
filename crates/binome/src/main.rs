//! Point d'entrée : `binome [--port 7070] [--port-cartes 7071] [--data <dossier>] [--no-open]`, et
//! `binome mcp --url <adresse> --token <jeton>` : le pont que les harness
//! lancent pour donner aux agents les outils Binome (voir `binome_server::mcp_bridge`),
//! et `binome capture` : une image de l'écran pour le projet ouvert (voir `capture`),
//! `binome carte` : écrire une carte sans agent (voir `carte`),
//! `binome associer` : donner l'accès au téléphone du propriétaire (voir `associer`),
//! et `binome connecter` : relier ce PC à un Binome sur un serveur (voir `connecter`).

mod aide;
mod associer;
mod barriere;
mod capture;
mod carte;
mod connecter;
mod scripts;
mod serveur;
mod worker;

/// À tenir par un essai qui écrit un programme et le lance : un autre qui lance
/// le sien au même instant hériterait du fichier encore ouvert, et le système
/// refuserait de l'exécuter (« Text file busy »).
#[cfg(test)]
static PROGRAMMES: std::sync::Mutex<()> = std::sync::Mutex::new(());

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use binome_langue::tr;
use binome_server::{AppState, Construction, Journal, Sources};
use binome_store::{Settings, Store};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use tokio::net::TcpListener;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

/// La recherche de versions plus récentes attend que le lancement soit loin.
const PREMIERE_VERIFICATION: Duration = Duration::from_secs(120);

#[derive(Parser)]
#[command(
    version,
    about = "Binome : collaboration temps réel entre un humain et des LLM"
)]
struct Args {
    /// Port d'écoute (sur 127.0.0.1 uniquement).
    #[arg(long, default_value_t = 7070, env = "BINOME_PORT")]
    port: u16,

    /// Port de l'origine des cartes HTML/JS (sur 127.0.0.1 uniquement). Par
    /// défaut : le port d'écoute + 1 (voir `docs/cartes.md`).
    #[arg(long, env = "BINOME_PORT_CARTES")]
    port_cartes: Option<u16>,

    /// Dossier des projets. Par défaut : ~/Binome/projets.
    #[arg(long, env = "BINOME_DATA", global = true)]
    data: Option<PathBuf>,

    /// Ne pas ouvrir le navigateur au lancement.
    #[arg(long)]
    no_open: bool,

    /// Ne pas chercher les agents installés sur le PC au lancement.
    #[arg(long)]
    no_agents: bool,

    /// Jeton de session fixe (utile en développement avec `npm run dev`).
    /// Par défaut, un jeton aléatoire est généré à chaque lancement.
    #[arg(long, env = "BINOME_TOKEN")]
    token: Option<String>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Serveur MCP « stdio » des agents : relaie chaque ligne JSON-RPC lue sur
    /// l'entrée vers le moteur, et écrit ses réponses sur la sortie.
    Mcp {
        /// Adresse complète du serveur MCP du moteur.
        #[arg(long)]
        url: String,

        /// Jeton de session du moteur.
        #[arg(long)]
        token: String,
    },
    /// Lit le texte d'un PDF, de l'entrée vers la sortie, dans un processus à
    /// part : un fichier piégé n'arrête que lui.
    #[command(hide = true)]
    TextePdf,
    /// Relaie un conteneur lancé sur une machine reliée
    /// (docs/conteneurs-distants.md).
    #[command(hide = true)]
    ConteneurDistant {
        /// L'arrêter plutôt que le lancer.
        #[arg(long)]
        arreter: bool,
        socket: PathBuf,
        /// Les variables à lui donner, prises dans l'environnement.
        secrets: Vec<String>,
    },
    /// Prend une image de l'écran et la joint au message en cours du projet
    /// ouvert, sans l'envoyer. À lier à un raccourci du bureau.
    Capture(capture::Options),
    /// Écrit et essaie une carte du canevas, sans agent (docs/sdk-cartes.md).
    #[command(subcommand)]
    Carte(carte::Action),
    /// Associe un appareil à toi au Binome qui tourne sur cette machine : ouvre
    /// l'accès s'il est fermé, puis montre un QR et un code. Lit BINOME_TOKEN et
    /// BINOME_PORT ; sur un serveur installé, passe par
    /// « sudo binome serveur --associer ».
    Associer(associer::Options),
    /// Relie ce PC à un Binome installé sur un serveur, tant que la commande
    /// tourne (docs/connecteur.md). Elle se copie depuis Réglages, « Machines ».
    Connecter(connecter::Options),
    /// Installe Binome en service sur cette machine Linux, le met à jour ou le
    /// retire (docs/installation-serveur.md). Avec sudo.
    #[command(disable_help_flag = true)]
    Serveur(scripts::Serveur),
    /// Fait de cette machine Linux un worker d'un serveur Binome : l'installe en
    /// service et l'inscrit (docs/workers.md). La commande entière se copie
    /// depuis Réglages, « Machines ».
    Worker(worker::Options),
    /// Installe gVisor, que demande le réglage « Barrière renforcée »
    /// (docs/barriere.md).
    Barriere(barriere::Options),
}

fn main() -> anyhow::Result<()> {
    // Le modèle de sens (candle) partage ses calculs entre des fils à lui, un
    // seul texte à la fois ; Binome calcule déjà plusieurs textes de front, et
    // va deux fois plus vite sans eux. Seule cette variable les écarte.
    if std::env::var_os("CANDLE_NUM_THREADS").is_none() {
        // SAFETY: le programme commence, aucun autre fil ne lit l'environnement.
        unsafe { std::env::set_var("CANDLE_NUM_THREADS", "1") };
    }
    let donnees = aide::dossier(std::env::args_os()).map_or_else(projets_par_defaut, Ok);
    let depart = |data: &anyhow::Result<PathBuf>| {
        let reglages = data.as_deref().map(reglages).unwrap_or_default();
        binome_server::langue_de_depart(&reglages, aide::langue_du_systeme().as_deref());
    };
    depart(&donnees);
    let args = Args::from_arg_matches(&aide::traduite(Args::command()).get_matches())
        .unwrap_or_else(|e| e.exit());
    let data = args.data.clone().map_or_else(projets_par_defaut, Ok);
    depart(&data);
    let trousseau = serveur::Trousseau::de_l_environnement();
    // Lus une fois pour toutes : rien de ce que Binome lance ne les reçoit.
    for secret in serveur::SECRETS {
        // SAFETY: comme ci-dessus.
        unsafe { std::env::remove_var(secret) };
    }
    lancer(args, trousseau)
}

#[tokio::main]
async fn lancer(args: Args, trousseau: serveur::Trousseau) -> anyhow::Result<()> {
    if let Some(Command::Mcp { url, token }) = args.command {
        // Pas de journal : la sortie standard est réservée au JSON-RPC.
        let input = tokio::io::BufReader::new(tokio::io::stdin());
        return binome_server::mcp_bridge(input, tokio::io::stdout(), &url, &token).await;
    }
    if let Some(Command::TextePdf) = args.command {
        return binome_server::texte_pdf();
    }
    if let Some(Command::ConteneurDistant {
        arreter,
        socket,
        secrets,
    }) = args.command
    {
        if arreter {
            binome_distant::arreter(&socket).await;
            return Ok(());
        }
        let valeur = |nom: String| std::env::var(&nom).ok().map(|v| (nom, v));
        let secrets = binome_distant::Secrets(secrets.into_iter().filter_map(valeur).collect());
        let (entree, sortie, erreurs) =
            (tokio::io::stdin(), tokio::io::stdout(), tokio::io::stderr());
        let code = binome_distant::passer(&socket, secrets, entree, sortie, erreurs).await;
        // Une lecture de l'entrée peut encore attendre : rien ne l'interrompt.
        std::process::exit(code);
    }
    if let Some(Command::Carte(action)) = args.command {
        return carte::lancer(action).await;
    }
    if let Some(Command::Associer(options)) = args.command {
        return associer::lancer(options, args.port, args.token).await;
    }
    if let Some(Command::Connecter(options)) = args.command {
        let fin = connecter::lancer(options).await;
        if let Err(e) = &fin
            && e.is::<connecter::Definitif>()
        {
            eprintln!("Error: {e}");
            std::process::exit(connecter::Definitif::CODE);
        }
        return fin;
    }
    if let Some(Command::Serveur(demande)) = args.command {
        let fin = demande.lancer()?;
        std::process::exit(fin.code().unwrap_or(1));
    }
    if let Some(Command::Worker(options)) = args.command {
        let fin = worker::lancer(options)?;
        std::process::exit(fin.code().unwrap_or(1));
    }
    if let Some(Command::Barriere(options)) = args.command {
        let (_dossier, mut commande) = barriere::preparer(&options)?;
        let fin = commande.status().context("bash introuvable")?;
        std::process::exit(fin.code().unwrap_or(1));
    }
    let data = args.data.map_or_else(projets_par_defaut, Ok)?;
    if let Some(Command::Capture(options)) = args.command {
        return capture::lancer(options, &data).await;
    }
    let store = Store::open(&data).with_context(|| tr!("ouverture de {}", data.display()))?;
    // Les traces vont dans le terminal et dans le journal technique, que
    // l'humain lit depuis Diagnostic (docs/entretien.md § 3).
    let place = store.settings().unwrap_or_default().journal_size;
    let journal = Arc::new(Journal::new(store.root(), dirs::home_dir(), place));
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(fmt::layer())
        .with(fmt::layer().with_ansi(false).with_writer(journal.clone()))
        .init();
    let avant = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        tracing::error!("le moteur a buté : {p}");
        avant(p);
    }));

    let agents = binome_agents::Agents::new(store.root());
    let token = args.token.unwrap_or_else(binome_server::random_token);
    let voice = voice(&store, &agents)?;
    let state = AppState::with_voice(store, token.clone(), agents, voice);
    state.suivre_journal(journal);
    let defaut = Sources::default();
    let proposes = std::env::var("BINOME_PLUGINS_PROPOSES").ok();
    state.suivre_mises_a_jour(
        Construction {
            commit: env!("BINOME_COMMIT").into(),
            date: env!("BINOME_COMMIT_DATE").into(),
            sources: concat!(env!("CARGO_MANIFEST_DIR"), "/../..").into(),
        },
        // Un autre registre ou un autre GitHub (tests, réseau d'entreprise).
        Sources {
            npm: std::env::var("BINOME_MAJ_NPM").unwrap_or(defaut.npm),
            github: std::env::var("BINOME_MAJ_GITHUB").unwrap_or(defaut.github),
            // Un catalogue donné à la main ne se fait pas remplacer.
            plugins: match &proposes {
                Some(_) => String::new(),
                None => std::env::var("BINOME_MAJ_PLUGINS").unwrap_or(defaut.plugins),
            },
        },
    );
    // L'API d'un autre GitHub : tests (docs/code.md § 7).
    if let Ok(adresse) = std::env::var("BINOME_GITHUB_API") {
        state.set_github(adresse);
    }
    // Un faux service de notifications (tests).
    if let Ok(debut) = std::env::var("BINOME_SONNERIE") {
        tracing::warn!("notifications permises vers {debut} (BINOME_SONNERIE)");
        state.set_sonnerie_essai(debut);
    }
    if let Some(coffre) = trousseau.ouvrir().map_err(anyhow::Error::msg)? {
        state.set_vault(coffre);
    }
    // Un autre catalogue de plugins (docs/plugins.md § 7).
    if let Some(f) = proposes {
        let json = std::fs::read_to_string(&f).with_context(|| tr!("lecture de {f}"))?;
        state
            .set_plugins_proposes(&json)
            .map_err(anyhow::Error::msg)?;
    }
    // Les harness lancent ce même programme (`binome mcp …`) pour parler au moteur.
    state.set_mcp_command(std::env::current_exe().context(tr!("chemin de binome introuvable"))?);
    state.planifier_mises_a_jour(PREMIERE_VERIFICATION, Duration::from_secs(3600));
    if !args.no_agents {
        // Détection et connexion en arrière-plan : l'interface est utilisable tout de suite.
        let agents = state.agents().clone();
        tokio::spawn(async move { agents.scan_and_connect().await });
    }

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, args.port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| tr!("le port {} est-il déjà utilisé ?", args.port))?;
    let port = listener.local_addr()?.port();
    let url = format!("http://127.0.0.1:{port}/#token={token}");

    // L'origine des cartes : un autre port, donc une autre origine.
    let port_cartes = args.port_cartes.unwrap_or(match args.port {
        0 => 0,
        p => p.checked_add(1).unwrap_or(0),
    });
    let cartes = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port_cartes)))
        .await
        .with_context(|| tr!("le port des cartes {port_cartes} est-il déjà utilisé ?"))?;
    tokio::spawn(binome_server::serve_cards(cartes, state.clone()));

    // `binome capture` trouve le moteur par là, tant qu'il tourne.
    let _annonce = capture::Annonce::ecrire(&data, port, state.jeton_capture())?;

    tracing::info!("projets dans {}", data.display());
    // Le journal du système se lit à plusieurs : le jeton n'y va pas.
    let dite = if serveur::au_journal_du_systeme() {
        url.split('#').next().unwrap_or_default()
    } else {
        &url
    };
    // D'un seul coup, dernière ligne comprise : qui n'attend que l'adresse peut
    // fermer la sortie juste après.
    print!("{}", tr!("\n  Binome est prêt : {url}\n\n", url = dite));
    if !args.no_open
        && let Err(e) = open::that(&url)
    {
        tracing::warn!("impossible d'ouvrir le navigateur : {e}");
    }

    binome_server::serve(listener, state).await
}

/// Les réglages lus sans ouvrir ni créer le dossier : une commande y prend sa
/// langue. Illisibles, ceux d'origine ; le moteur dira pourquoi.
fn reglages(data: &Path) -> Settings {
    std::fs::read(data.join("reglages.json"))
        .ok()
        .and_then(|lu| serde_json::from_slice(&lu).ok())
        .unwrap_or_default()
}

fn projets_par_defaut() -> anyhow::Result<PathBuf> {
    let maison =
        dirs::home_dir().context(tr!("dossier personnel introuvable ; précisez --data"))?;
    Ok(maison.join("Binome").join("projets"))
}

/// La voix : le catalogue livré (ou celui de `BINOME_CATALOGUE_MODELES`), et
/// un faux moteur qui répond toujours `BINOME_FAUX_TRANSCRIPTEUR` (test
/// navigateur).
fn voice(
    store: &Store,
    agents: &binome_agents::Agents,
) -> anyhow::Result<std::sync::Arc<binome_voix::Voice>> {
    use binome_voix::{Voice, catalogue, gestionnaire::Manager, outils};
    let catalog = catalogue::load(
        std::env::var_os("BINOME_CATALOGUE_MODELES")
            .map(PathBuf::from)
            .as_deref(),
    )
    .map_err(anyhow::Error::msg)?;
    let manager = Manager::new(catalog, AppState::default_models_dir(store, agents));
    let search = AppState::voice_search(agents);
    Ok(match std::env::var("BINOME_FAUX_TRANSCRIPTEUR") {
        Ok(text) => {
            let fake = binome_voix::transcription::FakeTranscriber::new(&text);
            Voice::with_fake(manager, outils::builtin(), search, fake)
        }
        Err(_) => Voice::new(manager, outils::builtin(), search),
    })
}
