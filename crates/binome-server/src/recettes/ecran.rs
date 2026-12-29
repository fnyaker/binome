//! L'écran d'une application à fenêtre (voir `docs/apercu.md` § 4), joint par
//! sa socket VNC. Une carte le voit par une petite page à lui (noVNC) et un
//! WebSocket ; l'image qu'un agent demande est prise ici, sans navigateur.

use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use binome_langue::{langue, tr};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::UnixStream;

use super::prise;
use crate::acces::Coupure;

const PAGE: &str = include_str!("ecran.html");
/// Le chemin du WebSocket de l'écran.
const FLUX: &str = "/flux";
/// Un écran plus grand que 8192 × 8192 n'en est pas un.
const POINTS_MAX: usize = 67_108_864;
const DELAI: Duration = Duration::from_secs(20);
/// Ce qu'une lecture prend de l'écran d'un coup.
const MORCEAU: usize = 65_536;

/// L'application a-t-elle une fenêtre ouverte ? Le script `binome-ecran` garde
/// alors ce fichier à côté de la socket.
fn fenetre(socket: &Path) -> bool {
    let mut signe = socket.as_os_str().to_owned();
    signe.push(".prete");
    PathBuf::from(signe).symlink_metadata().is_ok()
}

/// L'écran se laisse-t-il voir, avec une fenêtre dedans ?
pub(super) async fn pret(socket: &Path) -> bool {
    fenetre(socket) && prise::joindre(socket).await.is_ok()
}

/// Une page d'une autre origine n'ouvre pas l'écran.
fn meme_origine(h: &HeaderMap) -> bool {
    let lire = |n| h.get(n).and_then(|v: &header::HeaderValue| v.to_str().ok());
    let origine = lire(header::ORIGIN).and_then(|o| o.split_once("://"));
    origine.map(|(_, hote)| hote) == lire(header::HOST)
}

/// La page de l'écran, son script, et le WebSocket qui y mène.
pub(super) async fn servir(socket: PathBuf, ws: &str, coupure: Coupure, req: Request) -> Response {
    match req.uri().path() {
        "/" => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
                (header::CACHE_CONTROL, "no-store".into()),
                (
                    header::CONTENT_SECURITY_POLICY,
                    format!("default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; img-src data: blob:; connect-src 'self' {ws}; base-uri 'none'; form-action 'none'"),
                ),
            ],
            // ecran.ts la traduit d'après cette langue.
            PAGE.replacen("lang=\"fr\"", &format!("lang=\"{}\"", langue().code), 1),
        )
            .into_response(),
        "/ecran.js" => match crate::assets::fichier("ecran/ecran.js") {
            Some((script, mime)) => ([(header::CONTENT_TYPE, mime)], script).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "/fenetre" => axum::Json(fenetre(&socket)).into_response(),
        FLUX if !meme_origine(req.headers()) => StatusCode::FORBIDDEN.into_response(),
        FLUX => {
            let (mut parts, _) = req.into_parts();
            match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
                Err(r) => r.into_response(),
                Ok(montee) => montee.on_upgrade(async move |ws| {
                    if let Ok(ecran) = prise::joindre(&socket).await {
                        futures_util::future::select(coupure, Box::pin(relayer(ws, ecran))).await;
                    }
                }),
            }
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Relaie les octets de l'écran, dans les deux sens, jusqu'à ce qu'un des deux
/// parte.
async fn relayer(ws: WebSocket, ecran: UnixStream) {
    let (mut vers_page, mut de_page) = ws.split();
    let (mut de_ecran, mut vers_ecran) = ecran.into_split();
    let descendre = async {
        let mut tampon = vec![0; MORCEAU];
        while let Ok(n @ 1..) = de_ecran.read(&mut tampon).await {
            let morceau = tampon[..n].to_vec();
            if vers_page
                .send(Message::Binary(morceau.into()))
                .await
                .is_err()
            {
                break;
            }
        }
        let _ = vers_page.send(Message::Close(None)).await;
    };
    let monter = async {
        while let Some(Ok(m)) = de_page.next().await {
            if let Message::Binary(b) = m
                && vers_ecran.write_all(&b).await.is_err()
            {
                break;
            }
        }
    };
    futures_util::future::select(Box::pin(descendre), Box::pin(monter)).await;
}

/// L'écran tel qu'il est, en PNG, et sa taille.
pub(super) async fn photographier(socket: &Path) -> Result<(Vec<u8>, (u32, u32)), String> {
    let prise = async {
        let mut flux = prise::joindre(socket).await?;
        lire_ecran(&mut flux).await
    };
    let (l, h, points) = tokio::time::timeout(DELAI, prise)
        .await
        .map_err(|_| {
            tr!("Capture impossible : l'écran de l'application ne répond pas.").to_string()
        })?
        .map_err(|e| tr!("Capture impossible : {e}."))?;
    let image = png(l, h, &points).map_err(|e| tr!("Capture impossible : {e}."))?;
    Ok((image, (l, h)))
}

fn png(largeur: u32, hauteur: u32, points: &[u8]) -> Result<Vec<u8>, png::EncodingError> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, largeur, hauteur);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let mut image = e.write_header()?;
    image.write_image_data(points)?;
    image.finish()?;
    Ok(out)
}

