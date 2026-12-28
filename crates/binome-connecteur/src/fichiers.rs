//! Envoyer un fichier, et reprendre où une coupure l'a laissé.
//!
//! Un fichier est reconnu par son contenu. Celui qui reçoit l'écrit dans un
//! dossier à lui, sous son empreinte : le nom annoncé n'est qu'une étiquette,
//! il ne désigne jamais un endroit du disque.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::future::Future;
use std::io::{self, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use crate::{Empreinte, Entete, Entrant, Erreur, Flux, Lien, RefusFichier, Result, message, prive};

/// Le genre des flux qui portent un fichier.
pub const FICHIER: &str = "fichier";
/// Après ce nombre d'échecs qui ne viennent pas du réseau, l'envoi renonce.
const ECHECS_MAX: u32 = 3;
const NOM_MAX: usize = 255;
const PARTIEL: &str = "partiel";

/// Ce qui est dit d'un fichier avant de l'envoyer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annonce {
    /// Une étiquette, sans dossier.
    pub nom: String,
    pub taille: u64,
    pub empreinte: Empreinte,
    /// À quoi il sert, selon celui qui envoie.
    #[serde(default)]
    pub contexte: serde_json::Value,
}

fn hacher(chemin: &Path) -> io::Result<(u64, Sha256)> {
    let mut hache = Sha256::new();
    let taille = io::copy(&mut std::fs::File::open(chemin)?, &mut hache)?;
    Ok((taille, hache))
}

async fn en_fond<T: Send + 'static>(
    f: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    spawn_blocking(f).await?
}

impl Annonce {
    /// Lit tout le fichier pour en prendre l'empreinte.
    pub async fn du_fichier(
        chemin: &Path,
        nom: &str,
        contexte: serde_json::Value,
    ) -> io::Result<Self> {
        let chemin = chemin.to_owned();
        let (taille, hache) = en_fond(move || hacher(&chemin)).await?;
        Ok(Self {
            nom: nom.into(),
            taille,
            empreinte: Empreinte(hache.finalize().into()),
            contexte,
        })
    }

    fn valable(&self) -> bool {
        let n = &self.nom;
        !n.is_empty()
            && n.len() <= NOM_MAX
            && n != "."
            && n != ".."
            && !n.contains(|c: char| c == '/' || c.is_control())
    }
}

/// Envoie ce qui manque à l'autre bout. Une coupure se rattrape en rappelant
/// cette fonction, ou avec [`envoyer_jusqu_au_bout`].
pub async fn envoyer(lien: &Lien, chemin: &Path, annonce: &Annonce) -> Result<()> {
    let entete = Entete {
        genre: FICHIER.into(),
        details: serde_json::to_value(annonce).map_err(|e| Erreur::Message(e.to_string()))?,
    };
    let mut flux = lien.ouvrir(entete).await?;
    let coupe = |e| match e {
        Erreur::Io(_) => Erreur::Coupee,
        e => e,
    };
    let depuis = message::lire::<Result<u64, RefusFichier>, _>(&mut flux)
        .await
        .map_err(coupe)??;
    let mut fichier = tokio::fs::File::open(chemin).await?;
    fichier.seek(SeekFrom::Start(depuis)).await?;
    let mut reste = annonce.taille.saturating_sub(depuis);
    let mut tampon = vec![0; 64 * 1024];
    while reste > 0 {
        let max = tampon
            .len()
            .min(usize::try_from(reste).unwrap_or(usize::MAX));
        let n = fichier.read(&mut tampon[..max]).await?;
        if n == 0 {
            // Il a raccourci depuis l'annonce.
            return Err(RefusFichier::Abime.into());
        }
        if flux.write_all(&tampon[..n]).await.is_err() {
            // L'autre bout a pu dire pourquoi avant de fermer.
            break;
        }
        reste -= n as u64;
    }
    let _ = flux.shutdown().await;
    Ok(message::lire::<Result<(), RefusFichier>, _>(&mut flux)
        .await
        .map_err(coupe)??)
}

