//! Le proxy filtrant du réseau des conteneurs, et les relais des ports locaux.
//!
//! Un conteneur en liste blanche ou en liste noire n'a aucun réseau
//! (`--network none`) : il ne voit qu'un dossier de sockets Unix, ouvert ici
//! pour sa session. `proxy.sock` est un proxy HTTP(S) qui filtre par nom de
//! domaine, sans rien déchiffrer : la requête `CONNECT` (et le SNI du
//! `ClientHello` TLS qui suit, s'il y en a un), ou l'adresse et l'en-tête
//! `Host` d'une requête HTTP en clair. Chaque `p<port>.sock` relaie, octet pour
//! octet, vers `127.0.0.1:<port>` du PC : le moteur (pont MCP) et les modèles
//! locaux. Les règles sont dans `docs/securite.md`.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use binome_agents::container::{PROXY_SOCKET, relay_socket};
use binome_langue::tr;
use binome_store::reseau::normalize_host;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpStream, UnixListener};
use tokio::task::JoinHandle;

/// Taille maximale de l'en-tête d'une requête.
const MAX_HEAD: usize = 16 * 1024;
/// Taille maximale d'un `ClientHello` attendu pour lire son SNI.
const MAX_HELLO: usize = 16 * 1024 + 5;
/// Délai pour recevoir l'en-tête d'une requête.
const HEAD_TIMEOUT: Duration = Duration::from_secs(30);

/// Qui décide : le moteur, avec les réglages de l'agent de la session.
pub(crate) trait Policy: Send + Sync + 'static {
    /// `host` (normalisé) est-il joignable sur `port` ? `Err` : la raison du
    /// refus, rendue au client.
    fn decide(&self, host: &str, port: u16) -> Result<(), String>;
}

/// Comment joindre un hôte autorisé. Les adresses du PC lui-même (boucle
/// locale, adresse non précisée) sont toujours refusées : un conteneur ne
/// joint le PC que par ses relais.
#[derive(Debug, Default)]
pub(crate) struct Upstream {
    /// Adresses imposées (tests) : elles passent sans contrôle.
    overrides: HashMap<String, SocketAddr>,
    /// Pour le navigateur des agents (voir `docs/navigateur.md`).
    navigateur: bool,
}

/// Un nom du PC lui-même, aperçus de Binome compris (`*.localhost`).
pub(crate) fn est_le_pc(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<IpAddr>().is_ok_and(is_local)
}

/// Une adresse d'un réseau privé : la box, une imprimante, un autre PC.
fn est_privee(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            // 100.64/10 : les adresses de Tailscale et des opérateurs.
            v4.is_private() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => est_privee(IpAddr::V4(v4)),
            None => v6.is_unique_local() || v6.is_unicast_link_local(),
        },
    }
}

/// Un hôte qui dit lui-même être du réseau local.
pub(crate) fn est_du_reseau_local(host: &str) -> bool {
    match host.parse::<IpAddr>() {
        Ok(ip) => est_privee(ip),
        Err(_) => {
            !host.contains('.')
                || [".local", ".lan", ".home", ".internal", ".home.arpa"]
                    .iter()
                    .any(|s| host.ends_with(s))
        }
    }
}

/// Une adresse du PC lui-même ?
fn is_local(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    };
    ip.is_loopback() || ip.is_unspecified()
}

impl Upstream {
    #[cfg(test)]
    fn with(overrides: &[(&str, SocketAddr)]) -> Self {
        Self {
            overrides: overrides.iter().map(|(h, a)| (h.to_string(), *a)).collect(),
            navigateur: false,
        }
    }

    /// Celui du navigateur des agents : il joint le PC quand la politique
    /// l'a permis, et un nom d'Internet ne le mène jamais au réseau local.
    pub(crate) fn du_navigateur() -> Self {
        Self {
            overrides: HashMap::new(),
            navigateur: true,
        }
    }

    /// Ces adresses de `host` peuvent-elles être jointes ?
    fn permises(&self, host: &str, addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
        let prive = !self.navigateur || est_du_reseau_local(host);
        addrs
            .into_iter()
            .filter(|a| !is_local(a.ip()) && (prive || !est_privee(a.ip())))
            .collect()
    }

    async fn connect(&self, host: &str, port: u16) -> io::Result<TcpStream> {
        if let Some(addr) = self.overrides.get(host) {
            return TcpStream::connect(addr).await;
        }
        if self.navigateur && est_le_pc(host) {
            // Certains serveurs de développement n'écoutent qu'en IPv6.
            return match TcpStream::connect(("127.0.0.1", port)).await {
                Ok(s) => Ok(s),
                Err(_) => TcpStream::connect(("::1", port)).await,
            };
        }
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
        let remote = self.permises(host, addrs);
        if remote.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                tr!("adresse du PC ou du réseau local"),
            ));
        }
        TcpStream::connect(&remote[..]).await
    }
}

/// Une requête lue par le proxy.
#[derive(Debug, PartialEq, Eq)]
struct Request {
    method: String,
    target: String,
    version: String,
    headers: Vec<(String, String)>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Lit l'en-tête (jusqu'à la ligne vide). `None` : illisible.
fn parse_head(head: &[u8]) -> Option<Request> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target, version) = (first.next()?, first.next()?, first.next()?);
    if first.next().is_some()
        || method.is_empty()
        || target.is_empty()
        || !version.starts_with("HTTP/")
    {
        return None;
    }
    let mut headers = Vec::new();
    for line in lines.filter(|l| !l.is_empty()) {
        let (name, value) = line.split_once(':')?;
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    Some(Request {
        method: method.to_string(),
        target: target.to_string(),
        version: version.to_string(),
        headers,
    })
}

