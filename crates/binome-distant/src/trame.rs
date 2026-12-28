//! Ce qui passe dans un flux « conteneur » : un genre (un octet), une longueur
//! (quatre), puis le contenu.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;

use binome_langue::tr;
use binome_maitre::sous::SousConteneur;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Un contenu plus long est une erreur.
pub(crate) const CONTENU_MAX: usize = 1 << 20;
/// Un morceau d'entrée ou de sortie.
pub(crate) const LOT: usize = 16_384;
/// L'entrée envoyée et pas encore avalée par le programme, au plus : au-delà,
/// il faut attendre une [`Trame::Place`]. Le PC lit ainsi toujours la suite, et
/// apprend un arrêt même si le programme ne lit plus rien.
pub(crate) const FENETRE: usize = 256 * 1024;

/// Des variables et leur valeur, que rien n'écrit dans un journal.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secrets(pub BTreeMap<String, String>);

impl fmt::Debug for Secrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

/// Une image que Binome fabrique : le PC la fait lui-même si elle lui manque.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    /// Celui de [`binome_agents::container::ensure_image_within`].
    pub nom: String,
    pub containerfile: String,
    /// L'image que le serveur attend de ce nom et de ce texte.
    pub etiquette: String,
}

/// Un sous-conteneur à lancer sur le PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Travail {
    /// Au hasard : ce que le PC redonne en ouvrant une socket.
    pub id: String,
    /// `sockets` est choisi par le PC.
    pub sous: SousConteneur,
    pub secrets: Secrets,
    /// Les sockets du serveur que le conteneur trouve dans `/run/binome`.
    pub sockets: Vec<String>,
}

/// Ce que trouve un harness dans son dossier personnel : ses consignes et sa
/// connexion. Les fichiers déjà là qui ne sont pas cités restent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Foyer {
    pub harness: String,
    /// Leur chemin dans ce dossier, et leur contenu.
    pub fichiers: BTreeMap<String, String>,
}

impl fmt::Debug for Foyer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Foyer")
            .field(&self.harness)
            .field(&self.fichiers.keys())
            .finish()
    }
}

/// Ce que le PC accepte.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offre {
    /// Absent : tous les projets.
    pub projets: Option<BTreeSet<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trame {
    // Vers le PC. La première est `Image`, `Foyer`, `Travail` ou `Gel`.
    Image(Image),
    Foyer(Foyer),
    Travail(Box<Travail>),
    Entree(Vec<u8>),
    FinEntree,
    // Vers le serveur, jusqu'à `Fin` ou `Refus`.
    /// Le programme a avalé autant d'octets.
    Place(u32),
    /// Une étape longue, à montrer.
    Etape(String),
    Sortie(Vec<u8>),
    Erreurs(Vec<u8>),
    /// Le code du programme.
    Fin(i32),
    /// Rien n'a été lancé, et pourquoi.
    Refus(String),
    /// Fige les conteneurs du projet tant que ce flux tient ; le PC redit la
    /// même chose quand c'est fait.
    Gel,
    /// La réponse à un flux [`crate::OFFRE`].
    Offre(Offre),
    // De la commande locale au comptoir, en premier.
    Secrets(Secrets),
    Arret,
}

fn mauvaise(quoi: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, quoi)
}

fn json<T: DeserializeOwned>(octets: &[u8]) -> io::Result<T> {
    serde_json::from_slice(octets).map_err(mauvaise)
}

fn texte(octets: Vec<u8>) -> io::Result<String> {
    String::from_utf8(octets).map_err(mauvaise)
}

fn nombre(octets: &[u8]) -> io::Result<[u8; 4]> {
    octets.try_into().map_err(mauvaise)
}

impl Trame {
    fn coder(&self) -> io::Result<(u8, Vec<u8>)> {
        Ok(match self {
            Trame::Image(i) => (1, serde_json::to_vec(i)?),
            Trame::Travail(t) => (2, serde_json::to_vec(t)?),
            Trame::Entree(o) => (3, o.clone()),
            Trame::FinEntree => (4, vec![]),
            Trame::Place(n) => (5, n.to_be_bytes().to_vec()),
            Trame::Etape(t) => (6, t.clone().into()),
            Trame::Sortie(o) => (7, o.clone()),
            Trame::Erreurs(o) => (8, o.clone()),
            Trame::Fin(code) => (9, code.to_be_bytes().to_vec()),
            Trame::Refus(t) => (10, t.clone().into()),
            Trame::Secrets(s) => (11, serde_json::to_vec(s)?),
            Trame::Arret => (12, vec![]),
            Trame::Foyer(f) => (13, serde_json::to_vec(f)?),
            Trame::Offre(o) => (14, serde_json::to_vec(o)?),
            Trame::Gel => (15, vec![]),
        })
    }