fn faux(quoi: &str) -> std::io::Error {
    std::io::Error::other(quoi.to_string())
}

/// Une image entière par le protocole RFB 3.8 : sans mot de passe, points
/// bruts. Rend la largeur, la hauteur, et trois octets par point.
async fn lire_ecran(
    s: &mut (impl AsyncRead + AsyncWrite + Unpin),
) -> std::io::Result<(u32, u32, Vec<u8>)> {
    let mut version = [0; 12];
    s.read_exact(&mut version).await?;
    if !version.starts_with(b"RFB 003.") {
        return Err(faux(tr!("ce n'est pas un écran")));
    }
    s.write_all(b"RFB 003.008\n").await?;
    let n = s.read_u8().await?;
    let mut sortes = vec![0; n.into()];
    s.read_exact(&mut sortes).await?;
    if !sortes.contains(&1) {
        return Err(faux(tr!("l'écran demande un mot de passe")));
    }
    s.write_all(&[1]).await?;
    if s.read_u32().await? != 0 {
        return Err(faux(tr!("l'écran refuse la connexion")));
    }
    // Partagé : la carte garde le sien.
    s.write_all(&[1]).await?;
    let (l, h) = (s.read_u16().await?, s.read_u16().await?);
    passer(s, 16).await?;
    let nom = s.read_u32().await?;
    passer(s, nom.into()).await?;
    let (largeur, hauteur) = (usize::from(l), usize::from(h));
    let total = largeur * hauteur;
    if !(1..=POINTS_MAX).contains(&total) {
        return Err(faux(tr!("la taille de l'écran est impossible")));
    }
    // 32 bits par point, dans l'ordre rouge, vert, bleu, rien ; sans encodage.
    s.write_all(&[
        0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0,
    ])
    .await?;
    s.write_all(&[2, 0, 0, 1, 0, 0, 0, 0]).await?;
    let mut demande = vec![3, 0, 0, 0, 0, 0];
    demande.extend(l.to_be_bytes());
    demande.extend(h.to_be_bytes());
    s.write_all(&demande).await?;

    let mut image = vec![0; total * 3];
    let mut recus = 0;
    while recus < total {
        match s.read_u8().await? {
            0 => {
                passer(s, 1).await?;
                for _ in 0..s.read_u16().await? {
                    recus += rectangle(s, &mut image, (largeur, hauteur)).await?;
                }
            }
            // Une palette, une sonnerie, un presse-papiers.
            1 => {
                passer(s, 3).await?;
                let n = u64::from(s.read_u16().await?);
                passer(s, n * 6).await?;
            }
            2 => {}
            3 => {
                passer(s, 3).await?;
                let n = s.read_u32().await?;
                passer(s, n.into()).await?;
            }
            _ => return Err(faux(tr!("l'écran a répondu autre chose"))),
        }
    }
    Ok((l.into(), h.into(), image))
}