/// `hôte[:port]` (`[v6]:port` compris) → hôte normalisé et port.
fn host_port(text: &str, default_port: u16) -> Option<(String, u16)> {
    let (host, port) = match text.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && (!h.contains(':') || h.ends_with(']')) => {
            (h, p.parse().ok()?)
        }
        _ => (text, default_port),
    };
    Some((normalize_host(host)?, port))
}

/// Où va une requête.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    /// `CONNECT hôte:port` : un tunnel.
    Tunnel { host: String, port: u16 },
    /// Une requête HTTP en clair, à réécrire avec ce chemin.
    Http {
        host: String,
        port: u16,
        path: String,
    },
}

/// La destination d'une requête, ou la raison de la refuser (400).
fn target_of(req: &Request) -> Result<Target, &'static str> {
    if req.method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = host_port(&req.target, 443).ok_or(tr!("adresse illisible"))?;
        return Ok(Target::Tunnel { host, port });
    }
    let header = req
        .header("host")
        .map(|h| host_port(h, 80).ok_or(tr!("en-tête Host illisible")))
        .transpose()?;
    let (host, port, path) = if let Some(rest) = req.target.strip_prefix("http://") {
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], rest[i..].to_string()),
            None => (rest, "/".to_string()),
        };
        let (host, port) = host_port(authority, 80).ok_or(tr!("adresse illisible"))?;
        if header.as_ref().is_some_and(|(h, _)| *h != host) {
            return Err(tr!("l'en-tête Host ne correspond pas à l'adresse"));
        }
        (host, port, path)
    } else if req.target.starts_with('/') {
        let (host, port) = header.ok_or(tr!("en-tête Host manquant"))?;
        (host, port, req.target.clone())
    } else {
        return Err(tr!(
            "seuls CONNECT et les adresses http:// passent par le proxy"
        ));
    };
    Ok(Target::Http { host, port, path })
}

/// L'en-tête réécrit pour l'hôte : chemin seul, sans en-têtes du proxy, et
/// `Connection: close` (une connexion ne sert qu'une destination).
fn rewritten(req: &Request, path: &str) -> Vec<u8> {
    let mut out = format!("{} {path} {}\r\n", req.method, req.version);
    for (name, value) in &req.headers {
        let hop = [
            "proxy-connection",
            "proxy-authorization",
            "connection",
            "keep-alive",
        ]
        .iter()
        .any(|h| name.eq_ignore_ascii_case(h));
        if !hop {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    out.push_str("Connection: close\r\n\r\n");
    out.into_bytes()
}

/// Ce que contient le début d'un tunnel.
#[derive(Debug, PartialEq, Eq)]
enum Hello {
    /// Pas un `ClientHello` TLS.
    NotTls,
    /// Il manque des octets.
    Incomplete,
    /// Un `ClientHello`, avec son SNI s'il en a un.
    Tls(Option<String>),
}

/// Lit le SNI d'un `ClientHello` TLS, sans rien déchiffrer.
fn client_hello(bytes: &[u8]) -> Hello {
    if bytes.is_empty() {
        return Hello::Incomplete;
    }
    if bytes[0] != 0x16 {
        return Hello::NotTls;
    }
    if bytes.len() < 5 {
        return Hello::Incomplete;
    }
    let length = usize::from(u16::from_be_bytes([bytes[3], bytes[4]]));
    if bytes.len() < 5 + length {
        return Hello::Incomplete;
    }
    Hello::Tls(sni(&bytes[5..5 + length]))
}

/// Le SNI d'un message de poignée de main `ClientHello`.
fn sni(hs: &[u8]) -> Option<String> {
    let mut r = Reader { bytes: hs, at: 0 };
    if r.u8()? != 1 {
        return None;
    }
    r.skip(3 + 2 + 32)?; // longueur, version, aléa
    let session = usize::from(r.u8()?);
    r.skip(session)?;
    let suites = r.u16()?;
    r.skip(suites)?;
    let compression = usize::from(r.u8()?);
    r.skip(compression)?;
    let end = r.u16()? + r.at;
    while r.at < end {
        let (kind, len) = (r.u16()?, r.u16()?);
        if kind != 0 {
            r.skip(len)?;
            continue;
        }
        r.skip(2)?; // longueur de la liste
        if r.u8()? != 0 {
            return None;
        }
        let name_len = r.u16()?;
        let name = r.take(name_len)?;
        return String::from_utf8(name.to_vec()).ok();
    }
    None
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        // La fin est calculée une fois et devient la nouvelle position : un
        // lecteur qui n'avancerait pas ferait boucler l'analyse SNI.
        let end = self.at.checked_add(n)?;
        let out = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(out)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<usize> {
        self.take(2)
            .map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])))
    }
}

/// Une réponse courte du proxy, qui ferme la connexion.
fn answer(status: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// Lit l'en-tête d'une requête : ses octets, et ce qui le suit déjà reçu.
async fn read_head<S: AsyncRead + Unpin>(client: &mut S) -> io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(end + 4);
            buf.truncate(end);
            return Ok(Some((buf, rest)));
        }
        if buf.len() > MAX_HEAD {
            return Ok(None);
        }
        let n = client.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Sert une connexion au proxy.
