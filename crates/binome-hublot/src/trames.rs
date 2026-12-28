//! Les messages sur la socket : chacun est précédé de sa longueur (`u32`).

/// La longueur d'un message, au plus : 16 Mio.
pub const LONGUEUR_MAX: usize = 16 * 1024 * 1024;

/// Le message, précédé de sa longueur. Au-delà de [`LONGUEUR_MAX`], l'autre bout
/// le refusera : à celui qui écrit de ne pas l'envoyer.
pub fn encadrer(message: &[u8]) -> Vec<u8> {
    let longueur = u32::try_from(message.len()).expect("un message tient dans 4 Gio");
    let mut octets = Vec::with_capacity(4 + message.len());
    octets.extend(longueur.to_be_bytes());
    octets.extend_from_slice(message);
    octets
}

/// Retrouve les messages dans ce qui arrive de la socket, morceau par morceau.
#[derive(Debug, Default)]
pub struct Decoupeur {
    tampon: Vec<u8>,
    /// Ce qui est déjà rendu, au début du tampon.
    lus: usize,
}

impl Decoupeur {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ajouter(&mut self, octets: &[u8]) {
        self.tampon.drain(..self.lus);
        self.lus = 0;
        self.tampon.extend_from_slice(octets);
    }

    /// Le message suivant, s'il est arrivé en entier. Une longueur trop grande
    /// est refusée sans attendre la suite, et pour de bon : rien ne dit plus où
    /// commence le message d'après, la socket est à fermer.
    pub fn suivant(&mut self) -> Result<Option<Vec<u8>>, String> {
        let Some((longueur, suite)) = self.tampon[self.lus..].split_first_chunk() else {
            return Ok(None);
        };
        let longueur = u32::from_be_bytes(*longueur) as usize;
        if longueur > LONGUEUR_MAX {
            return Err(format!(
                "message de {longueur} octets : {LONGUEUR_MAX} au plus"
            ));
        }
        let Some(message) = suite.get(..longueur) else {
            return Ok(None);
        };
        let message = message.to_vec();
        self.lus += 4 + longueur;
        Ok(Some(message))
    }
}
