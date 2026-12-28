//! Des messages dans un flux d'octets : des morceaux précédés de leur
//! longueur, puis un morceau vide. Une coupure ne passe jamais pour une fin.

use std::io::{self, ErrorKind, Read, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Erreur;

/// Un message, hors paquet Git, est plus court que cela.
const MAX_MESSAGE: u64 = 4 << 20;
const MORCEAU: usize = 64 << 10;

/// Une lecture, reprise si un signal l'interrompt.
fn lire(de: &mut impl Read, tampon: &mut [u8]) -> io::Result<usize> {
    loop {
        match de.read(tampon) {
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            lu => return lu,
        }
    }
}

/// Copie `de` en entier, comme un seul message.
pub(crate) fn envoyer(vers: &mut impl Write, de: &mut impl Read) -> io::Result<()> {
    let mut tampon = vec![0; MORCEAU];
    loop {
        let n = lire(de, &mut tampon)?;
        vers.write_all(&(n as u32).to_be_bytes())?;
        vers.write_all(&tampon[..n])?;
        if n == 0 {
            return vers.flush();
        }
    }
}

/// Copie un message de `max` octets au plus. Rend `false`, sans rien écrire, si
/// l'autre bout a fini.
pub(crate) fn recevoir(de: &mut impl Read, vers: &mut impl Write, max: u64) -> io::Result<bool> {
    let mut reste = max;
    let mut longueur = [0; 4];
    // Une fin n'est permise qu'avant le premier octet d'un message.
    if lire(de, &mut longueur[..1])? == 0 {
        return Ok(false);
    }
    de.read_exact(&mut longueur[1..])?;
    loop {
        let n = u64::from(u32::from_be_bytes(longueur));
        if n == 0 {
            return Ok(true);
        }
        reste = reste
            .checked_sub(n)
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "message trop gros"))?;
        // Trop court, la lecture suivante le dit.
        io::copy(&mut de.by_ref().take(n), vers)?;
        de.read_exact(&mut longueur)?;
    }
}

pub(crate) fn dire(vers: &mut impl Write, message: &impl Serialize) -> Result<(), Erreur> {
    let octets = serde_json::to_vec(message).map_err(io::Error::from)?;
    Ok(envoyer(vers, &mut &octets[..])?)
}

/// Le prochain message, ou rien si l'autre bout a fini.
pub(crate) fn entendre<T: DeserializeOwned>(de: &mut impl Read) -> Result<Option<T>, Erreur> {
    let mut octets = Vec::new();
    if !recevoir(de, &mut octets, MAX_MESSAGE)? {
        return Ok(None);
    }
    serde_json::from_slice(&octets)
        .map(Some)
        .map_err(|_| Erreur::Protocole)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rend ces erreurs l'une après l'autre, puis la fin.
    struct Capricieux(Vec<ErrorKind>);

    impl Read for Capricieux {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.pop().map_or(Ok(0), |e| Err(e.into()))
        }
    }

    #[test]
    fn a_signal_does_not_stop_a_reading_but_an_error_does() {
        let mut de = Capricieux(vec![ErrorKind::TimedOut, ErrorKind::Interrupted]);
        let e = lire(&mut de, &mut [0]).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::TimedOut);
        assert_eq!(lire(&mut de, &mut [0]).unwrap(), 0);
    }

    #[test]
    fn a_cut_is_never_an_end() {
        let gros = vec![7; MORCEAU + 1];
        let mut flux = Vec::new();
        envoyer(&mut flux, &mut &gros[..]).unwrap();
        envoyer(&mut flux, &mut &b""[..]).unwrap();
        let (mut de, mut lu) = (&flux[..], Vec::new());
        assert!(recevoir(&mut de, &mut lu, gros.len() as u64).unwrap());
        assert_eq!(lu, gros);
        lu.clear();
        assert!(recevoir(&mut de, &mut lu, 0).unwrap(), "vide, mais là");
        assert!(!recevoir(&mut de, &mut lu, 0).unwrap(), "fini");
        assert!(lu.is_empty());

        let entier = flux.len() - 4;
        for coupe in [1, 3, 4, 10, MORCEAU + 4, MORCEAU + 6, entier - 1] {
            let r = recevoir(&mut &flux[..coupe], &mut Vec::new(), u64::MAX);
            assert_eq!(r.unwrap_err().kind(), ErrorKind::UnexpectedEof, "{coupe}");
        }
        let r = recevoir(&mut &flux[..], &mut Vec::new(), gros.len() as u64 - 1);
        assert_eq!(r.unwrap_err().kind(), ErrorKind::InvalidData);
    }
}