/// Envoie un fichier en reprenant après chaque coupure. `prochain` attend un
/// lien vivant, et rend rien quand il n'y en aura plus.
pub async fn envoyer_jusqu_au_bout<F, A>(
    mut prochain: F,
    chemin: &Path,
    nom: &str,
    contexte: serde_json::Value,
) -> Result<Annonce>
where
    F: FnMut() -> A,
    A: Future<Output = Option<Lien>>,
{
    let mut annonce = Annonce::du_fichier(chemin, nom, contexte).await?;
    let mut echecs = 0;
    loop {
        let lien = prochain().await.ok_or(Erreur::Coupee)?;
        let erreur = match envoyer(&lien, chemin, &annonce).await {
            Ok(()) => return Ok(annonce),
            Err(e @ (Erreur::Coupee | Erreur::Delai)) => {
                // La fin du lien se sait un instant après celle du flux.
                if timeout(Duration::from_secs(1), lien.fin()).await.is_ok() {
                    continue;
                }
                e
            }
            Err(Erreur::Fichier(RefusFichier::Abime)) => {
                annonce = Annonce::du_fichier(chemin, nom, annonce.contexte).await?;
                RefusFichier::Abime.into()
            }
            Err(e) => return Err(e),
        };
        echecs += 1;
        if echecs == ECHECS_MAX {
            return Err(erreur);
        }
    }
}

/// Un fichier arrivé en entier, et vérifié.
#[derive(Debug, Clone, PartialEq)]
pub struct Recu {
    pub annonce: Annonce,
    /// À déplacer ou effacer par celui qui le reçoit : il prend de la place
    /// tant qu'il reste là.
    pub chemin: PathBuf,
}

/// Où arrivent les fichiers. Le dossier est à Binome seul : aucun conteneur ni
/// agent n'y écrit.
#[derive(Debug)]
pub struct Reception {
    dossier: PathBuf,
    /// Octets, au plus, pour tout le dossier.
    place: u64,
    /// La taille finale de ce qui arrive en ce moment.
    reserves: Mutex<HashMap<Empreinte, u64>>,
    /// Un seul à la fois écrit un fichier donné.
    verrous: Mutex<HashMap<Empreinte, Weak<tokio::sync::Mutex<()>>>>,
}

/// Rend la place réservée.
struct Reserve<'a>(&'a Reception, Empreinte);

impl Drop for Reserve<'_> {
    fn drop(&mut self) {
        self.0.reserves.lock().unwrap().remove(&self.1);
    }
}

impl Reception {
    pub fn nouvelle(dossier: PathBuf, place: u64) -> io::Result<Self> {
        prive::dossier(&dossier)?;
        Ok(Self {
            dossier,
            place,
            reserves: Mutex::default(),
            verrous: Mutex::default(),
        })
    }

    fn fini(&self, e: Empreinte) -> PathBuf {
        self.dossier.join(e.to_string())
    }

    fn partiel(&self, e: Empreinte) -> PathBuf {
        self.fini(e).with_extension(PARTIEL)
    }

    fn verrou(&self, e: Empreinte) -> Arc<tokio::sync::Mutex<()>> {
        let mut verrous = self.verrous.lock().unwrap();
        verrous.retain(|_, v| v.strong_count() > 0);
        if let Some(v) = verrous.get(&e).and_then(Weak::upgrade) {
            return v;
        }
        let neuf = Arc::default();
        verrous.insert(e, Arc::downgrade(&neuf));
        neuf
    }

