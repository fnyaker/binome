//! Le programme que télécharge un PC ou un worker (`docs/workers.md`) : celui qui tourne
//! ici, donc la même version. Sans jeton d'interface : l'adresse porte un
//! secret, qui dure autant que l'invitation donnée avec elle, et la commande
//! vérifie l'empreinte de ce qu'elle reçoit.

use std::io;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use binome_langue::tr;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::sync::OnceCell;
use tokio::time::Instant;

use crate::{ApiError, AppState};

pub(super) struct Programme {
    chemin: Option<PathBuf>,
    empreinte: OnceCell<String>,
    jetons: Mutex<Vec<(String, Instant)>>,
}

impl Default for Programme {
    fn default() -> Self {
        // Celui qui tourne, même si une mise à jour a remplacé son fichier.
        let ici = cfg!(target_os = "linux").then(|| "/proc/self/exe".into());
        Self::nouveau(ici)
    }
}

impl Programme {
    /// `chemin` absent : ce Binome ne tournerait pas sur un worker.
    fn nouveau(chemin: Option<PathBuf>) -> Self {
        Self {
            chemin,
            empreinte: OnceCell::new(),
            jetons: Mutex::default(),
        }
    }

    /// Une autre machine Linux peut s'en servir.
    pub(super) fn pour_linux(&self) -> bool {
        self.chemin.is_some()
    }

    /// De quoi le télécharger pendant `duree` : un secret neuf, et l'empreinte.
    pub(super) async fn offrir(&self, duree: Duration) -> Result<(String, String), ApiError> {
        let chemin = self.chemin.clone().ok_or_else(|| {
            ApiError::Conflict(tr!("Un worker est un Linux : il lui faut un Binome construit pour Linux, et celui-ci ne l'est pas.").into())
        })?;
        let lire = || async {
            tokio::task::spawn_blocking(move || {
                let mut calcul = Sha256::new();
                io::copy(&mut std::fs::File::open(chemin)?, &mut calcul)?;
                Ok::<_, io::Error>(format!("{:x}", calcul.finalize()))
            })
            .await
            .map_err(io::Error::other)?
        };
        let empreinte = self.empreinte.get_or_try_init(lire).await;
        let empreinte = empreinte.map_err(|e| ApiError::Internal(e.into()))?.clone();
        let jeton = crate::random_token();
        let ici = Instant::now();
        let mut jetons = self.jetons.lock().unwrap();
        jetons.retain(|(_, fin)| *fin > ici);
        jetons.push((jeton.clone(), ici + duree));
        Ok((jeton, empreinte))
    }

    async fn ouvrir(&self, jeton: &str) -> Option<tokio::fs::File> {
        let ici = Instant::now();
        let vaut = |(j, fin): &(String, Instant)| j == jeton && *fin > ici;
        if !self.jetons.lock().unwrap().iter().any(vaut) {
            return None;
        }
        tokio::fs::File::open(self.chemin.as_ref()?).await.ok()
    }
}

/// `GET /api/machines/programme/{jeton}`.
pub(crate) async fn donner(
    State(s): State<AppState>,
    Path(jeton): Path<String>,
) -> Result<Response, ApiError> {
    let f = s.machines().programme.ouvrir(&jeton).await;
    let f = f.ok_or_else(|| {
        ApiError::NotFound(tr!("Cette commande n'est plus valable : demandes-en une autre.").into())
    })?;
    let taille = f
        .metadata()
        .await
        .map_err(|e| ApiError::Internal(e.into()))?;
    let corps = futures_util::stream::try_unfold(f, |mut f| async move {
        let mut morceau = vec![0; 1 << 18];
        let lus = f.read(&mut morceau).await?;
        morceau.truncate(lus);
        Ok::<_, io::Error>((lus > 0).then_some((morceau, f)))
    });
    let entetes = [
        (header::CONTENT_TYPE, "application/octet-stream".into()),
        (header::CONTENT_LENGTH, taille.len().to_string()),
        (header::CACHE_CONTROL, "no-store".into()),
    ];
    Ok((entetes, Body::from_stream(corps)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUREE: Duration = Duration::from_secs(60);

    #[tokio::test(start_paused = true)]
    async fn chaque_secret_ouvre_le_programme_pendant_sa_duree() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("binome");
        std::fs::write(&chemin, "abc").unwrap();
        let p = Programme::nouveau(Some(chemin));
        let offrir = |duree| {
            let p = &p;
            async move { p.offrir(duree).await.ok().unwrap() }
        };
        let (court, empreinte) = offrir(DUREE).await;
        assert_eq!(
            empreinte,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let (long, _) = offrir(DUREE * 2).await;
        assert!(p.ouvrir(&court).await.is_some() && p.ouvrir(&long).await.is_some());
        assert!(p.ouvrir("autre").await.is_none());
        tokio::time::advance(DUREE).await;
        assert!(p.ouvrir(&court).await.is_none());
        // Un secret neuf n'oublie que les périmés.
        offrir(DUREE).await;
        assert!(p.ouvrir(&long).await.is_some());
        assert_eq!(p.jetons.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn un_binome_qui_n_est_pas_pour_linux_le_dit() {
        let p = Programme::nouveau(None);
        assert!(!p.pour_linux());
        let non = p.offrir(DUREE).await;
        assert!(matches!(non, Err(ApiError::Conflict(_))));
    }
}
