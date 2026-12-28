//! Les messages entre le bureau et la page (`docs/hublot.md`, § 2).

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::qualite::Qualite;

/// La sorte des messages qui vont vers le bureau.
const VERS_BUREAU: u8 = 16;

/// Comment une image est codée.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    /// H.264, Annex B.
    H264,
    /// Une bande de l'écran en JPEG.
    Jpeg,
}

/// Un bouton de la souris.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bouton {
    Gauche,
    Milieu,
    Droit,
}

/// Une partie de l'écran, en points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Zone {
    pub x: u32,
    pub y: u32,
    pub largeur: u32,
    pub hauteur: u32,
}

/// Un message du bureau vers la page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VersPage {
    Image {
        codec: Codec,
        cle: bool,
        numero: u32,
        largeur: u16,
        hauteur: u16,
        haut: u16,
        bande: u16,
        octets: Vec<u8>,
    },
    /// Le dessin du pointeur ; un PNG vide le cache.
    Pointeur {
        x: u16,
        y: u16,
        png: Vec<u8>,
    },
    Etat {
        largeur: u16,
        hauteur: u16,
        codec: Codec,
        images: u32,
        debit: u32,
    },
    Capture {
        id: u32,
        png: Vec<u8>,
    },
    Reponse {
        id: u32,
        erreur: Option<String>,
    },
}

#[derive(Serialize, Deserialize)]
struct EtatJson {
    largeur: u16,
    hauteur: u16,
    codec: Codec,
    images: u32,
    debit: u32,
}

#[derive(Serialize, Deserialize)]
struct ReponseJson {
    id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    erreur: Option<String>,
}

fn ajouter_json(octets: &mut Vec<u8>, valeur: &impl Serialize) {
    serde_json::to_writer(octets, valeur).expect("un message s'écrit toujours en JSON");
}

fn lire_json<'a, T: Deserialize<'a>>(octets: &'a [u8]) -> Result<T, String> {
    serde_json::from_slice(octets).map_err(|e| format!("JSON illisible : {e}"))
}

/// Prend les premiers octets de `reste`.
fn prendre<const N: usize>(reste: &mut &[u8]) -> Result<[u8; N], String> {
    let (debut, suite) = reste.split_first_chunk().ok_or("message coupé")?;
    *reste = suite;
    Ok(*debut)
}

fn u16_de(reste: &mut &[u8]) -> Result<u16, String> {
    prendre(reste).map(u16::from_be_bytes)
}

fn u32_de(reste: &mut &[u8]) -> Result<u32, String> {
    prendre(reste).map(u32::from_be_bytes)
}

impl VersPage {
    pub fn en_octets(&self) -> Vec<u8> {
        match self {
            Self::Image {
                codec,
                cle,
                numero,
                largeur,
                hauteur,
                haut,
                bande,
                octets,
            } => {
                let codec = match codec {
                    Codec::H264 => 1,
                    Codec::Jpeg => 2,
                };
                let mut o = Vec::with_capacity(15 + octets.len());
                o.extend([1, codec, u8::from(*cle)]);
                o.extend(numero.to_be_bytes());
                for n in [largeur, hauteur, haut, bande] {
                    o.extend(n.to_be_bytes());
                }
                o.extend_from_slice(octets);
                o
            }
            Self::Pointeur { x, y, png } => {
                let mut o = vec![2];
                o.extend(x.to_be_bytes());
                o.extend(y.to_be_bytes());
                o.extend_from_slice(png);
                o
            }
            &Self::Etat {
                largeur,
                hauteur,
                codec,
                images,
                debit,
            } => {
                let mut o = vec![3];
                let etat = EtatJson {
                    largeur,
                    hauteur,
                    codec,
                    images,
                    debit,
                };
                ajouter_json(&mut o, &etat);
                o
            }
            Self::Capture { id, png } => {
                let mut o = vec![4];
                o.extend(id.to_be_bytes());
                o.extend_from_slice(png);
                o
            }
            Self::Reponse { id, erreur } => {
                let mut o = vec![5];
                let reponse = ReponseJson {
                    id: *id,
                    erreur: erreur.clone(),
                };
                ajouter_json(&mut o, &reponse);
                o
            }
        }
    }

    pub fn lire(octets: &[u8]) -> Result<Self, String> {
        let mut reste = octets;
        let r = &mut reste;
        let [sorte] = prendre(r)?;
        Ok(match sorte {
            1 => {
                let [codec, drapeaux] = prendre(r)?;
                Self::Image {
                    codec: match codec {
                        1 => Codec::H264,
                        2 => Codec::Jpeg,
                        _ => return Err(format!("codec inconnu : {codec}")),
                    },
                    cle: drapeaux & 1 == 1,
                    numero: u32_de(r)?,
                    largeur: u16_de(r)?,
                    hauteur: u16_de(r)?,
                    haut: u16_de(r)?,
                    bande: u16_de(r)?,
                    octets: reste.to_vec(),
                }
            }
            2 => Self::Pointeur {
                x: u16_de(r)?,
                y: u16_de(r)?,
                png: reste.to_vec(),
            },
            3 => {
                let e: EtatJson = lire_json(reste)?;
                Self::Etat {
                    largeur: e.largeur,
                    hauteur: e.hauteur,
                    codec: e.codec,
                    images: e.images,
                    debit: e.debit,
                }
            }
            4 => Self::Capture {
                id: u32_de(r)?,
                png: reste.to_vec(),
            },
            5 => {
                let ReponseJson { id, erreur } = lire_json(reste)?;
                Self::Reponse { id, erreur }
            }
            _ => return Err(format!("sorte de message inconnue : {sorte}")),
        })
    }
}

