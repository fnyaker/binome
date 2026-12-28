//! Les messages d'un serveur de langage : un en-tête `Content-Length`, une
//! ligne vide, du JSON.

use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

/// Un message plus gros (32 Mio) coupe le serveur.
const MESSAGE_MAX: usize = 33_554_432;
/// Une ligne d'en-tête.
const LIGNE_MAX: u64 = 4096;

pub(super) fn ecrire(message: &Value) -> Vec<u8> {
    let corps = message.to_string();
    format!("Content-Length: {}\r\n\r\n{corps}", corps.len()).into_bytes()
}

/// Le message suivant ; `None` : le serveur est parti, ou ne parle pas comme il
/// faut.
pub(super) async fn lire(flux: &mut (impl AsyncBufRead + Unpin)) -> Option<Value> {
    let mut taille = None;
    loop {
        let mut ligne = String::new();
        // La fin, une panne et une ligne trop longue se voient de même : elle
        // n'est pas finie.
        let _ = (&mut *flux).take(LIGNE_MAX).read_line(&mut ligne).await;
        if !ligne.ends_with('\n') {
            return None;
        }
        let ligne = ligne.trim_end();
        if ligne.is_empty() {
            break;
        }
        if let Some((nom, valeur)) = ligne.split_once(':')
            && nom.eq_ignore_ascii_case("content-length")
        {
            taille = valeur.trim().parse::<usize>().ok();
        }
    }
    let mut corps = vec![0; taille.filter(|t| *t <= MESSAGE_MAX)?];
    flux.read_exact(&mut corps).await.ok()?;
    serde_json::from_slice(&corps).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn a_message_is_read_as_it_was_written() {
        let (a, b) = (json!({ "id": 1, "mot": "été" }), json!([2]));
        let mut octets = ecrire(&a);
        assert!(octets.starts_with(b"Content-Length: 22\r\n\r\n{"));
        octets.extend(b"Content-Type: x\r\ncontent-length:3\r\n\r\n[2]");
        let mut flux = &octets[..];
        assert_eq!(lire(&mut flux).await, Some(a));
        assert_eq!(lire(&mut flux).await, Some(b));
        assert_eq!(lire(&mut flux).await, None);
    }

    #[tokio::test]
    async fn what_is_not_a_message_ends_the_reading() {
        assert_eq!(MESSAGE_MAX, 32 << 20);
        let long = format!("X: {}\r\n\r\n", "a".repeat(5000));
        for faux in [
            "\r\n{}",
            "Content-Length: 33554433\r\n\r\n{}",
            "Content-Length: 9\r\n\r\n{}",
            "Content-Length: 2\r\n\r\n}{",
            "Content-Length: 2",
            &long,
        ] {
            assert_eq!(lire(&mut faux.as_bytes()).await, None, "{faux:.40}");
        }
    }
}
