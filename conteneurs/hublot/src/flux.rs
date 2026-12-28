//! Ce qu'une page regarde : quand demander une image, quand et comment l'envoyer.

use binome_hublot::messages::{Codec, VersPage};
use binome_hublot::qualite::{Qualite, Regulateur};

use crate::bureau::{Bureau, Image};
use crate::video::{H264, Reglage, jpeg};

/// L'écran ne bouge plus depuis ce temps : l'image repart, nette.
const REPOS_MS: u64 = 300;
/// La netteté de cette dernière image.
const NETTETE_REPOS: u32 = 12;
/// Après une image refusée par le bureau, le temps d'un changement de taille.
const REPRISE_MS: u64 = 50;
/// La hauteur des bandes JPEG.
const BANDE: u16 = 64;

pub struct Flux {
    codec: Codec,
    regulateur: Regulateur,
    encodeur: Option<H264>,
    numero: u32,
    /// Le dernier état dit à la page.
    dit: Option<VersPage>,
    /// L'image la plus récente du bureau, et celle d'avant : l'une des deux est
    /// la dernière partie.
    image: Option<Image>,
    avant: Option<Image>,
    /// Une image demandée au bureau.
    demande: Option<u64>,
    /// `image` n'est pas encore partie.
    a_envoyer: bool,
    cle: bool,
    /// `image` est partie moins nette qu'au repos.
    floue: bool,
    /// Pour le JPEG, les bandes dans ce cas.
    bandes_floues: Vec<bool>,
    derniere: u64,
    /// Rien ne part avant : images par seconde et débit.
    pas_avant: u64,
}

impl Flux {
    pub fn new(codecs: &[Codec], qualite: Qualite, maintenant: u64) -> Self {
        Self {
            // Toute page sait lire le JPEG.
            codec: codecs.first().copied().unwrap_or(Codec::Jpeg),
            regulateur: Regulateur::new(qualite, maintenant),
            encodeur: None,
            numero: 0,
            dit: None,
            image: None,
            avant: None,
            demande: None,
            a_envoyer: false,
            cle: true,
            floue: false,
            bandes_floues: Vec::new(),
            derniere: maintenant,
            pas_avant: 0,
        }
    }

    /// La page change de qualité ou de codec : la numérotation continue, pour
    /// qu'un `recu` en route ne parle pas d'une autre image.
    pub fn remplacer(&mut self, nouveau: Self) {
        let ancien = std::mem::replace(self, nouveau);
        self.numero = ancien.numero;
        self.demande = ancien.demande;
        self.a_envoyer = ancien.image.is_some();
        self.image = ancien.image;
    }

    pub fn cle(&mut self, maintenant: u64) {
        self.cle = true;
        self.regulateur.cle_demandee(maintenant);
    }

    pub fn recu(&mut self, numero: u32, octets: u64, ms: u64, maintenant: u64) {
        self.regulateur.recu(numero, octets, ms, maintenant);
    }

    pub fn demande(&self) -> Option<u64> {
        self.demande
    }

    /// Le bureau a répondu à la demande en cours.
    pub fn arrivee(&mut self, image: Option<Image>, maintenant: u64) {
        self.demande = None;
        let Some(image) = image else {
            self.pas_avant = self.pas_avant.max(maintenant + REPRISE_MS);
            return;
        };
        self.avant = self.image.replace(image);
        self.a_envoyer = true;
    }