pub(crate) async fn serve<S>(
    mut client: S,
    policy: &dyn Policy,
    upstream: &Upstream,
) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let head = match tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut client)).await {
        Ok(head) => head?,
        Err(_) => None,
    };
    let Some((head, rest)) = head else {
        return client
            .write_all(&answer("400 Bad Request", tr!("Requête illisible.")))
            .await;
    };
    let request = parse_head(&head);
    let target = match request.as_ref().map(target_of) {
        Some(Ok(target)) => target,
        Some(Err(why)) => {
            return client
                .write_all(&answer("400 Bad Request", &tr!("Requête refusée : {why}.")))
                .await;
        }
        None => {
            return client
                .write_all(&answer("400 Bad Request", tr!("Requête illisible.")))
                .await;
        }
    };
    let (host, port) = match &target {
        Target::Tunnel { host, port } | Target::Http { host, port, .. } => (host.clone(), *port),
    };
    if let Err(why) = policy.decide(&host, port) {
        let body = tr!(
            "Binome a refusé l'accès à {host} : {why}. L'humain peut autoriser ce domaine depuis le fil ; réessaie ensuite."
        );
        return client.write_all(&answer("403 Forbidden", &body)).await;
    }
    let server = match upstream.connect(&host, port).await {
        Ok(s) => s,
        Err(e) => {
            let body = tr!("Binome n'a pas pu joindre {host}:{port} : {e}.");
            return client.write_all(&answer("502 Bad Gateway", &body)).await;
        }
    };
    match target {
        Target::Tunnel { .. } => {
            client
                .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                .await?;
            tunnel(client, server, rest, &host, port, policy).await
        }
        Target::Http { path, .. } => {
            let mut first = rewritten(request.as_ref().unwrap(), &path);
            first.extend_from_slice(&rest);
            pipe(client, server, first).await
        }
    }
}

/// Le tunnel d'un `CONNECT` : le SNI du `ClientHello`, s'il nomme un autre
/// domaine, doit lui aussi être autorisé.
async fn tunnel<S>(
    client: S,
    server: TcpStream,
    mut first: Vec<u8>,
    host: &str,
    port: u16,
    policy: &dyn Policy,
) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut cr, mut cw) = tokio::io::split(client);
    let (mut sr, mut sw) = server.into_split();
    let down = async {
        tokio::io::copy(&mut sr, &mut cw).await?;
        cw.shutdown().await
    };
    let up = async {
        let mut chunk = [0u8; 4096];
        while client_hello(&first) == Hello::Incomplete && first.len() < MAX_HELLO {
            let n = cr.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            first.extend_from_slice(&chunk[..n]);
        }
        if let Hello::Tls(Some(name)) = client_hello(&first) {
            let name = normalize_host(&name).unwrap_or(name);
            if name != host {
                policy
                    .decide(&name, port)
                    .map_err(|why| io::Error::new(io::ErrorKind::PermissionDenied, why))?;
            }
        }
        sw.write_all(&first).await?;
        tokio::io::copy(&mut cr, &mut sw).await?;
        sw.shutdown().await
    };
    tokio::try_join!(down, up).map(|_| ())
}

/// Relie le client et l'hôte, après lui avoir envoyé `first`.
async fn pipe<S>(client: S, mut server: TcpStream, first: Vec<u8>) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    server.write_all(&first).await?;
    let mut client = client;
    tokio::io::copy_bidirectional(&mut client, &mut server)
        .await
        .map(|_| ())
}

/// Le dossier des sockets d'une session : court (une adresse de socket Unix
/// tient en 108 octets), privé à l'humain (0700), retiré à la fin.
pub(crate) fn socket_dir() -> io::Result<tempfile::TempDir> {
    let base = socket_base(std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from));
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new()
        .prefix("binome-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(base)
}

/// Où ranger les sockets : le dossier d'exécution de l'humain s'il existe et
/// laisse la place au nom des sockets, sinon le dossier temporaire.
fn socket_base(runtime: Option<PathBuf>) -> PathBuf {
    runtime
        .filter(|d| d.is_dir() && d.as_os_str().len() < 60)
        .unwrap_or_else(std::env::temp_dir)
}

/// Les sockets d'une session : le proxy et les relais. Tout se ferme quand
/// elle disparaît.
pub(crate) struct Gate {
    dir: tempfile::TempDir,
    _taches: Vec<Tache>,
}

impl Gate {
    /// Le dossier à monter dans le conteneur.
    pub(crate) fn dir(&self) -> &Path {
        self.dir.path()
    }
}

/// Une tâche arrêtée quand elle n'a plus de propriétaire.
pub(crate) struct Tache(JoinHandle<()>);

impl Tache {
    pub(crate) fn lancer(f: impl Future<Output = ()> + Send + 'static) -> Tache {
        Tache(tokio::spawn(f))
    }
}

impl Drop for Tache {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Le proxy du navigateur, sur un port du PC : Chromium ne sait pas joindre
/// une socket Unix. Rend ce port.
pub(crate) async fn ouvrir_proxy_local(policy: Arc<dyn Policy>) -> io::Result<(u16, Tache)> {
    let ecoute = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = ecoute.local_addr()?.port();
    let upstream = Arc::new(Upstream::du_navigateur());
    let tache = tokio::spawn(async move {
        while let Ok((stream, _)) = ecoute.accept().await {
            let (policy, upstream) = (Arc::clone(&policy), Arc::clone(&upstream));
            tokio::spawn(async move {
                let _ = serve(stream, policy.as_ref(), &upstream).await;
            });
        }
    });
    Ok((port, Tache(tache)))
}

/// Ouvre le proxy (`proxy.sock`) et un relais par port local de `relays`.
pub(crate) fn open_gate(
    dir: tempfile::TempDir,
    policy: Arc<dyn Policy>,
    relays: &[u16],
    upstream: Arc<Upstream>,
) -> io::Result<Gate> {
    let _taches = ecouter(dir.path(), policy, relays, upstream)?;
    Ok(Gate { dir, _taches })
}

/// Écoute dans `dir` : le proxy, et un relais par port.
fn ecouter(
    dir: &Path,
    policy: Arc<dyn Policy>,
    relays: &[u16],
    upstream: Arc<Upstream>,
) -> io::Result<Vec<Tache>> {
    let proxy = UnixListener::bind(dir.join(PROXY_SOCKET))?;
    let mut taches = vec![Tache::lancer(async move {
        while let Ok((stream, _)) = proxy.accept().await {
            let (policy, upstream) = (Arc::clone(&policy), Arc::clone(&upstream));
            tokio::spawn(async move {
                let _ = serve(stream, policy.as_ref(), &upstream).await;
            });
        }
    })];
    for &port in relays {
        let listener = UnixListener::bind(dir.join(relay_socket(port)))?;
        taches.push(Tache::lancer(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    if let Ok(mut local) = TcpStream::connect(("127.0.0.1", port)).await {
                        let _ = tokio::io::copy_bidirectional(&mut stream, &mut local).await;
                    }
                });
            }
        }));
    }
    Ok(taches)
}

