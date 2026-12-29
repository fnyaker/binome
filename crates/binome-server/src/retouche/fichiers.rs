//! Lire et écrire les images d'une retouche, pour l'humain comme pour un
//! agent. L'humain passe par les fichiers du projet, qui gardent les versions ;
//! un agent, par ses dossiers à lui (sa copie s'il en a une), comme s'il
//! écrivait le fichier lui-même.

use std::io::Read;

use axum::http::StatusCode;
use binome_core::fichiers::Chemin;
use binome_images::MAX_OCTETS;
use binome_langue::tr;
use binome_store::versions::empreinte;

use super::Qui;
use crate::code::contenu::{Corps, Voulu};
use crate::code::disque::{self, Lu};
use crate::code::{Echec, refuser_git};
use crate::room::Room;

/// Au plus autant de noms essayés à côté d'une image.
const MAX_NOMS: u32 = 200;

/// Une image lue dans le projet.
pub(crate) struct Source {
    pub(crate) chemin: String,
    pub(crate) octets: Vec<u8>,
    pub(crate) empreinte: String,
}

/// Où écrire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Cible {
    /// À ce nom s'il est libre.
    Neuf(String),
    /// À ce nom, ou au premier libre qui le suit (`photo-2.png`).
    Libre(String),
    /// À la place de ce fichier, s'il a encore cette empreinte.
    Remplacer(String, String),
}

impl Cible {
    /// Le nom voulu : il dit le format.
    pub(crate) fn nom(&self) -> &str {
        match self {
            Cible::Neuf(c) | Cible::Libre(c) | Cible::Remplacer(c, _) => c,
        }
    }
}

pub(crate) fn refus(statut: StatusCode, texte: impl Into<String>) -> Echec {
    Echec::Refus(statut, texte.into())
}

pub(crate) fn invalide(texte: impl Into<String>) -> Echec {
    refus(StatusCode::BAD_REQUEST, texte)
}

fn existe(chemin: &str) -> Echec {
    refus(
        StatusCode::CONFLICT,
        tr!("« {chemin} » existe déjà : choisis un autre nom."),
    )
}

fn trop_lourde() -> Echec {
    refus(
        StatusCode::PAYLOAD_TOO_LARGE,
        tr!("Image trop lourde : 50 Mio au plus."),
    )
}

/// `photos/a.png` : le `n`-ième nom qui le suit, `photos/a-2.png` pour
/// commencer ; `a-2` est suivi de `a-3`.
fn suivant(chemin: &str, n: u32) -> String {
    let (dossier, nom) = match chemin.rsplit_once('/') {
        Some((d, nom)) => (format!("{d}/"), nom),
        None => (String::new(), chemin),
    };
    let (base, extension) = nom.rsplit_once('.').unwrap_or((nom, "png"));
    let numero = |fin: &str| {
        // « 2024 » est une année, pas un numéro d'ordre.
        (fin.len() <= 2 && !fin.starts_with('0'))
            .then(|| fin.parse::<u32>().ok())
            .flatten()
    };
    let suite = base
        .rsplit_once('-')
        .filter(|(debut, _)| !debut.is_empty())
        .and_then(|(debut, fin)| Some((debut, numero(fin)?)));
    let (debut, rang) = suite.unwrap_or((base, 1));
    format!("{dossier}{debut}-{}.{extension}", rang + n)
}

/// Le nom d'à côté, pour une retouche qui rend un PNG.
pub(crate) fn voisin_png(chemin: &str) -> String {
    let base = chemin.rsplit_once('.').map_or(chemin, |(b, _)| b);
    suivant(&format!("{base}.png"), 1)
}

/// Le nom d'à côté, au même format s'il s'écrit.
pub(crate) fn voisin(chemin: &str) -> String {
    if binome_images::Format::de(chemin, 90).is_ok() {
        suivant(chemin, 1)
    } else {
        voisin_png(chemin)
    }
}

/// La racine d'un agent et le chemin dedans.
fn chez_agent(
    room: &Room,
    qui: &Qui,
    brut: &str,
) -> Result<(std::path::PathBuf, bool, Chemin), Echec> {
    let chemin = Chemin::lire(brut).map_err(invalide)?;
    refuser_git(&chemin.relatif)?;
    let instance = qui
        .instance
        .as_ref()
        .ok_or_else(|| invalide(tr!("Pas un agent.")))?;
    let racines = room.racines_agent(instance).map_err(invalide)?;
    let (racine, ecriture) = racines
        .racine(&chemin.racine)
        .map_err(|e| refus(StatusCode::FORBIDDEN, e))?;
    Ok((racine.to_path_buf(), ecriture, chemin))
}

