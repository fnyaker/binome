//! Le certificat fait sur le PC, pour un réseau local sans Tailscale.
//!
//! L'autorité ne peut signer que des adresses de réseau privé : la voler ne
//! permet pas de se faire passer pour un site. Sa clé reste dans le dossier
//! des projets, lisible par l'humain seul ; celle du serveur n'est jamais
//! écrite et change à chaque ouverture.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use binome_langue::tr;
use rcgen::{
    BasicConstraints, Certificate, CertificateParams, CidrSubnet, DnType, ExtendedKeyUsagePurpose,
    GeneralSubtree, IsCa, KeyPair, KeyUsagePurpose, NameConstraints, SanType,
};
use rustls::ServerConfig;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::PrivateKeyDer;
use time::OffsetDateTime;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// Le certificat de l'autorité, à installer sur l'appareil.
pub(super) fn fichier(racine: &Path) -> PathBuf {
    racine.join(".certificat").join("binome.crt")
}

fn autorite(cle: &KeyPair) -> Result<Certificate, rcgen::Error> {
    let mut p = CertificateParams::default();
    p.distinguished_name
        .push(DnType::CommonName, tr!("Binome (ce PC)"));
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    p.not_before = time::macros::datetime!(2026-01-01 0:00 UTC);
    p.not_after = time::macros::datetime!(2046-01-01 0:00 UTC);
    let reseau = |a, m| GeneralSubtree::IpAddress(CidrSubnet::V4(a, m));
    p.name_constraints = Some(NameConstraints {
        permitted_subtrees: vec![
            reseau([10, 0, 0, 0], [255, 0, 0, 0]),
            reseau([172, 16, 0, 0], [255, 240, 0, 0]),
            reseau([192, 168, 0, 0], [255, 255, 0, 0]),
            reseau([100, 64, 0, 0], [255, 192, 0, 0]),
            // Sans nom permis, tous le seraient.
            GeneralSubtree::DnsName("binome.invalid".into()),
        ],
        excluded_subtrees: Vec::new(),
    });
    p.self_signed(cle)
}

/// La clé et le certificat de l'autorité, faits la première fois.
fn lire_autorite(racine: &Path) -> Result<(KeyPair, Certificate), String> {
    let rate = |e: &dyn std::fmt::Display| tr!("certificat local : {e}");
    let publie = fichier(racine);
    let dossier = publie.parent().expect("dans un dossier");
    let chemin = dossier.join("autorite.pem");
    if !chemin.exists() {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dossier)
            .map_err(|e| rate(&e))?;
        let cle = KeyPair::generate().map_err(|e| rate(&e))?;
        let certificat = autorite(&cle).map_err(|e| rate(&e))?;
        std::fs::write(&publie, certificat.der()).map_err(|e| rate(&e))?;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&chemin)
            .map_err(|e| rate(&e))?;
        io::Write::write_all(&mut f, cle.serialize_pem().as_bytes()).map_err(|e| rate(&e))?;
    }
    let pem = std::fs::read_to_string(&chemin).map_err(|e| rate(&e))?;
    let cle = KeyPair::from_pem(&pem).map_err(|e| rate(&e))?;
    // Mêmes nom et clé que le certificat installé : c'est la même autorité.
    let certificat = autorite(&cle).map_err(|e| rate(&e))?;
    Ok((cle, certificat))
}

