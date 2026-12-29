//! `binome carte` : écrire une carte dans son éditeur, l'essayer sans agent,
//! la mettre en un fichier (voir `docs/sdk-cartes.md`).

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use binome_langue::tr;
use binome_server::AppState;
use binome_server::atelier::{self, Atelier};
use binome_store::Store;
use binome_store::coffre::TrousseauMemoire;
use clap::Subcommand;
use tokio::net::TcpListener;

/// Le dossier est relu à ce rythme.
const PAS: Duration = Duration::from_millis(500);

#[derive(Subcommand)]
pub enum Action {
    /// Prépare un dossier avec une carte toute simple, prête à modifier.
    Nouvelle { dossier: PathBuf },
    /// Montre la carte dans le navigateur, à côté d'un banc d'essai, et la met
    /// à jour quand un de ses fichiers change. Rien n'est gardé, aucun agent
    /// n'est cherché.
    Essayer {
        dossier: PathBuf,
        /// Port d'écoute, sur ce PC seulement ; les cartes prennent le suivant.
        #[arg(long = "port-essai", default_value_t = 7080)]
        port: u16,
        /// Ne pas ouvrir le navigateur.
        #[arg(long)]
        sans_navigateur: bool,
    },
    /// Met la carte en un fichier à partager, à importer dans Binome.
    Emballer {
        dossier: PathBuf,
        /// Le fichier à écrire ; par défaut `<id>.binome.json`, ici.
        #[arg(long)]
        sortie: Option<PathBuf>,
    },
}

pub async fn lancer(action: Action) -> anyhow::Result<()> {
    match action {
        Action::Nouvelle { dossier } => {
            atelier::gabarit(&dossier)?;
            println!(
                "{}",
                tr!(
                    "Carte prête dans {d}.\nEssaie-la : binome carte essayer \"{d}\"",
                    d = dossier.display()
                )
            );
            Ok(())
        }
        Action::Emballer { dossier, sortie } => {
            let (nom, fichier) = atelier::emballer(&dossier).map_err(anyhow::Error::msg)?;
            let sortie = sortie.unwrap_or_else(|| nom.into());
            std::fs::write(&sortie, serde_json::to_string_pretty(&fichier)? + "\n")
                .with_context(|| tr!("{} impossible à écrire", sortie.display()))?;
            println!(
                "{}",
                tr!(
                    "Écrit : {}. Pour la garder : bibliothèque de modèles de Binome, « Ouvrir un fichier partagé… ».",
                    sortie.display()
                )
            );
            Ok(())
        }
        Action::Essayer {
            dossier,
            port,
            sans_navigateur,
        } => essayer(dossier, port, sans_navigateur).await,
    }
}

async fn essayer(dossier: PathBuf, port: u16, sans_navigateur: bool) -> anyhow::Result<()> {
    // Un moteur à part : ni les projets, ni les secrets de l'humain.
    let donnees = tempfile::tempdir()?;
    let jeton = binome_server::random_token();
    let state = AppState::new(Store::open(donnees.path())?, jeton.clone());
    state.set_vault(Arc::new(TrousseauMemoire::default()));
    let mut atelier = Atelier::ouvrir(state.clone(), &dossier)?;

    let ecouter = async |port: u16| {
        TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .await
            .with_context(|| tr!("le port {port} est pris : choisis-en un autre avec --port-essai"))
    };
    let listener = ecouter(port).await?;
    let cartes = ecouter(if port == 0 { 0 } else { port.saturating_add(1) }).await?;
    let url = format!(
        "http://{}/?projet={}#token={jeton}",
        listener.local_addr()?,
        atelier.projet
    );
    tokio::spawn(binome_server::serve_cards(cartes, state.clone()));
    println!(
        "{}",
        tr!("\n  Carte à l'essai : {url}\n  Ctrl+C pour arrêter.\n")
    );
    if !sans_navigateur && let Err(e) = open::that(&url) {
        println!("{}", tr!("  Ouvre cette adresse toi-même ({e})."));
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(PAS).await;
            match atelier.suivre() {
                Some(Ok(())) => println!("{}", tr!("  Carte mise à jour.")),
                Some(Err(e)) => println!("{}", tr!("  Pas mise à jour : {e}")),
                None => {}
            }
        }
    });
    binome_server::serve(listener, state).await
}