/// Un message de la page (ou du moteur) vers le bureau.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum VersBureau {
    Regarder {
        /// Le préféré d'abord. Vide si la page n'en a cité aucun de connu.
        #[serde(deserialize_with = "codecs_connus")]
        codecs: Vec<Codec>,
        qualite: Qualite,
    },
    Arreter,
    Cle,
    Recu {
        numero: u32,
        octets: u64,
        ms: u64,
    },
    /// Telle que demandée : voir [`borner_taille`].
    Taille {
        largeur: u32,
        hauteur: u32,
    },
    Souris {
        x: f64,
        y: f64,
    },
    Bouton {
        bouton: Bouton,
        bas: bool,
    },
    Molette {
        dx: f64,
        dy: f64,
    },
    Touche {
        code: String,
        bas: bool,
    },
    Texte {
        texte: String,
    },
    /// Pas encore vérifiés : voir [`crate::gestes::preparer`].
    Gestes {
        id: u32,
        gestes: Value,
    },
    Capture {
        id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        zone: Option<Zone>,
        /// Réduite pour que son plus grand côté ne le dépasse pas.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cote: Option<u32>,
    },
    /// Lance une commande dans le bureau, sans l'attendre.
    Lancer {
        id: u32,
        commande: String,
    },
    /// La main change : ce qui est tenu se relâche, les gestes en cours
    /// s'arrêtent.
    Relacher,
}

/// Une page plus récente peut citer un codec que ce bureau ne connaît pas.
fn codecs_connus<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Codec>, D::Error> {
    let cites = Vec::<Value>::deserialize(d)?;
    Ok(cites
        .into_iter()
        .filter_map(|c| serde_json::from_value(c).ok())
        .collect())
}

/// Un message vers le bureau qui n'a pas été compris.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refus {
    /// L'`id` de la demande, s'il y en a un : une réponse est attendue.
    pub id: Option<u32>,
    pub raison: String,
}

impl VersBureau {
    /// Ce message agit-il sur le bureau ? Il faut alors avoir la main.
    pub fn agit(&self) -> bool {
        !matches!(
            self,
            Self::Regarder { .. }
                | Self::Arreter
                | Self::Cle
                | Self::Recu { .. }
                | Self::Capture { .. }
        )
    }

    /// La demande attend une réponse, sous ce numéro.
    pub fn id(&self) -> Option<u32> {
        match self {
            Self::Gestes { id, .. } | Self::Capture { id, .. } | Self::Lancer { id, .. } => {
                Some(*id)
            }
            _ => None,
        }
    }

    pub(crate) fn numeroter(&mut self, n: u32) {
        if let Self::Gestes { id, .. } | Self::Capture { id, .. } | Self::Lancer { id, .. } = self {
            *id = n;
        }
    }

    pub fn en_octets(&self) -> Vec<u8> {
        let mut octets = vec![VERS_BUREAU];
        ajouter_json(&mut octets, self);
        octets
    }

    pub fn lire(octets: &[u8]) -> Result<Self, Refus> {
        let sans_id = |raison| Refus { id: None, raison };
        let json = match octets {
            [VERS_BUREAU, json @ ..] => json,
            [sorte, ..] => return Err(sans_id(format!("sorte de message inconnue : {sorte}"))),
            [] => return Err(sans_id("message vide".into())),
        };
        let valeur: Value = lire_json(json).map_err(sans_id)?;
        let id = valeur["id"].as_u64().and_then(|id| u32::try_from(id).ok());
        serde_json::from_value(valeur).map_err(|e| Refus {
            id,
            raison: format!("Message mal fait : {e}"),
        })
    }
}

/// La taille d'une image réduite pour que son plus grand côté fasse `cote` au
/// plus ; jamais agrandie, jamais vide.
pub fn reduite(largeur: u32, hauteur: u32, cote: Option<u32>) -> (u32, u32) {
    let grand = largeur.max(hauteur);
    let Some(cote) = cote.filter(|c| *c < grand) else {
        return (largeur, hauteur);
    };
    let (n, grand) = (u64::from(cote), u64::from(grand));
    let reduire = |x: u32| ((u64::from(x) * n + grand / 2) / grand).max(1) as u32;
    (reduire(largeur), reduire(hauteur))
}

/// La taille d'écran la plus proche que le bureau accepte : 320 à 3840 par 240
/// à 2160, paire.
pub fn borner_taille(largeur: u32, hauteur: u32) -> (u16, u16) {
    let borner = |n: u32, min: u16, max: u16| {
        let n = u16::try_from(n).unwrap_or(u16::MAX).clamp(min, max);
        n - n % 2
    };
    (borner(largeur, 320, 3840), borner(hauteur, 240, 2160))
}