/// Tout Internet, comme le moteur de conteneurs quand il télécharge une image.
pub(crate) struct Internet;

impl Policy for Internet {
    fn decide(&self, _: &str, _: u16) -> Result<(), String> {
        Ok(())
    }
}

/// Ouvre dans `dir` la sortie des moteurs qui tournent dans un conteneur de
/// projet : ils téléchargent les images et les fabriquent. Aucun agent n'y a
/// accès.
pub fn sortie_des_images(dir: &Path) -> io::Result<binome_maitre::gestion::Garde> {
    Ok(Box::new(ecouter(
        dir,
        Arc::new(Internet),
        &[],
        Arc::default(),
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn the_browser_never_reaches_the_home_network_by_a_public_name() {
        for pc in [
            "localhost",
            "apercu-a.localhost",
            "127.0.0.1",
            "::1",
            "0.0.0.0",
        ] {
            assert!(est_le_pc(pc), "{pc}");
        }
        for ailleurs in ["exemple.fr", "localhost.fr", "xlocalhost", "192.168.1.1"] {
            assert!(!est_le_pc(ailleurs), "{ailleurs}");
        }
        for local in [
            "192.168.1.1",
            "10.0.0.1",
            "172.16.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "100.127.0.1",
            "fd00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
            "nas",
            "nas.local",
            "box.lan",
            "a.home",
            "x.internal",
            "x.home.arpa",
        ] {
            assert!(est_du_reseau_local(local), "{local}");
        }
        for public in [
            "1.1.1.1",
            "100.63.0.1",
            "100.128.0.1",
            "101.64.0.1",
            "2606:4700::1",
            "exemple.fr",
            "local.fr",
        ] {
            assert!(!est_du_reseau_local(public), "{public}");
        }
        let a = |ip: &str| SocketAddr::new(ip.parse().unwrap(), 80);
        let toutes = || vec![a("127.0.0.1"), a("192.168.1.1"), a("1.1.1.1")];
        let navigateur = Upstream::du_navigateur();
        assert_eq!(navigateur.permises("exemple.fr", toutes()), [a("1.1.1.1")]);
        assert_eq!(
            navigateur.permises("nas.local", toutes()),
            [a("192.168.1.1"), a("1.1.1.1")]
        );
        assert_eq!(
            Upstream::default().permises("exemple.fr", toutes()),
            [a("192.168.1.1"), a("1.1.1.1")],
            "un conteneur garde ses règles"
        );
    }

    #[test]
    fn the_reader_moves_forward_after_each_read() {
        // Un lecteur qui n'avance pas relirait le même octet sans fin : ce test
        // échoue tout de suite au lieu de laisser l'analyse SNI tourner en rond.
        let mut r = Reader {
            bytes: &[1, 2, 3, 4, 5],
            at: 0,
        };
        assert_eq!(r.u8(), Some(1));
        assert_eq!(r.u8(), Some(2));
        assert_eq!(r.take(2), Some(&[3, 4][..]));
        assert_eq!(r.at, 4);
        assert_eq!(r.take(2), None);
        assert_eq!(r.u8(), Some(5));
    }
    use tokio::net::TcpListener;

    #[test]
    fn local_addresses_are_never_reached_directly() {
        for local in [
            "127.0.0.1",
            "127.8.9.1",
            "::1",
            "0.0.0.0",
            "::",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_local(local.parse().unwrap()), "{local}");
        }
        for remote in [
            "93.184.216.34",
            "192.168.1.2",
            "2606:4700::1",
            "::ffff:8.8.8.8",
        ] {
            assert!(!is_local(remote.parse().unwrap()), "{remote}");
        }
    }

    #[test]
    fn a_request_head_is_read_line_by_line() {
        let r =
            parse_head(b"CONNECT exemple.fr:443 HTTP/1.1\r\nHost: exemple.fr:443\r\nX-Vide:\r\n")
                .unwrap();
        assert_eq!(r.method, "CONNECT");
        assert_eq!(r.target, "exemple.fr:443");
        assert_eq!(r.version, "HTTP/1.1");
        assert_eq!(r.header("HOST"), Some("exemple.fr:443"));
        assert_eq!(r.header("x-vide"), Some(""));
        assert_eq!(r.header("absent"), None);
        for bad in [
            &b"GET / HTTP/1.1 en-trop"[..],
            b"GET /",
            b"GET / FTP/1",
            b" / HTTP/1.1",
            b"GET  HTTP/1.1",
            b"GET / HTTP/1.1\r\nsans-deux-points",
            b"\xff\xfe",
        ] {
            assert_eq!(parse_head(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn host_and_port_are_split_ipv6_included() {
        assert_eq!(
            host_port("Exemple.FR:8443", 443),
            Some(("exemple.fr".into(), 8443))
        );
        assert_eq!(
            host_port("exemple.fr", 443),
            Some(("exemple.fr".into(), 443))
        );
        assert_eq!(
            host_port("[2001:db8::1]:443", 80),
            Some(("2001:db8::1".into(), 443))
        );
        assert_eq!(
            host_port("2001:db8::1", 80),
            Some(("2001:db8::1".into(), 80))
        );
        assert_eq!(host_port("[::1]", 80), Some(("::1".into(), 80)));
        assert_eq!(host_port("exemple.fr:quatre", 443), None);
        assert_eq!(host_port("exemple.fr:70000", 443), None);
        assert_eq!(host_port(":443", 80), None);
        assert_eq!(host_port("a b:443", 80), None);
    }

    fn request(head: &str) -> Request {
        parse_head(head.as_bytes()).unwrap()
    }

    #[test]
    fn each_request_goes_to_its_host() {
        assert_eq!(
            target_of(&request("CONNECT Api.Exemple.fr:443 HTTP/1.1")),
            Ok(Target::Tunnel {
                host: "api.exemple.fr".into(),
                port: 443
            })
        );
        assert_eq!(
            target_of(&request("connect exemple.fr HTTP/1.1")),
            Ok(Target::Tunnel {
                host: "exemple.fr".into(),
                port: 443
            })
        );
        assert_eq!(
            target_of(&request(
                "GET http://exemple.fr:8080/a?b HTTP/1.1\r\nHost: exemple.fr:8080"
            )),
            Ok(Target::Http {
                host: "exemple.fr".into(),
                port: 8080,
                path: "/a?b".into()
            })
        );
        assert_eq!(
            target_of(&request("GET http://exemple.fr HTTP/1.1")),
            Ok(Target::Http {
                host: "exemple.fr".into(),
                port: 80,
                path: "/".into()
            })
        );
        assert_eq!(
            target_of(&request("GET /x HTTP/1.1\r\nHost: exemple.fr")),
            Ok(Target::Http {
                host: "exemple.fr".into(),
                port: 80,
                path: "/x".into()
            })
        );
    }

    #[test]
    fn a_request_that_could_fool_the_filter_is_refused() {
        let err = |head: &str| target_of(&request(head)).unwrap_err();
        assert_eq!(err("CONNECT a%b:443 HTTP/1.1"), "adresse illisible");
        assert_eq!(
            err("GET http://autorise.fr/ HTTP/1.1\r\nHost: interdit.fr"),
            "l'en-tête Host ne correspond pas à l'adresse"
        );
        assert_eq!(err("GET /x HTTP/1.1"), "en-tête Host manquant");
        assert_eq!(
            err("GET /x HTTP/1.1\r\nHost: a b"),
            "en-tête Host illisible"
        );
        assert_eq!(err("GET http://a%20b/ HTTP/1.1"), "adresse illisible");
        assert_eq!(
            err("GET https://exemple.fr/ HTTP/1.1"),
            "seuls CONNECT et les adresses http:// passent par le proxy"
        );
    }

    #[test]
    fn a_plain_request_is_rewritten_for_the_host_and_closed_after() {
        let r = request(
            "GET http://exemple.fr/p HTTP/1.1\r\nHost: exemple.fr\r\nProxy-Connection: keep-alive\r\nproxy-authorization: x\r\nConnection: keep-alive\r\nKeep-Alive: 5\r\nAccept: */*",
        );
        assert_eq!(
            String::from_utf8(rewritten(&r, "/p")).unwrap(),
            "GET /p HTTP/1.1\r\nHost: exemple.fr\r\nAccept: */*\r\nConnection: close\r\n\r\n"
        );
    }

    /// Un `ClientHello` TLS minimal, avec `sni` s'il est donné et une
    /// extension de plus avant lui.
    fn hello(sni: Option<&str>) -> Vec<u8> {
        hello_with(sni, 0, &[])
    }

    /// Un `ClientHello` : `padding` octets d'extension de remplissage, et
    /// `after` collé après les extensions (hors d'elles).
    fn hello_with(sni: Option<&str>, padding: usize, after: &[u8]) -> Vec<u8> {
        let mut ext = vec![0x00, 0x0b, 0x00, 0x02, 0x01, 0x00]; // ec_point_formats
        if padding > 0 {
            ext.extend([0x00, 0x15]);
            ext.extend((padding as u16).to_be_bytes());
            ext.extend(vec![0u8; padding]);
        }
        if let Some(name) = sni {
            ext.extend(sni_extension(name));
        }
        let mut body = vec![0x03, 0x03];
        body.extend([7u8; 32]);
        // Un identifiant de session de 32 octets, comme les navigateurs.
        body.push(32);
        body.extend([5u8; 32]);
        body.extend([0x00, 0x02, 0x13, 0x01]); // suites
        body.extend([0x01, 0x00]); // compression
        body.extend((ext.len() as u16).to_be_bytes());
        body.extend(ext);
        body.extend(after);
        let mut hs = vec![0x01];
        hs.extend(&(body.len() as u32).to_be_bytes()[1..]);
        hs.extend(body);
        let mut record = vec![0x16, 0x03, 0x01];
        record.extend((hs.len() as u16).to_be_bytes());
        record.extend(hs);
        record
    }

    fn sni_extension(name: &str) -> Vec<u8> {
        let n = name.len() as u16;
        let mut ext = vec![0x00, 0x00];
        ext.extend((n + 5).to_be_bytes());
        ext.extend((n + 3).to_be_bytes());
        ext.push(0);
        ext.extend(n.to_be_bytes());
        ext.extend(name.as_bytes());
        ext
    }

    #[test]
    fn the_sni_of_a_client_hello_is_read_without_decrypting() {
        let full = hello(Some("api.exemple.fr"));
        assert_eq!(
            client_hello(&full),
            Hello::Tls(Some("api.exemple.fr".into()))
        );
        assert_eq!(client_hello(&hello(None)), Hello::Tls(None));
        assert_eq!(client_hello(&full[..3]), Hello::Incomplete);
        assert_eq!(client_hello(&full[..full.len() - 1]), Hello::Incomplete);
        assert_eq!(client_hello(&[]), Hello::Incomplete);
        assert_eq!(client_hello(b"SSH-2.0-OpenSSH"), Hello::NotTls);
        // Pas un ClientHello, ou un ClientHello abîmé : pas de SNI.
        let mut server_hello = full.clone();
        server_hello[5] = 2;
        assert_eq!(client_hello(&server_hello), Hello::Tls(None));
        let mut other_type = full.clone();
        let at = full.len() - "api.exemple.fr".len() - 3;
        other_type[at] = 1;
        assert_eq!(client_hello(&other_type), Hello::Tls(None));
        let mut cut = full.clone();
        cut.truncate(full.len() - 4);
        let len = (cut.len() - 5) as u16;
        cut[3..5].copy_from_slice(&len.to_be_bytes());
        assert_eq!(client_hello(&cut), Hello::Tls(None));
        let mut bad_utf8 = full.clone();
        let last = bad_utf8.len() - 1;
        bad_utf8[last] = 0xff;
        assert_eq!(client_hello(&bad_utf8), Hello::Tls(None));
    }

    #[test]
    fn the_sni_is_read_only_inside_the_extensions() {
        // Un enregistrement vide est complet, sans SNI.
        assert_eq!(
            client_hello(&[0x16, 0x03, 0x01, 0x00, 0x00]),
            Hello::Tls(None)
        );
        // Des octets après les extensions ne sont pas une extension, même
        // s'ils en ont l'air.
        let after = sni_extension("cache.fr");
        assert_eq!(client_hello(&hello_with(None, 0, &after)), Hello::Tls(None));
        assert_eq!(
            client_hello(&hello_with(Some("vrai.fr"), 0, &after)),
            Hello::Tls(Some("vrai.fr".into()))
        );
    }

    #[test]
    fn the_sockets_go_to_a_short_runtime_dir_or_else_to_tmp() {
        let tmp = std::env::temp_dir();
        assert_eq!(socket_base(None), tmp);
        let root = tempfile::tempdir().unwrap();
        // Un chemin de 59 caractères existe : il sert ; à 60, trop long.
        let at = |n: usize| {
            let used = root.path().as_os_str().len() + 1;
            let d = root.path().join("d".repeat(n - used));
            std::fs::create_dir_all(&d).unwrap();
            assert_eq!(d.as_os_str().len(), n);
            d
        };
        let short = at(59);
        assert_eq!(socket_base(Some(short.clone())), short);
        assert_eq!(socket_base(Some(at(60))), tmp);
        // Absent : le dossier temporaire.
        assert_eq!(socket_base(Some(root.path().join("absent"))), tmp);
    }

    #[tokio::test]
    async fn a_head_of_twelve_kib_is_read_whole() {
        let mut long = b"GET / HTTP/1.1\r\nHost: a.fr\r\nX-Long: ".to_vec();
        long.extend(vec![b'a'; 12_000]);
        let size = long.len();
        long.extend(b"\r\n\r\nreste");
        let (head, rest) = read_head(&mut &long[..]).await.unwrap().unwrap();
        assert_eq!(head.len(), size);
        assert_eq!(rest, b"reste");
    }

    #[test]
    fn the_proxy_answers_are_short_and_close_the_connection() {
        assert_eq!(
            String::from_utf8(answer("403 Forbidden", "non")).unwrap(),
            "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 3\r\nConnection: close\r\n\r\nnon"
        );
        assert!(
            String::from_utf8(answer("400 Bad Request", "é"))
                .unwrap()
                .contains("Content-Length: 2\r\n")
        );
    }

    /// Autorise les domaines de `allowed` et note chaque question.
    #[derive(Default)]
    struct Liste {
        allowed: Vec<&'static str>,
        asked: Mutex<Vec<(String, u16)>>,
    }

    impl Policy for Liste {
        fn decide(&self, host: &str, port: u16) -> Result<(), String> {
            self.asked.lock().unwrap().push((host.to_string(), port));
            if self.allowed.contains(&host) {
                Ok(())
            } else {
                Err("hors de la liste blanche".into())
            }
        }
    }

    /// Un hôte de test : il note ce qu'il reçoit et répond `réponse`.
    async fn origin(reply: &'static [u8]) -> (SocketAddr, Arc<Mutex<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let log = Arc::clone(&log);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    if let Ok(n) = s.read(&mut buf).await {
                        log.lock().unwrap().extend_from_slice(&buf[..n]);
                    }
                    let _ = s.write_all(reply).await;
                });
            }
        });
        (addr, seen)
    }

    /// Le proxy sur un vrai port TCP local, avec `policy` et `upstream`.
    async fn proxy(policy: Arc<Liste>, upstream: Upstream) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let upstream = Arc::new(upstream);
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                let (policy, upstream) = (Arc::clone(&policy), Arc::clone(&upstream));
                tokio::spawn(async move {
                    let _ = serve(s, policy.as_ref(), &upstream).await;
                });
            }
        });
        addr
    }

    /// Envoie `bytes` au proxy et lit tout ce qu'il répond.
    async fn exchange(proxy: SocketAddr, bytes: &[u8]) -> String {
        let mut c = TcpStream::connect(proxy).await.unwrap();
        c.write_all(bytes).await.unwrap();
        let mut out = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), c.read_to_end(&mut out)).await;
        String::from_utf8_lossy(&out).into_owned()
    }

    #[tokio::test]
    async fn an_allowed_tunnel_reaches_its_host() {
        let (addr, seen) = origin(b"bonjour").await;
        let policy = Arc::new(Liste {
            allowed: vec!["permis.fr"],
            ..Default::default()
        });
        let p = proxy(Arc::clone(&policy), Upstream::with(&[("permis.fr", addr)])).await;
        let out = exchange(
            p,
            b"CONNECT permis.fr:443 HTTP/1.1\r\nHost: permis.fr:443\r\n\r\nsalut",
        )
        .await;
        assert_eq!(out, "HTTP/1.1 200 Connection established\r\n\r\nbonjour");
        assert_eq!(&*seen.lock().unwrap(), b"salut");
        assert_eq!(
            *policy.asked.lock().unwrap(),
            [("permis.fr".to_string(), 443)]
        );
    }

    #[tokio::test]
    async fn a_refused_domain_gets_a_403_that_names_it() {
        let (addr, seen) = origin(b"jamais").await;
        let policy = Arc::new(Liste::default());
        let p = proxy(
            Arc::clone(&policy),
            Upstream::with(&[("interdit.fr", addr)]),
        )
        .await;
        let out = exchange(p, b"CONNECT Interdit.FR:443 HTTP/1.1\r\n\r\n").await;
        assert!(out.starts_with("HTTP/1.1 403 Forbidden\r\n"), "{out}");
        assert!(out.ends_with(
            "Binome a refusé l'accès à interdit.fr : hors de la liste blanche. L'humain peut autoriser ce domaine depuis le fil ; réessaie ensuite."
        ), "{out}");
        let out = exchange(
            p,
            b"GET http://interdit.fr/ HTTP/1.1\r\nHost: interdit.fr\r\n\r\n",
        )
        .await;
        assert!(out.starts_with("HTTP/1.1 403"), "{out}");
        assert!(seen.lock().unwrap().is_empty(), "l'hôte n'a rien reçu");
        assert_eq!(
            *policy.asked.lock().unwrap(),
            [
                ("interdit.fr".to_string(), 443),
                ("interdit.fr".to_string(), 80)
            ]
        );
    }

    #[tokio::test]
    async fn an_allowed_plain_request_is_rewritten_and_its_answer_relayed() {
        let (addr, seen) = origin(b"HTTP/1.1 200 OK\r\n\r\ncontenu").await;
        let policy = Arc::new(Liste {
            allowed: vec!["permis.fr"],
            ..Default::default()
        });
        let p = proxy(policy, Upstream::with(&[("permis.fr", addr)])).await;
        let out = exchange(
            p,
            b"GET http://permis.fr/page HTTP/1.1\r\nHost: permis.fr\r\nProxy-Connection: keep-alive\r\n\r\n",
        )
        .await;
        assert_eq!(out, "HTTP/1.1 200 OK\r\n\r\ncontenu");
        assert_eq!(
            String::from_utf8(seen.lock().unwrap().clone()).unwrap(),
            "GET /page HTTP/1.1\r\nHost: permis.fr\r\nConnection: close\r\n\r\n"
        );
    }

    #[tokio::test]
    async fn bad_requests_get_a_400() {
        let p = proxy(Arc::new(Liste::default()), Upstream::default()).await;
        let out = exchange(p, b"n'importe quoi\r\n\r\n").await;
        assert!(
            out.starts_with("HTTP/1.1 400 Bad Request\r\n") && out.ends_with("Requête illisible."),
            "{out}"
        );
        let out = exchange(p, b"GET /x HTTP/1.1\r\n\r\n").await;
        assert!(
            out.ends_with("Requête refusée : en-tête Host manquant."),
            "{out}"
        );
        // Un en-tête sans fin.
        let mut c = TcpStream::connect(p).await.unwrap();
        c.write_all(&vec![b'a'; MAX_HEAD + 100]).await.unwrap();
        let mut out = Vec::new();
        c.read_to_end(&mut out).await.unwrap();
        assert!(String::from_utf8_lossy(&out).starts_with("HTTP/1.1 400"));
        // Une connexion fermée avant la fin de l'en-tête.
        let mut c = TcpStream::connect(p).await.unwrap();
        c.write_all(b"CONNECT a").await.unwrap();
        c.shutdown().await.unwrap();
        let mut out = Vec::new();
        c.read_to_end(&mut out).await.unwrap();
        assert!(String::from_utf8_lossy(&out).starts_with("HTTP/1.1 400"));
    }

    #[tokio::test]
    async fn the_head_may_come_in_several_pieces() {
        let (addr, _) = origin(b"ok").await;
        let policy = Arc::new(Liste {
            allowed: vec!["permis.fr"],
            ..Default::default()
        });
        let p = proxy(policy, Upstream::with(&[("permis.fr", addr)])).await;
        let mut c = TcpStream::connect(p).await.unwrap();
        c.write_all(b"CONNECT permis.fr:443 HT").await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        c.write_all(b"TP/1.1\r\n\r\n").await.unwrap();
        let mut buf = [0u8; 64];
        let n = c.read(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"HTTP/1.1 200"));
    }

    #[tokio::test]
    async fn the_pc_itself_and_unreachable_hosts_get_a_502() {
        let policy = Arc::new(Liste {
            allowed: vec!["localhost", "127.0.0.1", "nulle-part.invalid"],
            ..Default::default()
        });
        let p = proxy(policy, Upstream::default()).await;
        for target in ["localhost:22", "127.0.0.1:7070"] {
            let out = exchange(p, format!("CONNECT {target} HTTP/1.1\r\n\r\n").as_bytes()).await;
            assert!(out.starts_with("HTTP/1.1 502 Bad Gateway\r\n"), "{out}");
            assert!(out.contains("adresse du PC ou du réseau local"), "{out}");
        }
        let out = exchange(p, b"CONNECT nulle-part.invalid:443 HTTP/1.1\r\n\r\n").await;
        assert!(out.starts_with("HTTP/1.1 502"), "{out}");
        assert!(
            out.contains("Binome n'a pas pu joindre nulle-part.invalid:443"),
            "{out}"
        );
    }

    #[tokio::test]
    async fn the_sni_must_be_allowed_too() {
        let (addr, seen) = origin(b"").await;
        let policy = Arc::new(Liste {
            allowed: vec!["permis.fr"],
            ..Default::default()
        });
        let p = proxy(Arc::clone(&policy), Upstream::with(&[("permis.fr", addr)])).await;
        // Le SNI nomme un domaine refusé : le tunnel est coupé sans rien envoyer.
        let mut c = TcpStream::connect(p).await.unwrap();
        c.write_all(b"CONNECT permis.fr:443 HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let hello = hello(Some("Interdit.fr"));
        c.write_all(&hello[..10]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        c.write_all(&hello[10..]).await.unwrap();
        let mut out = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), c.read_to_end(&mut out)).await;
        assert_eq!(
            String::from_utf8_lossy(&out),
            "HTTP/1.1 200 Connection established\r\n\r\n"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(
            policy.asked.lock().unwrap()[1],
            ("interdit.fr".to_string(), 443)
        );
        // Le même domaine, ou un SNI autorisé : il passe.
        let mut ok = b"CONNECT permis.fr:443 HTTP/1.1\r\n\r\n".to_vec();
        ok.extend(super::tests::hello(Some("permis.fr")));
        exchange(p, &ok).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            &*seen.lock().unwrap(),
            &super::tests::hello(Some("permis.fr"))
        );
        assert_eq!(
            policy.asked.lock().unwrap().len(),
            3,
            "pas de seconde question"
        );
    }

    #[tokio::test]
    async fn the_sni_of_a_hello_of_the_largest_record_is_checked() {
        let (addr, seen) = origin(b"").await;
        let policy = Arc::new(Liste {
            allowed: vec!["permis.fr"],
            ..Default::default()
        });
        let p = proxy(Arc::clone(&policy), Upstream::with(&[("permis.fr", addr)])).await;
        // Un enregistrement TLS de 16 Kio, le plus grand permis.
        let base = hello_with(Some("interdit.fr"), 1, &[]).len();
        let big = hello_with(Some("interdit.fr"), 1 + 16 * 1024 + 5 - base, &[]);
        assert_eq!(big.len(), 16 * 1024 + 5);
        // Il arrive en deux fois : les 9 derniers octets se font attendre.
        let mut c = TcpStream::connect(p).await.unwrap();
        let mut bytes = b"CONNECT permis.fr:443 HTTP/1.1\r\n\r\n".to_vec();
        bytes.extend(&big[..big.len() - 9]);
        c.write_all(&bytes).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        c.write_all(&big[big.len() - 9..]).await.unwrap();
        let mut out = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), c.read_to_end(&mut out)).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(
            policy.asked.lock().unwrap()[1],
            ("interdit.fr".to_string(), 443)
        );
    }

    #[tokio::test]
    async fn a_hello_longer_than_a_record_is_not_awaited() {
        let (addr, seen) = origin(b"").await;
        let policy = Arc::new(Liste {
            allowed: vec!["permis.fr"],
            ..Default::default()
        });
        let p = proxy(policy, Upstream::with(&[("permis.fr", addr)])).await;
        // Un en-tête qui annonce 64 Kio : passé la taille du plus grand
        // enregistrement, le proxy cesse d'attendre la suite et transmet ce
        // qu'il a.
        let mut c = TcpStream::connect(p).await.unwrap();
        let mut bytes = b"CONNECT permis.fr:443 HTTP/1.1\r\n\r\n\x16\x03\x01\xff\xff".to_vec();
        bytes.extend(vec![1u8; 16 * 1024]);
        c.write_all(&bytes).await.unwrap();
        let mut waited = 0;
        while seen.lock().unwrap().is_empty() && waited < 100 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            waited += 1;
        }
        assert_eq!(&seen.lock().unwrap()[..5], b"\x16\x03\x01\xff\xff");
        drop(c);
    }

    #[tokio::test]
    async fn a_tunnel_that_is_not_tls_passes_once_its_domain_is_allowed() {
        let (addr, seen) = origin(b"SSH-2.0-serveur").await;
        let policy = Arc::new(Liste {
            allowed: vec!["permis.fr"],
            ..Default::default()
        });
        let p = proxy(policy, Upstream::with(&[("permis.fr", addr)])).await;
        let out = exchange(p, b"CONNECT permis.fr:22 HTTP/1.1\r\n\r\nSSH-2.0-client").await;
        assert!(out.ends_with("SSH-2.0-serveur"), "{out}");
        assert_eq!(&*seen.lock().unwrap(), b"SSH-2.0-client");
    }

    #[tokio::test]
    async fn the_gate_opens_the_proxy_and_one_relay_per_local_port_then_closes() {
        let (addr, seen) = origin(b"du moteur").await;
        let policy = Arc::new(Liste::default());
        let gate = open_gate(
            socket_dir().unwrap(),
            Arc::clone(&policy) as Arc<dyn Policy>,
            &[addr.port()],
            Arc::new(Upstream::default()),
        )
        .unwrap();
        let dir = gate.dir().to_path_buf();
        assert!(dir.as_os_str().len() < 80, "{}", dir.display());
        assert!(
            dir.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("binome-")
        );
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        // Le relais : octet pour octet vers 127.0.0.1:<port>.
        let mut relay = tokio::net::UnixStream::connect(dir.join(relay_socket(addr.port())))
            .await
            .unwrap();
        relay.write_all(b"appel").await.unwrap();
        let mut out = Vec::new();
        relay.read_to_end(&mut out).await.unwrap();
        assert_eq!(out, b"du moteur");
        assert_eq!(&*seen.lock().unwrap(), b"appel");
        // Le proxy filtre.
        let mut proxy = tokio::net::UnixStream::connect(dir.join(PROXY_SOCKET))
            .await
            .unwrap();
        proxy
            .write_all(b"CONNECT x.fr:443 HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut out = Vec::new();
        proxy.read_to_end(&mut out).await.unwrap();
        assert!(out.starts_with(b"HTTP/1.1 403"));
        drop(gate);
        assert!(!dir.exists(), "le dossier des sockets est retiré");
        // Ses tâches sont arrêtées : plus personne ne tient la politique.
        let mut waited = 0;
        while Arc::strong_count(&policy) > 1 && waited < 100 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            waited += 1;
        }
        assert_eq!(Arc::strong_count(&policy), 1);
    }
}