    /// Compte ce qui est déjà là, et ce qui doit encore arriver.
    fn reserver(&self, a: &Annonce) -> Result<Reserve<'_>, RefusFichier> {
        let mut reserves = self.reserves.lock().unwrap();
        let mut occupe: u64 = reserves.values().sum();
        let lister = || -> io::Result<u64> {
            let mut somme = 0;
            for f in std::fs::read_dir(&self.dossier)? {
                let f = f?;
                let nom = f.file_name();
                let empreinte = Path::new(&nom)
                    .file_stem()
                    .and_then(|n| n.to_str()?.parse::<Empreinte>().ok());
                let compte = |e| e == a.empreinte || reserves.contains_key(&e);
                if !empreinte.is_some_and(compte) {
                    somme += f.metadata()?.len();
                }
            }
            Ok(somme)
        };
        occupe += lister().map_err(|_| RefusFichier::Ecriture)?;
        if occupe.saturating_add(a.taille) > self.place {
            return Err(RefusFichier::Place);
        }
        reserves.insert(a.empreinte, a.taille);
        Ok(Reserve(self, a.empreinte))
    }

    /// Reçoit le fichier d'un flux du genre [`FICHIER`]. Si la réponse finale
    /// se perd, l'autre bout le renverra : le même fichier peut donc arriver
    /// deux fois.
    pub async fn recevoir(&self, entrant: Entrant) -> Result<Recu> {
        let mut flux = entrant.flux;
        let annonce = serde_json::from_value::<Annonce>(entrant.entete.details)
            .ok()
            .filter(Annonce::valable);
        let fait = match annonce {
            Some(a) => self.ecrire(&mut flux, a).await,
            None => Err(RefusFichier::Annonce.into()),
        };
        let reponse = match &fait {
            Ok(_) => Ok(()),
            Err(Erreur::Fichier(r)) => Err(*r),
            Err(_) => return fait,
        };
        // Le fichier est là même si l'autre bout ne l'apprend pas.
        if message::ecrire(&mut flux, &reponse).await.is_ok() {
            let _ = flux.shutdown().await;
        }
        fait
    }

    async fn ecrire(&self, flux: &mut Flux, annonce: Annonce) -> Result<Recu> {
        let disque = |e: io::Error| {
            tracing::warn!("réception d'un fichier : {e}");
            Erreur::from(RefusFichier::Ecriture)
        };
        let verrou = self.verrou(annonce.empreinte);
        let _seul = verrou.lock().await;
        let _reserve = self.reserver(&annonce)?;
        let fini = self.fini(annonce.empreinte);
        let recu = |annonce| Recu {
            annonce,
            chemin: fini.clone(),
        };
        if fini.metadata().is_ok_and(|m| m.len() == annonce.taille) {
            message::ecrire(flux, &Ok::<_, RefusFichier>(annonce.taille)).await?;
            return Ok(recu(annonce));
        }

        let partiel = self.partiel(annonce.empreinte);
        let (chemin, taille) = (partiel.clone(), annonce.taille);
        let (fichier, depuis, mut hache) = en_fond(move || {
            let f = OpenOptions::new()
                .append(true)
                .create(true)
                .mode(0o600)
                .open(&chemin)?;
            if f.metadata()?.len() > taille {
                f.set_len(0)?;
            }
            let (depuis, hache) = hacher(&chemin)?;
            Ok((f, depuis, hache))
        })
        .await
        .map_err(disque)?;
        let mut fichier = tokio::fs::File::from_std(fichier);
        message::ecrire(flux, &Ok::<_, RefusFichier>(depuis)).await?;

        let mut reste = annonce.taille - depuis;
        let mut tampon = vec![0; 64 * 1024];
        while reste > 0 {
            let max = tampon
                .len()
                .min(usize::try_from(reste).unwrap_or(usize::MAX));
            let n = match flux.read(&mut tampon[..max]).await {
                Ok(n) if n > 0 => n,
                coupe => {
                    // Ce qui est arrivé servira à la reprise.
                    fichier.flush().await.map_err(disque)?;
                    return Err(coupe.err().map_or(Erreur::Coupee, Erreur::Io));
                }
            };
            fichier.write_all(&tampon[..n]).await.map_err(disque)?;
            hache.update(&tampon[..n]);
            reste -= n as u64;
        }
        fichier.flush().await.map_err(disque)?;
        if Empreinte(hache.finalize().into()) != annonce.empreinte {
            tokio::fs::remove_file(&partiel).await.map_err(disque)?;
            return Err(RefusFichier::Abime.into());
        }
        fichier.sync_all().await.map_err(disque)?;
        let (vers, dossier) = (fini.clone(), self.dossier.clone());
        en_fond(move || {
            std::fs::rename(partiel, vers)?;
            prive::synchroniser(&dossier)
        })
        .await
        .map_err(disque)?;
        Ok(recu(annonce))
    }

    /// Efface les fichiers commencés et laissés là depuis `age`.
    pub fn nettoyer(&self, age: Duration) -> io::Result<()> {
        let reserves = self.reserves.lock().unwrap();
        for f in std::fs::read_dir(&self.dossier)? {
            let chemin = f?.path();
            let en_cours = |e: &Empreinte| self.partiel(*e) == chemin;
            if chemin.extension().is_none_or(|e| e != PARTIEL) || reserves.keys().any(en_cours) {
                continue;
            }
            let touche = chemin.metadata()?.modified()?;
            if SystemTime::now()
                .duration_since(touche)
                .is_ok_and(|d| d >= age)
            {
                std::fs::remove_file(&chemin)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_verrous_ne_s_accumulent_pas() {
        let d = tempfile::tempdir().unwrap();
        let r = Reception::nouvelle(d.path().into(), 0).unwrap();
        let (a, b) = (Empreinte::de(b"a"), Empreinte::de(b"b"));
        let tenu = r.verrou(a);
        assert!(Arc::ptr_eq(&tenu, &r.verrou(a)));
        drop(r.verrou(b));
        r.verrou(a);
        assert_eq!(r.verrous.lock().unwrap().len(), 1);
    }
}
