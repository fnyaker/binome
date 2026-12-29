//! Le dossier d'un projet sur une autre machine (docs/miroir.md).
//!
//! Le projet est au serveur. Le PC en tient un miroir, où travaillent les
//! conteneurs lancés là-bas. Un échange ramène au projet ce qui a changé sur
//! le PC, puis y porte ce qui a changé ailleurs. Git réunit les deux
//! (`binome-partage`) ; ici, seulement qui parle quand.
//!
//! Un échange ne suppose rien d'un flux, sinon que ses octets arrivent dans
//! l'ordre. Coupé n'importe où, il ne perd rien : le suivant reprend.

mod pont;
mod poste;
mod trame;

use binome_langue::tr;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;

use binome_partage::{Arrivee, Depot, Ecart, Echec, Limites, Reunion};
use serde::{Deserialize, Serialize};

pub use pont::sur_un_flux;
pub use poste::Poste;

#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    #[error(transparent)]
    Partage(#[from] Echec),
    #[error("{}", tr!("La liaison a été coupée : {}", .0))]
    Flux(#[from] std::io::Error),
    #[error("{}", tr!("L'autre machine a répondu : {}", .0))]
    Distante(String),
    #[error("{}", tr!("L'autre machine ne parle pas la même version de Binome."))]
    Protocole,
}

/// Au plus autant d'allers-retours par échange, quand on écrit en même temps
/// des deux côtés.
const TOURS: usize = 4;

/// Ce qu'un échange a fait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Echange {
    /// Ce qu'est devenu le travail fait sur le PC.
    pub reunion: Reunion,
    /// Les fichiers changés sur le PC : le travail fait ailleurs.
    pub portes: Vec<String>,
    /// Ce qui ne part pas du PC ; les 500 premiers.
    pub ecarts: Vec<Ecart>,
    /// Ces fichiers changent encore sur le PC : au prochain échange.
    pub remis: Vec<String>,
}

/// Du serveur au PC.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Ordre {
    /// Commence un tour.
    Montrer {
        /// Le serveur connaît ce miroir.
        connu: bool,
        /// Le résultat du tour d'avant n'est peut-être pas arrivé : l'état du
        /// PC auquel il s'applique.
        en_suspens: Option<String>,
        /// Ce que le serveur a déjà.
        connus: Vec<String>,
    },
    /// Un paquet suit : le faire entrer dans le miroir.
    Poser,
}

/// Du PC au serveur.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Reponse {
    /// Pas de miroir ici. `connus` : ce que le PC a déjà.
    Absent {
        connus: Vec<String>,
    },
    /// Il manque le résultat du tour d'avant.
    Suspens {
        connus: Vec<String>,
    },
    /// Un paquet suit : l'état du miroir.
    Etat {
        connus: Vec<String>,
        ecarts: Vec<Ecart>,
    },
    /// Le paquet est posé.
    Pose {
        recus: Vec<String>,
    },
    /// Rien n'est posé : ces fichiers viennent de changer.
    Occupe {
        chemins: Vec<String>,
    },
    Erreur {
        texte: String,
    },
}

/// Un paquet passe par un fichier : le dépôt n'est pas tenu occupé par un
/// réseau lent.
fn envoyer_paquet(
    depot: &Depot,
    id: &str,
    connus: &[String],
    vers: &mut impl Write,
) -> Result<(), Erreur> {
    let mut paquet = tempfile::tempfile()?;
    depot.envoyer(id, connus, &mut paquet)?;
    paquet.rewind()?;
    Ok(trame::envoyer(vers, &mut paquet)?)
}

fn recevoir_paquet(
    depot: &Depot,
    id: &str,
    de: &mut impl Read,
    max: u64,
) -> Result<String, Erreur> {
    let mut paquet: File = tempfile::tempfile()?;
    if !trame::recevoir(de, &mut paquet, max)? {
        return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
    }
    paquet.rewind()?;
    Ok(depot.recevoir(id, Arrivee::Suite, paquet, max)?)
}

/// Le bout du serveur. `depot` : celui du projet ; `id` : le nom du miroir
/// dans ce dépôt, un par machine. Un seul échange à la fois par miroir.
///
/// Bloquant : voir [`sur_un_flux`].
pub fn echanger(
    depot: &Depot,
    id: &str,
    projet: &Path,
    message: &str,
    de: &mut impl Read,
    vers: &mut impl Write,
) -> Result<Echange, Erreur> {
    let max = Limites::default().total;
    let mut portes = Vec::new();
    let mut entres = Vec::new();
    let mut tours = 0;
    loop {
        tours += 1;
        let etat = depot.etat(id)?;
        let montrer = Ordre::Montrer {
            connu: etat.is_some(),
            en_suspens: etat.filter(|e| e.a_poser).map(|e| e.dernier),
            connus: depot.connus()?,
        };
        trame::dire(vers, &montrer)?;
        let mut fait = None;
        let connus = match ecouter(de)? {
            Reponse::Absent { connus } => {
                if depot.etat(id)?.is_none() {
                    depot.ouvrir_ailleurs(id, projet)?;
                }
                connus
            }
            Reponse::Suspens { connus } => connus,
            Reponse::Etat { connus, ecarts } => {
                recevoir_paquet(depot, id, de, max)?;
                let mut reunion = depot.reunir(id, projet, message)?;
                if let Reunion::Faite(chemins) = &mut reunion {
                    entres.append(chemins);
                    entres.sort();
                    entres.dedup();
                }
                fait = Some((reunion, ecarts));
                connus
            }
            _ => return Err(Erreur::Protocole),
        };
        let mut remis = Vec::new();
        // Des marques encore là, ou rien de neuf : rien à porter.
        if fait.is_none() || depot.etat(id)?.is_some_and(|e| e.a_poser) {
            trame::dire(vers, &Ordre::Poser)?;
            envoyer_paquet(depot, id, &connus, vers)?;
            match ecouter(de)? {
                Reponse::Pose { recus } => portes.extend(recus),
                Reponse::Occupe { chemins } => remis = chemins,
                _ => return Err(Erreur::Protocole),
            }
        }
        // Un miroir refait, ou rattrapé, se montre ensuite.
        let encore = fait.is_none() || !remis.is_empty();
        if encore && tours < TOURS {
            continue;
        }
        let (mut reunion, ecarts) = fait.ok_or(Erreur::Protocole)?;
        if !entres.is_empty() && matches!(reunion, Reunion::Rien | Reunion::Faite(_)) {
            reunion = Reunion::Faite(entres);
        }
        portes.sort();
        portes.dedup();
        return Ok(Echange {
            reunion,
            portes,
            ecarts,
            remis,
        });
    }
}

fn ecouter(de: &mut impl Read) -> Result<Reponse, Erreur> {
    match trame::entendre(de)? {
        Some(Reponse::Erreur { texte }) => Err(Erreur::Distante(texte.chars().take(500).collect())),
        Some(reponse) => Ok(reponse),
        None => Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into()),
    }
}

#[cfg(test)]
mod tests;
