//! Le chiffrement : TLS 1.3 entre les deux bouts, chacun avec son certificat.
//!
//! Aucune autorité n'intervient. Le serveur est reconnu par l'empreinte venue
//! avec l'invitation ; la machine montre la sienne, et le registre dit si elle
//! est inscrite.

use std::sync::Arc;

use binome_langue::tr;
use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, aws_lc_rs, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::version::TLS13;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig,
    SignatureScheme,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::{TlsAcceptor, TlsConnector, client, server};

use crate::{Empreinte, Erreur, Identite, Result};

/// Les deux bouts sont à Binome : un seul échange de clés, post-quantique.
fn fournisseur() -> Arc<CryptoProvider> {
    Arc::new(CryptoProvider {
        kx_groups: vec![aws_lc_rs::kx_group::X25519MLKEM768],
        ..aws_lc_rs::default_provider()
    })
}

fn rate(e: impl std::fmt::Display) -> Erreur {
    Erreur::Chiffrement(e.to_string())
}

/// Vérifie que l'autre bout a bien la clé du certificat qu'il montre, et si
/// `attendu` est donné, que c'est ce certificat-là.
#[derive(Debug)]
struct Verifieur {
    fournisseur: Arc<CryptoProvider>,
    attendu: Option<Empreinte>,
}

impl Verifieur {
    fn certificat(&self, montre: &CertificateDer<'_>) -> Result<(), Error> {
        match self.attendu {
            Some(attendu) if attendu != Empreinte::de(montre) => {
                Err(CertificateError::ApplicationVerificationFailure.into())
            }
            _ => Ok(()),
        }
    }

    fn signature(
        &self,
        message: &[u8],
        certificat: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let algorithmes = &self.fournisseur.signature_verification_algorithms;
        verify_tls13_signature(message, certificat, signature, algorithmes)
    }

    fn schemas(&self) -> Vec<SignatureScheme> {
        self.fournisseur
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// TLS 1.2 n'est jamais proposé.
fn pas_de_tls12() -> Result<HandshakeSignatureValid, Error> {
    Err(Error::General("TLS 1.3 seulement".into()))
}

impl ServerCertVerifier for Verifieur {
    fn verify_server_cert(
        &self,
        certificat: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.certificat(certificat)
            .map(|()| ServerCertVerified::assertion())
    }

    #[mutants::skip] // jamais appelé : TLS 1.3 seulement
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        pas_de_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificat: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signature(message, certificat, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemas()
    }
}

impl ClientCertVerifier for Verifieur {
    #[mutants::skip] // une liste vide est une liste vide
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    /// Toute machine peut se présenter : le registre décide ensuite.
    fn verify_client_cert(
        &self,
        certificat: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.certificat(certificat)
            .map(|()| ClientCertVerified::assertion())
    }

    #[mutants::skip] // jamais appelé : TLS 1.3 seulement
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        pas_de_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificat: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signature(message, certificat, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemas()
    }
}

/// Le TLS du dehors, vers un `https://`. Il ne protège rien à lui seul : ce
/// qu'il porte est déjà chiffré, et le serveur déjà reconnu, par le TLS du
/// dedans. Exiger un certificat reconnu ferait échouer un serveur qui a fait
/// le sien, sans rien apporter.
pub fn du_dehors() -> Result<TlsConnector> {
    let fournisseur = Arc::new(aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(fournisseur.clone())
        .with_safe_default_protocol_versions()
        .map_err(rate)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Dehors(fournisseur)))
        .with_no_client_auth();
    Ok(TlsConnector::from(Arc::new(config)))
}

#[derive(Debug)]
struct Dehors(Arc<CryptoProvider>);

impl ServerCertVerifier for Dehors {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// Côté machine : n'accepte que le serveur attendu.
pub async fn appeler<S>(
    prise: S,
    moi: &Identite,
    serveur: Empreinte,
) -> Result<client::TlsStream<S>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let fournisseur = fournisseur();
    let verifieur = Verifieur {
        fournisseur: fournisseur.clone(),
        attendu: Some(serveur),
    };
    let mut config = ClientConfig::builder_with_provider(fournisseur)
        .with_protocol_versions(&[&TLS13])
        .map_err(rate)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifieur))
        .with_client_auth_cert(vec![moi.certificat.clone()], moi.cle.clone_key())
        .map_err(rate)?;
    config.resumption = Resumption::disabled();
    config.enable_sni = false;
    let nom = ServerName::try_from("binome.invalid").expect("un nom valable");
    Ok(TlsConnector::from(Arc::new(config))
        .connect(nom, prise)
        .await?)
}