    fn decoder(genre: u8, octets: Vec<u8>) -> io::Result<Self> {
        Ok(match genre {
            1 => Trame::Image(json(&octets)?),
            2 => Trame::Travail(json(&octets)?),
            3 => Trame::Entree(octets),
            4 => Trame::FinEntree,
            5 => Trame::Place(u32::from_be_bytes(nombre(&octets)?)),
            6 => Trame::Etape(texte(octets)?),
            7 => Trame::Sortie(octets),
            8 => Trame::Erreurs(octets),
            9 => Trame::Fin(i32::from_be_bytes(nombre(&octets)?)),
            10 => Trame::Refus(texte(octets)?),
            11 => Trame::Secrets(json(&octets)?),
            12 => Trame::Arret,
            13 => Trame::Foyer(json(&octets)?),
            14 => Trame::Offre(json(&octets)?),
            15 => Trame::Gel,
            autre => return Err(mauvaise(tr!("trame inconnue : {autre}"))),
        })
    }

    pub async fn ecrire(&self, vers: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
        let (genre, contenu) = self.coder()?;
        if contenu.len() > CONTENU_MAX {
            return Err(mauvaise("trame trop longue"));
        }
        let mut octets = vec![genre];
        octets.extend((contenu.len() as u32).to_be_bytes());
        octets.extend(contenu);
        vers.write_all(&octets).await?;
        vers.flush().await
    }

    /// La suivante ; rien si l'autre bout a fini entre deux trames.
    pub async fn lire(de: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<Self>> {
        let mut genre = [0];
        if de.read(&mut genre).await? == 0 {
            return Ok(None);
        }
        let longueur = de.read_u32().await? as usize;
        if longueur > CONTENU_MAX {
            return Err(mauvaise("trame trop longue"));
        }
        let mut contenu = vec![0; longueur];
        de.read_exact(&mut contenu).await?;
        Self::decoder(genre[0], contenu).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toutes() -> Vec<Trame> {
        let secrets = Secrets(BTreeMap::from([("CLE".into(), "motus".into())]));
        vec![
            Trame::Image(Image {
                nom: "pi".into(),
                containerfile: "FROM x".into(),
                etiquette: "binome-pi:1".into(),
            }),
            Trame::Travail(Box::new(Travail {
                id: "t1".into(),
                sous: SousConteneur::nouveau("a", "img:1"),
                secrets: secrets.clone(),
                sockets: vec!["proxy.sock".into()],
            })),
            Trame::Entree(vec![0, 255]),
            Trame::FinEntree,
            Trame::Place(70_000),
            Trame::Etape("Fabrication…".into()),
            Trame::Sortie(vec![]),
            Trame::Erreurs(vec![1; CONTENU_MAX]),
            Trame::Fin(-3),
            Trame::Refus("Non.".into()),
            Trame::Secrets(secrets),
            Trame::Arret,
            Trame::Foyer(Foyer {
                harness: "pi".into(),
                fichiers: BTreeMap::from([("a/JETON".into(), "motus".into())]),
            }),
            Trame::Gel,
            Trame::Offre(Offre::default()),
            Trame::Offre(Offre {
                projets: Some(["p1".to_string()].into()),
            }),
        ]
    }

    #[tokio::test]
    async fn chaque_trame_arrive_telle_quelle() {
        let mut octets = Vec::new();
        for t in toutes() {
            t.ecrire(&mut octets).await.unwrap();
        }
        let mut lu = octets.as_slice();
        for t in toutes() {
            assert_eq!(Trame::lire(&mut lu).await.unwrap(), Some(t));
        }
        assert_eq!(Trame::lire(&mut lu).await.unwrap(), None);
    }

    #[tokio::test]
    async fn une_trame_coupee_fausse_ou_enorme_est_une_erreur() {
        let mut trop = Vec::new();
        let enorme = Trame::Sortie(vec![0; CONTENU_MAX + 1]);
        assert!(enorme.ecrire(&mut trop).await.is_err());
        assert!(trop.is_empty());
        let max = (CONTENU_MAX as u32 + 1).to_be_bytes();
        for faux in [
            &[7][..],
            &[7, 0, 0, 0, 2, 1],
            &[99, 0, 0, 0, 0],
            &[5, 0, 0, 0, 1, 1],
            &[6, 0, 0, 0, 1, 255],
            &[2, 0, 0, 0, 1, b'{'],
            &[7, max[0], max[1], max[2], max[3]],
        ] {
            let mut lu = faux;
            assert!(Trame::lire(&mut lu).await.is_err(), "{faux:?}");
        }
    }

    #[test]
    fn un_secret_ne_s_ecrit_pas_dans_un_journal() {
        let dit = format!("{:?}", toutes());
        assert!(dit.contains("CLE") && dit.contains("JETON") && !dit.contains("motus"));
    }
}