    /// Fait ce qui peut l'être maintenant. `libre` : tout ce qui devait partir
    /// est parti. Rend l'heure où revenir, si rien n'arrive avant.
    pub fn avancer(
        &mut self,
        bureau: &mut Bureau,
        libre: bool,
        maintenant: u64,
        envoyer: &mut impl FnMut(&VersPage),
    ) -> Result<Option<u64>, String> {
        let consigne = self.regulateur.consigne(maintenant);
        self.cle |= consigne.cle;
        let (largeur, hauteur) = bureau.etat.taille;
        let etat = VersPage::Etat {
            largeur,
            hauteur,
            codec: self.codec,
            images: consigne.images,
            debit: consigne.debit,
        };
        if self.dit.as_ref() != Some(&etat) {
            envoyer(&etat);
            self.dit = Some(etat);
        }
        if consigne.suspendu || !libre {
            // Un `recu`, ou la socket qui se vide, fera revenir.
            return Ok(None);
        }
        if maintenant < self.pas_avant {
            return Ok(Some(self.pas_avant));
        }
        let repos = self.derniere + REPOS_MS;
        let au_repos = self.floue && !self.a_envoyer && maintenant >= repos;
        if self.image.is_some() && (self.a_envoyer || self.cle || au_repos) {
            let nettete = if au_repos {
                consigne.nettete.min(NETTETE_REPOS)
            } else {
                consigne.nettete
            };
            let octets = self.envoyer(
                Reglage {
                    images: consigne.images,
                    debit: consigne.debit,
                    nettete,
                },
                maintenant,
                envoyer,
            )?;
            self.floue = nettete > NETTETE_REPOS;
            self.a_envoyer = false;
            self.cle = false;
            self.derniere = maintenant;
            let image = 1000 / u64::from(consigne.images);
            // Des octets en kbit/s : des millisecondes.
            let debit = (octets as u64 * 8)
                .checked_div(consigne.debit.into())
                .unwrap_or(0);
            // Le bureau dessine à son propre rythme : une image venue un peu tard
            // ne retarde pas la suivante, sinon 30 par seconde en donneraient 20.
            let prevue = self.pas_avant.max(maintenant.saturating_sub(image));
            self.pas_avant = (prevue + image).max(maintenant + debit);
            return Ok(Some(self.pas_avant));
        }
        if self.demande.is_none() {
            // Le JPEG compare `image` et la nouvelle : seule `avant` se remplit.
            self.demande = Some(bureau.demander(self.image.is_some(), self.avant.take()));
        }
        Ok(self.floue.then_some(repos))
    }

    /// Encode et envoie `image`. Rend les octets partis.
    fn envoyer(
        &mut self,
        reglage: Reglage,
        maintenant: u64,
        envoyer: &mut impl FnMut(&VersPage),
    ) -> Result<usize, String> {
        let Some(image) = &self.image else {
            return Ok(0);
        };
        let points = image.points();
        let (largeur, hauteur) = (points.largeur, points.hauteur);
        let mut total = 0;
        let mut partir = |cle, haut, bande, octets: Vec<u8>| {
            self.numero = self.numero.wrapping_add(1);
            total += octets.len();
            self.regulateur
                .envoyee(self.numero, octets.len(), maintenant);
            envoyer(&VersPage::Image {
                codec: self.codec,
                cle,
                numero: self.numero,
                largeur,
                hauteur,
                haut,
                bande,
                octets,
            });
        };
        if self.codec == Codec::H264 {
            let neuf = H264::preparer(&mut self.encodeur, points, reglage)?;
            let cle = self.cle || neuf;
            if let Some(encodeur) = &mut self.encodeur {
                let octets = encodeur.encoder(points, cle)?;
                partir(cle, 0, hauteur, octets);
            }
            return Ok(total);
        }
        let avant = self
            .avant
            .as_ref()
            .map(Image::points)
            .filter(|a| (a.largeur, a.hauteur) == (largeur, hauteur));
        let nombre = usize::from(hauteur.div_ceil(BANDE));
        self.bandes_floues.resize(nombre, true);
        for (haut, floue) in (0..hauteur)
            .step_by(BANDE.into())
            .zip(&mut self.bandes_floues)
        {
            let bande = BANDE.min(hauteur - haut);
            let points = points.bande(haut, bande);
            // `avant` ne compte que si `image` n'est pas encore partie.
            let change = self.a_envoyer
                && avant.is_none_or(|a| a.bande(haut, bande).octets != points.octets);
            let nettoyer = *floue && reglage.nettete <= NETTETE_REPOS;
            if self.cle || change || nettoyer {
                *floue = reglage.nettete > NETTETE_REPOS;
                partir(self.cle, haut, bande, jpeg(points, reglage.nettete)?);
            }
        }
        Ok(total)
    }
}
