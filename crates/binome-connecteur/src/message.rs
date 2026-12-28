//! Un message court : sa longueur sur quatre octets, puis du JSON.

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{Erreur, Result};

/// Un pair ne fait jamais réserver plus de mémoire que cela.
pub const TAILLE_MAX: usize = 64 * 1024;

pub async fn ecrire<E, M>(sortie: &mut E, message: &M) -> Result<()>
where
    E: AsyncWrite + Unpin,
    M: Serialize,
{
    let json = serde_json::to_vec(message).map_err(|e| Erreur::Message(e.to_string()))?;
    if json.len() > TAILLE_MAX {
        return Err(Erreur::Message("trop long".into()));
    }
    let mut octets = (json.len() as u32).to_be_bytes().to_vec();
    octets.extend(json);
    sortie.write_all(&octets).await?;
    Ok(sortie.flush().await?)
}

/// Ne lit pas un octet de plus que le message.
pub async fn lire<M, L>(entree: &mut L) -> Result<M>
where
    M: DeserializeOwned,
    L: AsyncRead + Unpin,
{
    let taille = entree.read_u32().await? as usize;
    if taille > TAILLE_MAX {
        return Err(Erreur::Message("trop long".into()));
    }
    let mut json = vec![0; taille];
    entree.read_exact(&mut json).await?;
    serde_json::from_slice(&json).map_err(|e| Erreur::Message(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn se_lit_sans_deborder() {
        let mut octets = Vec::new();
        ecrire(&mut octets, &"un").await.unwrap();
        ecrire(&mut octets, &2).await.unwrap();
        octets.push(9);
        let mut entree = &octets[..];
        assert_eq!(lire::<String, _>(&mut entree).await.unwrap(), "un");
        assert_eq!(lire::<u8, _>(&mut entree).await.unwrap(), 2);
        assert_eq!(entree, [9]);
    }

    #[tokio::test]
    async fn trop_long_est_refuse() {
        // Les guillemets du JSON comptent.
        let juste = "a".repeat(TAILLE_MAX - 2);
        let mut octets = Vec::new();
        ecrire(&mut octets, &juste).await.unwrap();
        assert_eq!(lire::<String, _>(&mut &octets[..]).await.unwrap(), juste);
        assert!(ecrire(&mut Vec::new(), &format!("{juste}a")).await.is_err());

        let annonce = (TAILLE_MAX as u32 + 1).to_be_bytes();
        let erreur = lire::<String, _>(&mut &annonce[..]).await.unwrap_err();
        assert!(matches!(erreur, Erreur::Message(_)), "{erreur}");
    }

    #[tokio::test]
    async fn coupe_ou_illisible() {
        let mut octets = Vec::new();
        ecrire(&mut octets, &"un").await.unwrap();
        let coupe = lire::<String, _>(&mut &octets[..5]).await;
        assert!(matches!(coupe, Err(Erreur::Io(_))));
        let autre = lire::<u8, _>(&mut &octets[..]).await;
        assert!(matches!(autre, Err(Erreur::Message(_))));
    }
}