/// Un rectangle de points bruts ; rend leur nombre.
async fn rectangle(
    s: &mut (impl AsyncRead + Unpin),
    image: &mut [u8],
    (largeur, hauteur): (usize, usize),
) -> std::io::Result<usize> {
    let mut lire = [0; 4];
    for v in &mut lire {
        *v = usize::from(s.read_u16().await?);
    }
    let [x, y, l, h] = lire;
    if s.read_i32().await? != 0 || x + l > largeur || y + h > hauteur {
        return Err(faux(tr!("l'écran a répondu autre chose")));
    }
    let mut ligne = vec![0; l * 4];
    for rang in y..y + h {
        s.read_exact(&mut ligne).await?;
        let debut = (rang * largeur + x) * 3;
        let vers = image[debut..debut + l * 3].as_chunks_mut::<3>().0;
        for (vers, point) in vers.iter_mut().zip(ligne.as_chunks::<4>().0) {
            vers.copy_from_slice(&point[..3]);
        }
    }
    Ok(l * h)
}

async fn passer(s: &mut (impl AsyncRead + Unpin), n: u64) -> std::io::Result<()> {
    let lus = tokio::io::copy(&mut s.take(n), &mut tokio::io::sink()).await?;
    if lus == n {
        Ok(())
    } else {
        Err(faux(tr!("l'écran s'est fermé")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un écran de 3 × 2 points, qui dit `suite` après la poignée de main.
    fn ecran(sortes: &[u8], taille: (u16, u16), suite: &[u8]) -> Vec<u8> {
        let mut v = b"RFB 003.008\n".to_vec();
        v.push(sortes.len() as u8);
        v.extend(sortes);
        v.extend([0; 4]);
        v.extend(taille.0.to_be_bytes());
        v.extend(taille.1.to_be_bytes());
        v.extend([0; 16]);
        v.extend(2u32.to_be_bytes());
        v.extend(b"ab");
        v.extend(suite);
        v
    }

    fn rect(x: u16, y: u16, l: u16, h: u16, encodage: i32, point: [u8; 4]) -> Vec<u8> {
        let mut v = Vec::new();
        for n in [x, y, l, h] {
            v.extend(n.to_be_bytes());
        }
        v.extend(encodage.to_be_bytes());
        for _ in 0..usize::from(l) * usize::from(h) {
            v.extend(point);
        }
        v
    }

    async fn lire(dit: Vec<u8>) -> Result<(u32, u32, Vec<u8>), String> {
        let (mut ici, mut la) = tokio::io::duplex(1 << 16);
        la.write_all(&dit).await.unwrap();
        la.shutdown().await.unwrap();
        lire_ecran(&mut ici).await.map_err(|e| e.to_string())
    }

    #[tokio::test]
    async fn a_whole_screen_is_read_in_pieces() {
        let mut suite = vec![2, 1, 0, 0, 0, 0, 1, 9, 9, 9, 9, 9, 9];
        suite.extend([3, 0, 0, 0, 0, 0, 0, 1, b'x']);
        suite.extend([0, 0, 0, 1]);
        suite.extend(rect(0, 0, 3, 1, 0, [1, 2, 3, 0]));
        suite.extend([0, 0, 0, 2]);
        suite.extend(rect(0, 1, 1, 1, 0, [4, 5, 6, 0]));
        suite.extend(rect(1, 1, 2, 1, 0, [7, 8, 9, 0]));
        let (l, h, points) = lire(ecran(&[2, 1], (3, 2), &suite)).await.unwrap();
        assert_eq!((l, h), (3, 2));
        assert_eq!(
            points,
            [1, 2, 3, 1, 2, 3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 7, 8, 9]
        );
        let image = png(l, h, &points).unwrap();
        let mut lue = png::Decoder::new(std::io::Cursor::new(image))
            .read_info()
            .unwrap();
        let mut relus = vec![0; 18];
        lue.next_frame(&mut relus).unwrap();
        assert_eq!(relus, points);
        // Deux rangs d'un seul rectangle.
        let mut suite = vec![0, 0, 0, 1];
        suite.extend(rect(0, 0, 3, 2, 0, [1, 2, 3, 0]));
        let (.., points) = lire(ecran(&[1], (3, 2), &suite)).await.unwrap();
        assert_eq!(points, [1, 2, 3].repeat(6));
    }

    #[tokio::test]
    async fn a_strange_screen_is_an_error() {
        let mal = |r: Vec<u8>| {
            let mut s = vec![0, 0, 0, 1];
            s.extend(r);
            ecran(&[1], (3, 2), &s)
        };
        for (dit, attendu) in [
            (b"HTTP/1.1 200 OK".to_vec(), "ce n'est pas un écran"),
            (ecran(&[2], (3, 2), &[]), "mot de passe"),
            (ecran(&[1], (0, 2), &[]), "taille"),
            (ecran(&[1], (8192, 8193), &[]), "taille"),
            (ecran(&[1], (8192, 8192), &[9]), "autre chose"),
            (ecran(&[1], (3, 2), &[9]), "autre chose"),
            (mal(rect(0, 0, 3, 2, 7, [0; 4])), "autre chose"),
            (mal(rect(1, 0, 3, 1, 0, [0; 4])), "autre chose"),
            (mal(rect(0, 1, 3, 2, 0, [0; 4])), "autre chose"),
            (
                ecran(&[1], (3, 2), &[3, 0, 0, 0, 0, 0, 0, 9, 1]),
                "s'est fermé",
            ),
        ] {
            let e = lire(dit).await.unwrap_err();
            assert!(e.contains(attendu), "{e}");
        }
        let mut refus = ecran(&[1], (3, 2), &[]);
        refus[17] = 1;
        assert!(lire(refus).await.unwrap_err().contains("refuse"));
    }

    #[test]
    fn only_its_own_page_opens_the_screen() {
        let h = |origine: Option<&str>| {
            let mut h = HeaderMap::new();
            h.insert("host", "apercu-a.localhost:7".parse().unwrap());
            if let Some(o) = origine {
                h.insert("origin", o.parse().unwrap());
            }
            meme_origine(&h)
        };
        assert!(h(Some("http://apercu-a.localhost:7")));
        for faux in ["http://apercu-b.localhost:7", "https://x", "null"] {
            assert!(!h(Some(faux)), "{faux}");
        }
        assert!(!h(None));
    }

    #[tokio::test]
    async fn the_screen_is_ready_with_its_first_window() {
        let d = tempfile::tempdir().unwrap();
        let s = d.path().join("s");
        std::fs::write(d.path().join("s.prete"), "").unwrap();
        assert!(!pret(&s).await, "personne n'écoute");
        let _ecoute = tokio::net::UnixListener::bind(&s).unwrap();
        assert!(pret(&s).await);
        assert!(photographier(&d.path().join("absent")).await.is_err());
        // Un lien posé à la place de la socket n'est jamais suivi.
        let lien = d.path().join("l");
        std::os::unix::fs::symlink(&s, &lien).unwrap();
        std::fs::write(d.path().join("l.prete"), "").unwrap();
        assert!(!pret(&lien).await);
        let refus = photographier(&lien).await.unwrap_err();
        assert!(refus.contains("pas une socket"), "{refus}");
        std::fs::remove_file(d.path().join("s.prete")).unwrap();
        assert!(!pret(&s).await, "pas encore de fenêtre");
    }
}