/// *ring*, déjà dans le moteur. Il n'a pas d'échange de clés post-quantique :
/// sans importance ici, ce trafic ne quitte pas le réseau local.
#[expect(deprecated)]
fn fournisseur() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// La configuration TLS d'un serveur à l'adresse `ip`.
pub(super) fn serveur(racine: &Path, ip: IpAddr) -> Result<Arc<ServerConfig>, String> {
    let (cle_autorite, autorite) = lire_autorite(racine)?;
    let faire = || -> Result<_, rcgen::Error> {
        let mut p = CertificateParams::default();
        p.distinguished_name.push(DnType::CommonName, "Binome");
        p.subject_alt_names = vec![SanType::IpAddress(ip)];
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        p.use_authority_key_identifier_extension = true;
        // Les téléphones refusent plus de 398 jours.
        p.not_before = OffsetDateTime::now_utc() - time::Duration::days(1);
        p.not_after = p.not_before + time::Duration::days(397);
        let cle = KeyPair::generate()?;
        Ok((p.signed_by(&cle, &autorite, &cle_autorite)?, cle))
    };
    let (certificat, cle) = faire().map_err(|e| tr!("certificat local : {e}"))?;
    let mut config = ServerConfig::builder_with_provider(fournisseur())
        .with_safe_default_protocol_versions()
        .and_then(|b| {
            b.with_no_client_auth().with_single_cert(
                vec![certificat.der().clone()],
                PrivateKeyDer::Pkcs8(cle.serialize_der().into()),
            )
        })
        .map_err(|e| tr!("certificat local : {e}"))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// Un client lent ne retient pas les autres.
const POIGNEE: Duration = Duration::from_secs(10);

/// Un écouteur TCP dont chaque connexion est déjà en TLS.
pub(super) struct Ecoute {
    adresse: io::Result<SocketAddr>,
    pretes: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    tache: JoinHandle<()>,
}

impl Drop for Ecoute {
    fn drop(&mut self) {
        self.tache.abort();
    }
}

impl Ecoute {
    pub(super) fn new(l: TcpListener, tls: Arc<ServerConfig>) -> Self {
        let adresse = l.local_addr();
        let (tx, pretes) = mpsc::channel(16);
        let accepteur = TlsAcceptor::from(tls);
        let tache = tokio::spawn(async move {
            loop {
                let Ok((tcp, de)) = l.accept().await else {
                    // Plus de descripteurs, par exemple : souffler.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                // Comme `crate::aussitot` : au pire, la connexion reste lente.
                let _ = tcp.set_nodelay(true);
                let (accepteur, tx) = (accepteur.clone(), tx.clone());
                tokio::spawn(async move {
                    if let Ok(Ok(s)) = tokio::time::timeout(POIGNEE, accepteur.accept(tcp)).await {
                        let _ = tx.send((s, de)).await;
                    }
                });
            }
        });
        Self {
            adresse,
            pretes,
            tache,
        }
    }
}

impl axum::serve::Listener for Ecoute {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.pretes.recv().await {
            Some(c) => c,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.adresse
            .as_ref()
            .copied()
            .map_err(|e| io::Error::new(e.kind(), e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Un client qui ne connaît que l'autorité de `racine`.
    fn client(racine: &Path) -> reqwest::Client {
        let der = std::fs::read(fichier(racine)).unwrap();
        reqwest::Client::builder()
            .tls_built_in_root_certs(false)
            .add_root_certificate(reqwest::Certificate::from_der(&der).unwrap())
            .no_proxy()
            .build()
            .unwrap()
    }

    /// Le même, sous HTTP : une connexion TLS nue.
    fn connecteur(racine: &Path) -> tokio_rustls::TlsConnector {
        let der = std::fs::read(fichier(racine)).unwrap();
        let mut autorites = rustls::RootCertStore::empty();
        autorites.add(der.into()).unwrap();
        let config = rustls::ClientConfig::builder_with_provider(fournisseur())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(autorites)
            .with_no_client_auth();
        tokio_rustls::TlsConnector::from(Arc::new(config))
    }

    async fn ouvrir(racine: &Path, ip: &str) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = l.local_addr().unwrap();
        let tls = serveur(racine, ip.parse().unwrap()).unwrap();
        let app = axum::Router::new().route("/", axum::routing::get(|| async { "bonjour" }));
        let ecoute = Ecoute::new(l, tls);
        assert_eq!(axum::serve::Listener::local_addr(&ecoute).unwrap(), adresse);
        tokio::spawn(async move { axum::serve(ecoute, app).await });
        adresse
    }

    #[tokio::test]
    async fn l_autorite_installee_reconnait_le_serveur_meme_relance() {
        let dir = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            let a = ouvrir(dir.path(), "192.168.7.7").await;
            // L'adresse privée mène ici, le temps du test.
            let connecteur = connecteur(dir.path());
            // Une connexion muette ne bloque pas la suivante.
            let _muette = TcpStream::connect(a).await.unwrap();
            let joindre = async |ip: &str| {
                let nom = rustls::pki_types::ServerName::try_from(ip.to_string()).unwrap();
                let tcp = TcpStream::connect(a).await.unwrap();
                connecteur.connect(nom, tcp).await
            };
            assert!(joindre("192.168.7.7").await.is_ok());
            assert!(joindre("192.168.7.8").await.is_err(), "une autre adresse");
        }
        let droits = |n: &str| {
            let m = std::fs::metadata(dir.path().join(".certificat").join(n)).unwrap();
            m.permissions().mode() & 0o777
        };
        assert_eq!(droits("autorite.pem"), 0o600);
        assert_eq!(droits("."), 0o700);
    }

    #[tokio::test]
    async fn les_petits_messages_partent_aussitot() {
        let dir = tempfile::tempdir().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = l.local_addr().unwrap();
        let tls = serveur(dir.path(), "192.168.7.7".parse().unwrap()).unwrap();
        let mut ecoute = Ecoute::new(l, tls);
        let tcp = TcpStream::connect(adresse).await.unwrap();
        let nom = rustls::pki_types::ServerName::try_from("192.168.7.7").unwrap();
        let _client = connecteur(dir.path()).connect(nom, tcp).await.unwrap();
        let (prise, _) = axum::serve::Listener::accept(&mut ecoute).await;
        assert!(prise.get_ref().0.nodelay().unwrap());
    }

    #[tokio::test]
    async fn une_ecoute_fermee_rend_son_port() {
        let dir = tempfile::tempdir().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = l.local_addr().unwrap();
        let tls = serveur(dir.path(), "127.0.0.1".parse().unwrap()).unwrap();
        let ecoute = Ecoute::new(l, tls);
        assert!(TcpListener::bind(adresse).await.is_err());
        drop(ecoute);
        for _ in 0..100 {
            if TcpListener::bind(adresse).await.is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("le port est resté pris");
    }

    #[tokio::test]
    async fn l_autorite_ne_vaut_que_pour_un_reseau_prive() {
        let dir = tempfile::tempdir().unwrap();
        let a = ouvrir(dir.path(), "127.0.0.1").await;
        // Signée, mais hors des réseaux permis : refusée.
        let e = client(dir.path())
            .get(format!("https://127.0.0.1:{}/", a.port()))
            .send()
            .await;
        assert!(e.is_err());
    }
}