/// Côté serveur : rend l'empreinte de la machine, qui a prouvé avoir la clé.
pub async fn repondre<S>(prise: S, moi: &Identite) -> Result<(Empreinte, server::TlsStream<S>)>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let fournisseur = fournisseur();
    let verifieur = Verifieur {
        fournisseur: fournisseur.clone(),
        attendu: None,
    };
    let config = ServerConfig::builder_with_provider(fournisseur)
        .with_protocol_versions(&[&TLS13])
        .map_err(rate)?
        .with_client_cert_verifier(Arc::new(verifieur))
        .with_single_cert(vec![moi.certificat.clone()], moi.cle.clone_key())
        .map_err(rate)?;
    let flux = TlsAcceptor::from(Arc::new(config)).accept(prise).await?;
    let montre = flux
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|c| c.first())
        .ok_or_else(|| rate(tr!("la machine n'a pas montré son certificat")))?;
    Ok((Empreinte::de(montre), flux))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::PrivateKeyDer;
    use rustls::{NamedGroup, ProtocolVersion};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

    /// Le test d'après ne dirait pas qu'un échange plus faible est accepté aussi.
    #[test]
    fn rien_d_autre_que_l_echange_post_quantique() {
        let noms: Vec<_> = fournisseur().kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(noms, [NamedGroup::X25519MLKEM768]);
    }

    #[tokio::test]
    async fn chacun_reconnait_l_autre() {
        let (pc, serveur) = (Identite::nouvelle().unwrap(), Identite::nouvelle().unwrap());
        let (a, b) = duplex(4096);
        let (cote_pc, cote_serveur) =
            tokio::join!(appeler(a, &pc, serveur.empreinte()), repondre(b, &serveur));
        let mut cote_pc = cote_pc.unwrap();
        let (vue, mut cote_serveur) = cote_serveur.unwrap();
        assert_eq!(vue, pc.empreinte());
        let etat = cote_pc.get_ref().1;
        assert_eq!(etat.protocol_version(), Some(ProtocolVersion::TLSv1_3));
        assert_eq!(
            etat.negotiated_key_exchange_group().unwrap().name(),
            NamedGroup::X25519MLKEM768
        );
        cote_pc.write_all(b"oui").await.unwrap();
        let mut recu = [0; 3];
        cote_serveur.read_exact(&mut recu).await.unwrap();
        assert_eq!(&recu, b"oui");
    }

    #[tokio::test]
    async fn un_autre_serveur_est_refuse() {
        let (pc, faux) = (Identite::nouvelle().unwrap(), Identite::nouvelle().unwrap());
        let (a, b) = duplex(4096);
        let (r, _) = tokio::join!(
            appeler(a, &pc, Empreinte::de(b"le vrai")),
            repondre(b, &faux)
        );
        assert!(r.is_err());
    }

    /// Montrer le certificat d'une autre machine, sans sa clé, ne sert à rien.
    #[tokio::test]
    async fn un_certificat_vole_sans_sa_cle_est_refuse() {
        let serveur = Identite::nouvelle().unwrap();
        let (volee, voleur) = (Identite::nouvelle().unwrap(), Identite::nouvelle().unwrap());
        // rustls refuse d'assembler la paire : le faux signataire la contourne.
        #[derive(Debug)]
        struct Faux(Arc<rustls::sign::CertifiedKey>);
        impl rustls::client::ResolvesClientCert for Faux {
            fn resolve(
                &self,
                _: &[&[u8]],
                _: &[SignatureScheme],
            ) -> Option<Arc<rustls::sign::CertifiedKey>> {
                Some(self.0.clone())
            }
            fn has_certs(&self) -> bool {
                true
            }
        }
        let cle = |i: &Identite| -> PrivateKeyDer<'static> { i.cle.clone_key() };
        let signataire = aws_lc_rs::sign::any_supported_type(&cle(&voleur)).unwrap();
        let paire = rustls::sign::CertifiedKey::new(vec![volee.certificat.clone()], signataire);
        let config = ClientConfig::builder_with_provider(fournisseur())
            .with_protocol_versions(&[&TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Verifieur {
                fournisseur: fournisseur(),
                attendu: Some(serveur.empreinte()),
            }))
            .with_client_cert_resolver(Arc::new(Faux(Arc::new(paire))));
        let (a, b) = duplex(4096);
        let connecteur = TlsConnector::from(Arc::new(config));
        let nom = ServerName::try_from("binome.invalid").unwrap();
        let (_garde, r) = tokio::join!(connecteur.connect(nom, a), repondre(b, &serveur));
        assert!(r.is_err());
    }

    /// Un faux serveur qui montre le vrai certificat, sans sa clé.
    #[tokio::test]
    async fn un_faux_serveur_avec_le_vrai_certificat_est_refuse() {
        let (pc, vrai, faux) = (
            Identite::nouvelle().unwrap(),
            Identite::nouvelle().unwrap(),
            Identite::nouvelle().unwrap(),
        );
        #[derive(Debug)]
        struct Faux(Arc<rustls::sign::CertifiedKey>);
        impl rustls::server::ResolvesServerCert for Faux {
            fn resolve(
                &self,
                _: rustls::server::ClientHello<'_>,
            ) -> Option<Arc<rustls::sign::CertifiedKey>> {
                Some(self.0.clone())
            }
        }
        let signataire = aws_lc_rs::sign::any_supported_type(&faux.cle).unwrap();
        let paire = rustls::sign::CertifiedKey::new(vec![vrai.certificat.clone()], signataire);
        let config = ServerConfig::builder_with_provider(fournisseur())
            .with_protocol_versions(&[&TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Faux(Arc::new(paire))));
        let (a, b) = duplex(4096);
        let (r, _) = tokio::join!(
            appeler(a, &pc, vrai.empreinte()),
            TlsAcceptor::from(Arc::new(config)).accept(b)
        );
        assert!(r.is_err());
    }
}
