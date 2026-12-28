//! Servir un fichier entier par HTTP : une plage (`Range`), l'empreinte pour
//! ne pas le renvoyer (`ETag`), et au fil de l'eau s'il est gros.

use std::io::SeekFrom;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::contenu::{Contenu, Corps, type_de};

/// Un morceau d'un gros fichier.
const MORCEAU: usize = 64 * 1024;

/// Un document du projet ouvert seul n'agit pas et ne demande rien.
pub(crate) const POLITIQUE: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'";

/// Ce qu'une requête veut d'un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plage {
    Tout,
    /// Du premier au dernier octet, compris.
    Partie(u64, u64),
    Impossible,
}

/// Lit `Range` ; ce qui ne se comprend pas (ou plusieurs plages) demande tout.
fn plage(texte: Option<&str>, taille: u64) -> Plage {
    let deux = texte
        .and_then(|t| t.trim().strip_prefix("bytes="))
        .and_then(|t| t.split_once('-'));
    let Some((debut, fin)) = deux else {
        return Plage::Tout;
    };
    let nombre = |t: &str| {
        t.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| t.parse().ok())
    };
    let (debut, fin): (Option<u64>, Option<u64>) = match (debut.trim(), fin.trim()) {
        ("", "") => return Plage::Tout,
        ("", f) => (None, nombre(f).flatten()),
        (d, "") => (nombre(d).flatten(), None),
        (d, f) => match (nombre(d).flatten(), nombre(f).flatten()) {
            (Some(d), Some(f)) if d <= f => (Some(d), Some(f)),
            _ => return Plage::Tout,
        },
    };
    match (debut, fin) {
        (None, None) => Plage::Tout,
        // Les derniers octets.
        (None, Some(0)) => Plage::Impossible,
        (None, Some(_)) if taille == 0 => Plage::Impossible,
        (None, Some(n)) => Plage::Partie(taille.saturating_sub(n), taille - 1),
        (Some(d), _) if d >= taille => Plage::Impossible,
        (Some(d), f) => Plage::Partie(d, f.map_or(taille - 1, |f| f.min(taille - 1))),
    }
}

/// L'empreinte est-elle dans cette liste d'étiquettes ?
fn connue(liste: &str, etiquette: &str) -> bool {
    liste
        .split(',')
        .map(|e| e.trim().trim_start_matches("W/"))
        .any(|e| e == "*" || e == etiquette)
}

/// Le nom d'une pièce jointe, pour tous les navigateurs.
pub(crate) fn piece_jointe(nom: &str) -> String {
    let simple: String = nom
        .chars()
        .map(|c| match c {
            ' '..='~' if !"\"\\%".contains(c) => c,
            _ => '_',
        })
        .collect();
    format!(
        "attachment; filename=\"{simple}\"; filename*=UTF-8''{}",
        crate::cartes::fichiers::encoder(nom)
    )
}

/// Les octets `debut..=fin` d'un fichier ouvert, sans le charger.
fn au_fil(f: std::fs::File, debut: u64, longueur: u64) -> Body {
    let f = tokio::fs::File::from_std(f);
    Body::from_stream(futures_util::stream::unfold(
        (f, Some(debut), longueur),
        |(mut f, debut, reste)| async move {
            if reste == 0 {
                return None;
            }
            let mut lire = async || -> std::io::Result<Bytes> {
                if let Some(d) = debut {
                    f.seek(SeekFrom::Start(d)).await?;
                }
                let mut tampon = vec![0u8; MORCEAU.min(usize::try_from(reste).unwrap_or(MORCEAU))];
                let lus = f.read(&mut tampon).await?;
                if lus == 0 {
                    // Raccourci entre-temps : la réponse ne passe pas pour entière.
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
                tampon.truncate(lus);
                Ok(tampon.into())
            };
            match lire().await {
                Ok(o) => {
                    let reste = reste - o.len() as u64;
                    Some((Ok(o), (f, None, reste)))
                }
                Err(e) => Some((Err(e), (f, None, 0))),
            }
        },
    ))
}

/// Comment servir un fichier.
pub(crate) struct Service<'a> {
    pub(crate) politique: &'a str,
    pub(crate) telecharger: bool,
    /// Son type ; `None` : d'après son nom et son début.
    pub(crate) sorte: Option<&'a str>,
}

/// La réponse à une requête (`demande` : ses en-têtes) qui veut `c`.
pub(crate) fn servir(c: Contenu, demande: &HeaderMap, s: &Service) -> Response {
    let etiquette = format!("\"{}\"", c.empreinte);
    let mut sorte = match s.sorte {
        Some(t) => t.to_string(),
        None => type_de(c.nom(), c.vue()),
    };
    if sorte.starts_with("text/") {
        sorte.push_str("; charset=utf-8");
    }
    let mut communs: Vec<(HeaderName, String)> = vec![
        (header::ETAG, etiquette.clone()),
        (header::ACCEPT_RANGES, "bytes".into()),
        // Gardé, mais redemandé : l'empreinte dit s'il a changé.
        (header::CACHE_CONTROL, "private, no-cache".into()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        (header::REFERRER_POLICY, "no-referrer".into()),
        (header::CONTENT_SECURITY_POLICY, s.politique.into()),
    ];
    if s.telecharger {
        communs.push((header::CONTENT_DISPOSITION, piece_jointe(c.nom())));
    }
    let lu = |nom: HeaderName| demande.get(nom).and_then(|v| v.to_str().ok());
    let mut r = if lu(header::IF_NONE_MATCH).is_some_and(|l| connue(l, &etiquette)) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        // Une reprise ne vaut que pour le même contenu.
        let meme = lu(header::IF_RANGE).is_none_or(|e| e == etiquette);
        let voulue = lu(header::RANGE).filter(|_| meme);
        let (statut, debut, longueur) = match plage(voulue, c.taille) {
            Plage::Tout => (StatusCode::OK, 0, c.taille),
            Plage::Partie(d, f) => {
                communs.push((header::CONTENT_RANGE, format!("bytes {d}-{f}/{}", c.taille)));
                (StatusCode::PARTIAL_CONTENT, d, f - d + 1)
            }
            Plage::Impossible => {
                communs.push((header::CONTENT_RANGE, format!("bytes */{}", c.taille)));
                (StatusCode::RANGE_NOT_SATISFIABLE, 0, 0)
            }
        };
        let corps = match c.corps {
            Corps::Octets(o) => {
                let debut = debut as usize;
                Body::from(Bytes::from(o).slice(debut..debut + longueur as usize))
            }
            Corps::Fichier(f) => au_fil(f, debut, longueur),
        };
        communs.push((header::CONTENT_TYPE, sorte));
        communs.push((header::CONTENT_LENGTH, longueur.to_string()));
        (statut, corps).into_response()
    };
    for (nom, valeur) in communs {
        if let Ok(v) = HeaderValue::from_str(&valeur) {
            r.headers_mut().insert(nom, v);
        }
    }
    r
}

#[cfg(test)]
mod tests;