/// L'image à retoucher.
pub(crate) fn lire(room: &Room, qui: &Qui, brut: &str) -> Result<Source, Echec> {
    if qui.instance.is_some() {
        let (racine, _, chemin) = chez_agent(room, qui, brut)?;
        let texte = chemin.texte();
        return match disque::lire(&racine, &chemin.relatif, MAX_OCTETS as u64)? {
            Lu::Absent => Err(refus(
                StatusCode::NOT_FOUND,
                tr!("Fichier introuvable : « {texte} »."),
            )),
            Lu::Autre => Err(invalide(tr!("« {texte} » n'est pas un fichier."))),
            Lu::Fichier(_, None) => Err(trop_lourde()),
            Lu::Fichier(_, Some(octets)) => Ok(Source {
                empreinte: empreinte(&octets),
                chemin: texte,
                octets,
            }),
        };
    }
    let c = room.chat().code().contenu(&Voulu {
        chemin: brut.into(),
        version: None,
        cote: Default::default(),
    })?;
    let octets = match c.corps {
        Corps::Octets(o) => o,
        Corps::Fichier(f) => {
            let mut o = Vec::new();
            f.take(MAX_OCTETS as u64 + 1).read_to_end(&mut o)?;
            if o.len() > MAX_OCTETS {
                return Err(trop_lourde());
            }
            o
        }
    };
    Ok(Source {
        chemin: c.chemin,
        octets,
        empreinte: c.empreinte,
    })
}

/// Peut-on écrire à ce nom ? À demander avant un long travail. Le chemin
/// remis au propre, et s'il y a déjà quelque chose.
fn peut_ecrire(room: &Room, qui: &Qui, brut: &str) -> Result<(String, bool), Echec> {
    if qui.instance.is_none() {
        return room.chat().code().peut_ecrire(brut);
    }
    let (racine, ecriture, chemin) = chez_agent(room, qui, brut)?;
    let texte = chemin.texte();
    if !ecriture {
        return Err(refus(
            StatusCode::FORBIDDEN,
            tr!("« {texte} » est dans un dossier en lecture seule."),
        ));
    }
    let la = disque::lire(&racine, &chemin.relatif, 0)?;
    Ok((texte, la != Lu::Absent))
}

/// La cible, vérifiée : son format s'écrit, son dossier aussi, et un nom neuf
/// est libre.
pub(crate) fn verifier(room: &Room, qui: &Qui, cible: &Cible) -> Result<(), Echec> {
    binome_images::Format::de(cible.nom(), 90).map_err(invalide)?;
    let (chemin, pris) = peut_ecrire(room, qui, cible.nom())?;
    match cible {
        Cible::Neuf(_) if pris => Err(existe(&chemin)),
        _ => Ok(()),
    }
}

/// Écrit l'image ; rend son chemin et son empreinte.
pub(crate) fn ecrire(
    room: &Room,
    qui: &Qui,
    cible: &Cible,
    octets: &[u8],
) -> Result<(String, String), Echec> {
    let premier = match cible {
        Cible::Remplacer(chemin, base) => return poser(room, qui, chemin, octets, base),
        Cible::Neuf(chemin) => chemin,
        Cible::Libre(chemin) => {
            let noms =
                std::iter::once(chemin.clone()).chain((1..MAX_NOMS).map(|n| suivant(chemin, n)));
            for nom in noms {
                if !peut_ecrire(room, qui, &nom)?.1 {
                    return poser(room, qui, &nom, octets, "");
                }
            }
            return Err(existe(chemin));
        }
    };
    let (chemin, pris) = peut_ecrire(room, qui, premier)?;
    if pris {
        return Err(existe(&chemin));
    }
    poser(room, qui, premier, octets, "")
}

/// Écrit à ce chemin, si ce qui y est a l'empreinte `base` (vide : rien).
fn poser(
    room: &Room,
    qui: &Qui,
    brut: &str,
    octets: &[u8],
    base: &str,
) -> Result<(String, String), Echec> {
    if qui.instance.is_none() {
        let (chemin, _) = room.chat().code().peut_ecrire(brut)?;
        let fait = room
            .chat()
            .code()
            .remplacer(brut, octets, base, &qui.name)?;
        return Ok((chemin, fait.empreinte));
    }
    let (chemin, pris) = peut_ecrire(room, qui, brut)?;
    let ici = if pris {
        lire(room, qui, brut)?.empreinte
    } else {
        String::new()
    };
    if ici != base {
        return Err(refus(
            StatusCode::CONFLICT,
            tr!("« {chemin} » a changé entre-temps : relis-le avant de le remplacer."),
        ));
    }
    let (racine, _, c) = chez_agent(room, qui, brut)?;
    disque::ecrire(&racine, &c.relatif, octets)?;
    Ok((chemin, empreinte(octets)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_name_counts_on() {
        for (de, vers) in [
            ("a.png", "a-2.png"),
            ("photos/a.jpg", "photos/a-2.jpg"),
            ("photos/a-2.jpg", "photos/a-3.jpg"),
            ("a-9.png", "a-10.png"),
            ("a-99.png", "a-100.png"),
            ("plage-2024.png", "plage-2024-2.png"),
            ("a-07.png", "a-07-2.png"),
            ("-2.png", "-2-2.png"),
            ("a-b.png", "a-b-2.png"),
            ("sans", "sans-2.png"),
        ] {
            assert_eq!(suivant(de, 1), vers);
        }
        assert_eq!(suivant("a-2.png", 5), "a-7.png");
    }

    #[test]
    fn a_neighbour_keeps_a_format_that_can_be_written() {
        assert_eq!(voisin("a/b.JPG"), "a/b-2.JPG");
        assert_eq!(voisin("a/b.webp"), "a/b-2.webp");
        assert_eq!(voisin("a/b.gif"), "a/b-2.png");
        assert_eq!(voisin_png("a/b.jpg"), "a/b-2.png");
    }
}
