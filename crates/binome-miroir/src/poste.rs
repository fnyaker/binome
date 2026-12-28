//! Le bout du PC : il tient les miroirs, et ne fait que ce qu'on lui demande.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use binome_partage::{Depot, Echec, Limites};

use crate::{Erreur, Ordre, Reponse, envoyer_paquet, recevoir_paquet, trame};

/// Le nom du miroir dans son dépôt, sur ce PC.
const MIROIR: &str = "miroir";
/// Au plus autant d'écarts montrés.
const MAX_ECARTS: usize = 500;

/// Les miroirs de cette machine, un dossier par projet.
pub struct Poste {
    racine: PathBuf,
    /// Un seul échange à la fois par projet.
    tenus: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl Poste {
    /// `racine` : un dossier à Binome.
    pub fn nouveau(racine: impl Into<PathBuf>) -> Self {
        Self {
            racine: racine.into(),
            tenus: Mutex::default(),
        }
    }

    /// Le dossier où travaillent les conteneurs de ce projet. Il n'existe
    /// qu'après un premier échange. Refuse un id qui sortirait de la racine :
    /// il vient d'une autre machine.
    pub fn dossier(&self, projet: &str) -> Result<PathBuf, Erreur> {
        Ok(self.place(projet)?.join("dossier"))
    }

    fn place(&self, projet: &str) -> Result<PathBuf, Erreur> {
        let sur = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if projet.is_empty() || projet.len() > 100 || !projet.chars().all(sur) {
            return Err(Echec::Inconnu.into());
        }
        Ok(self.racine.join(projet))
    }

    fn tenir(&self, projet: &str) -> Arc<Mutex<()>> {
        let mut tenus = self.tenus.lock().unwrap_or_else(PoisonError::into_inner);
        tenus.entry(projet.into()).or_default().clone()
    }

    /// Répond au serveur jusqu'à ce qu'il ferme. Bloquant : voir
    /// [`crate::sur_un_flux`].
    pub fn servir(
        &self,
        projet: &str,
        de: &mut impl Read,
        vers: &mut impl Write,
    ) -> Result<(), Erreur> {
        let place = self.place(projet)?;
        let tenu = self.tenir(projet);
        let _tenu = tenu.lock().unwrap_or_else(PoisonError::into_inner);
        let fait = repondre(&place, de, vers);
        if let Err(e) = &fait {
            // Il ne l'entendra pas si c'est la liaison qui a lâché.
            let texte = e.to_string();
            let _ = trame::dire(vers, &Reponse::Erreur { texte });
        }
        fait
    }

    /// Efface le miroir d'un projet, et ce qui n'en est pas revenu.
    pub fn oublier(&self, projet: &str) -> Result<(), Erreur> {
        let place = self.place(projet)?;
        let tenu = self.tenir(projet);
        let _tenu = tenu.lock().unwrap_or_else(PoisonError::into_inner);
        match std::fs::remove_dir_all(place) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

fn repondre(place: &Path, de: &mut impl Read, vers: &mut impl Write) -> Result<(), Erreur> {
    std::fs::create_dir_all(place)?;
    let max = Limites::default().total;
    let depot = Depot::ouvrir(&place.join("depot"), Limites::default())?;
    let dossier = place.join("dossier");
    while let Some(ordre) = trame::entendre(de)? {
        let Ordre::Montrer {
            connu,
            en_suspens,
            connus,
        } = ordre
        else {
            return Err(Erreur::Protocole);
        };
        if dossier.exists() && !connu {
            // Le serveur a perdu la mémoire de ce miroir : il ne sait plus ce
            // qui est neuf. On en refait un, l'ancien reste à côté.
            mettre_de_cote(place, &dossier)?;
            depot.retirer(MIROIR)?;
        }
        let etat = depot.etat(MIROIR)?.filter(|_| dossier.exists());
        let reponse = match etat {
            None => Reponse::Absent {
                connus: depot.connus()?,
            },
            Some(e) if !e.a_poser && en_suspens.as_ref() == Some(&e.dernier) => Reponse::Suspens {
                connus: depot.connus()?,
            },
            Some(_) => {
                let mut ecarts = depot.sauver(MIROIR, &dossier)?.ecarts;
                ecarts.truncate(MAX_ECARTS);
                // Après : ce qui vient d'être gardé ne lui sera pas renvoyé.
                let connus = depot.connus()?;
                Reponse::Etat { connus, ecarts }
            }
        };
        trame::dire(vers, &reponse)?;
        if let Reponse::Etat { .. } = reponse {
            envoyer_paquet(&depot, MIROIR, &connus, vers)?;
        }
        match trame::entendre(de)? {
            None => return Ok(()),
            Some(Ordre::Poser) => {}
            Some(_) => return Err(Erreur::Protocole),
        }
        recevoir_paquet(&depot, MIROIR, de, max)?;
        let pose = if let Reponse::Absent { .. } = reponse {
            refaire(&depot, place, &dossier).map(|()| Vec::new())
        } else {
            depot.avancer(MIROIR, &dossier)
        };
        let reponse = match pose {
            Ok(recus) => Reponse::Pose { recus },
            Err(Echec::Occupe(chemins)) => Reponse::Occupe { chemins },
            Err(e) => return Err(e.into()),
        };
        trame::dire(vers, &reponse)?;
    }
    Ok(())
}

/// Fait le dossier à côté, puis le met en place d'un coup : à moitié fait, il
/// passerait pour un dossier où l'on a effacé des fichiers.
fn refaire(depot: &Depot, place: &Path, dossier: &Path) -> Result<(), Echec> {
    let neuf = place.join("neuf");
    if neuf.exists() {
        std::fs::remove_dir_all(&neuf)?;
    }
    depot.refaire(MIROIR, &neuf)?;
    Ok(std::fs::rename(neuf, dossier)?)
}

fn mettre_de_cote(place: &Path, dossier: &Path) -> Result<(), Erreur> {
    let libre = (1..)
        .map(|n| place.join(format!("ancien-{n}")))
        .find(|p| !p.exists())
        .expect("un nom libre");
    Ok(std::fs::rename(dossier, libre)?)
}
