//! Les tunnels de bout en bout : de vraies pages (WebSocket) sur un vrai
//! moteur, et des back-ends joués par une socket, ou par les deux SDK.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use binome_core::cartes::{Code, Manifest};
use binome_core::{Actor, ops};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UnixStream};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message as Trame;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use super::bouts::PLACE;
use super::*;
use crate::AppState;
use crate::cartes::prise::Prise;

const LONG: Duration = Duration::from_secs(20);
/// Assez pour qu'un message déjà parti arrive.
const COURT: Duration = Duration::from_millis(200);

struct Essai {
    hote: String,
    projet: String,
    room: Arc<Room>,
    dossier: tempfile::TempDir,
}

impl Essai {
    async fn new() -> Essai {
        let dossier = tempfile::tempdir().unwrap();
        let store = binome_store::Store::open(dossier.path().join("donnees")).unwrap();
        let projet = store.create_project("P").unwrap().id;
        let state = AppState::new(store, "jeton");
        let room = state.room(&projet).unwrap();
        let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hote = ecoute.local_addr().unwrap().to_string();
        tokio::spawn(async move { axum::serve(ecoute, crate::router(state)).await });
        Essai {
            hote,
            projet,
            room,
            dossier,
        }
    }

    fn carte_sur(&self, canevas: &str, tunnels: Value) -> String {
        let m = Manifest::lire(&json!({ "tunnels": tunnels })).unwrap();
        let place = (0.0, 0.0, 100.0, 100.0);
        self.room
            .edit(&Actor::system(), "carte", |doc| {
                cartes::creer(doc, canevas, place, "C", &Code::default(), &m, None)
            })
            .unwrap()
    }

    fn carte(&self, tunnels: Value) -> String {
        self.carte_sur("root", tunnels)
    }

    fn manifeste(&self, carte: &str, tunnels: Value) {
        let v = json!({ "tunnels": tunnels });
        self.room
            .edit(&Actor::system(), "manifeste", |doc| {
                cartes::ecrire_valeur(doc, carte, "manifeste", Some(&v))
            })
            .unwrap();
    }

    fn prise(&self, carte: &str) -> Prise {
        let dossier = self.dossier.path().join(carte);
        std::fs::create_dir(&dossier).unwrap();
        let c = self.room.read(|doc| cartes::lire(doc, carte)).unwrap();
        Prise {
            room: self.room.clone(),
            carte: carte.into(),
            manifeste: c.manifeste,
            dossier,
        }
    }

    async fn relier(
        &self,
        carte: &str,
        nom: &str,
    ) -> Result<Page, tokio_tungstenite::tungstenite::Error> {
        let url = format!(
            "ws://{}/api/projects/{}/cartes/{carte}/tunnels?nom={nom}&token=jeton",
            self.hote, self.projet
        );
        connect_async(url).await.map(|(ws, _)| Page(ws))
    }

    /// Une page qui a lu son mode.
    async fn page(&self, carte: &str, nom: &str) -> Page {
        let mut p = self.relier(carte, nom).await.unwrap();
        assert!(p.texte().await["mode"].is_string());
        p
    }

    fn passage(&self, carte: &str, nom: &str, cote: Cote) -> Passage {
        let p = self.room.tunnels.passages();
        p.get(&(carte.into(), nom.into(), cote))
            .cloned()
            .unwrap_or_default()
    }
}

struct Page(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Page {
    async fn trame(&mut self) -> Trame {
        let t = timeout(LONG, self.0.next()).await.expect("une trame");
        t.expect("la page est reliée").unwrap()
    }

    async fn texte(&mut self) -> Value {
        match self.trame().await {
            Trame::Text(t) => serde_json::from_str(&t).unwrap(),
            autre => panic!("du texte attendu, pas {autre:?}"),
        }
    }

    async fn ouvert(&mut self, ouvert: bool) {
        assert_eq!(self.texte().await, json!({ "ouvert": ouvert }));
    }

    /// Le message suivant, sans dire qu'il est lu.
    async fn message(&mut self) -> Vec<u8> {
        match self.trame().await {
            Trame::Binary(b) => b.to_vec(),
            autre => panic!("un message attendu, pas {autre:?}"),
        }
    }

    async fn envoyer(&mut self, octets: impl Into<Vec<u8>>) {
        self.0
            .send(Trame::Binary(octets.into().into()))
            .await
            .unwrap();
    }

    async fn lus(&mut self, n: usize) {
        let t = json!({ "lus": n }).to_string();
        self.0.send(Trame::Text(t.into())).await.unwrap();
    }

    async fn rien(&mut self) {
        let recu = timeout(COURT, self.0.next()).await;
        assert!(recu.is_err(), "rien attendu, pas {recu:?}");
    }

    async fn fermee(&mut self) {
        let fin = timeout(LONG, self.0.next()).await.expect("la fermeture");
        assert!(
            matches!(fin, None | Some(Err(_)) | Some(Ok(Trame::Close(_)))),
            "{fin:?}"
        );
    }
}

struct BackEnd(UnixStream);

impl BackEnd {
    async fn new(prise: &Prise, socket: &str) -> BackEnd {
        BackEnd(
            UnixStream::connect(prise.dossier.join(socket))
                .await
                .unwrap(),
        )
    }

    async fn envoyer(&mut self, octets: &[u8]) {
        let n = u32::try_from(octets.len()).unwrap();
        self.0.write_all(&n.to_be_bytes()).await.unwrap();
        self.0.write_all(octets).await.unwrap();
    }

    async fn message(&mut self) -> Vec<u8> {
        let lire = async {
            let n = self.0.read_u32().await.unwrap();
            let mut m = vec![0; n as usize];
            self.0.read_exact(&mut m).await.unwrap();
            m
        };
        timeout(LONG, lire).await.expect("un message")
    }

    async fn ferme(&mut self) {
        let n = timeout(LONG, self.0.read(&mut [0; 8])).await;
        assert_eq!(n.expect("la fermeture").unwrap_or(0), 0);
    }
}

/// Attend que `vrai` le soit.
async fn attendre(vrai: impl Fn() -> bool) {
    timeout(LONG, async {
        while !vrai() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("ce qui est attendu arrive");
}

#[tokio::test]
async fn bytes_go_both_ways_between_a_page_and_its_back_end() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "ecran": "complet" }));
    let mut page = e.relier(&c, "ecran").await.unwrap();
    assert_eq!(page.texte().await, json!({ "mode": "complet" }));
    page.rien().await;

    let prise = e.prise(&c);
    let garde = servir(&prise).unwrap();
    let mut fond = BackEnd::new(&prise, "tunnel-ecran.sock").await;
    page.ouvert(true).await;
    fond.envoyer(b"bonjour").await;
    fond.envoyer(b"").await;
    assert_eq!(page.message().await, b"bonjour");
    assert_eq!(page.message().await, b"");
    page.envoyer(*b"salut").await;
    assert_eq!(fond.message().await, b"salut");
    assert_eq!(page.texte().await, json!({ "lus": 1 }));

    // Le plus gros message passe, dans les deux sens.
    let gros = vec![7; binome_hublot::trames::LONGUEUR_MAX];
    page.lus(2).await;
    fond.envoyer(&gros).await;
    assert!(page.message().await == gros);
    page.envoyer(gros.clone()).await;
    assert!(fond.message().await == gros);
    assert_eq!(page.texte().await, json!({ "lus": 1 }));

    // Le back-end s'en va après un dernier mot, puis revient.
    page.lus(1).await;
    fond.envoyer(b"adieu").await;
    drop(fond);
    assert_eq!(page.message().await, b"adieu");
    page.ouvert(false).await;
    let mut fond = BackEnd::new(&prise, "tunnel-ecran.sock").await;
    page.ouvert(true).await;
    page.envoyer(*b"encore").await;
    assert_eq!(fond.message().await, b"encore");

    let p = e.passage(&c, "ecran", Cote::Page);
    assert_eq!((p.ouvert, p.relie, p.messages), (1, 2, 3));
    assert_eq!(p.octets, 11 + gros.len() as u64);
    let p = e.passage(&c, "ecran", Cote::BackEnd);
    assert_eq!((p.ouvert, p.relie, p.messages), (2, 2, 4));

    // Tout s'arrête avec la garde.
    assert_eq!(page.texte().await, json!({ "lus": 1 }));
    drop(garde);
    page.ouvert(false).await;
    fond.ferme().await;
    assert!(!prise.dossier.join("tunnel-ecran.sock").exists());
}

#[tokio::test]
async fn a_back_end_connects_once_at_a_time_and_from_any_user() {
    use std::os::unix::fs::PermissionsExt;
    let e = Essai::new().await;
    let c = e.carte(json!({ "a/b": "complet", "autre": "direct" }));
    let prise = e.prise(&c);
    let _garde = servir(&prise).unwrap();
    let socket = prise.dossier.join("tunnel-a-b.sock");
    let droits = std::fs::metadata(&socket).unwrap().permissions();
    assert_eq!(droits.mode() & 0o777, 0o666);
    let mut premier = BackEnd::new(&prise, "tunnel-a-b.sock").await;
    let mut page = e.page(&c, "a/b").await;
    page.ouvert(true).await;
    BackEnd::new(&prise, "tunnel-a-b.sock").await.ferme().await;
    premier.envoyer(b"toujours la").await;
    assert_eq!(page.message().await, b"toujours la");
    // Une socket déjà là : le lancement échoue, sans rien laisser.
    std::fs::remove_file(prise.dossier.join("tunnel-autre.sock")).unwrap();
    assert!(servir(&prise).is_err());
}

#[tokio::test]
async fn a_message_too_long_is_refused_before_it_is_read() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "ecran": "complet" }));
    let prise = e.prise(&c);
    let _garde = servir(&prise).unwrap();
    let mut fond = BackEnd::new(&prise, "tunnel-ecran.sock").await;
    let trop = binome_hublot::trames::LONGUEUR_MAX as u32 + 1;
    fond.0.write_all(&trop.to_be_bytes()).await.unwrap();
    fond.ferme().await;
    attendre(|| !e.room.cartes.erreurs(&c).is_empty()).await;
    let erreur = e.room.cartes.erreurs(&c).remove(0);
    assert_eq!(erreur.champ.as_deref(), Some("bus"));
    assert!(
        erreur
            .message
            .contains("« ecran » s'est fermé, son back-end a envoyé un message de 16777217 octets"),
        "{}",
        erreur.message
    );
    // Une connexion qui finit sans faute ne signale rien.
    drop(BackEnd::new(&prise, "tunnel-ecran.sock").await);
    attendre(|| e.passage(&c, "ecran", Cote::BackEnd).ouvert == 2).await;
    assert_eq!(e.room.cartes.erreurs(&c)[0].nombre, 1);

    // Une page ne peut pas plus.
    let mut page = e.page(&c, "ecran").await;
    let _ = page
        .0
        .send(Trame::Binary(vec![0; trop as usize].into()))
        .await;
    page.fermee().await;
}

#[tokio::test]
async fn only_a_declared_tunnel_opens() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "ecran": "complet" }));
    let statut = |r: Result<Page, _>| match r {
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => r.status().as_u16(),
        Err(e) => panic!("{e}"),
        Ok(_) => 101,
    };
    assert_eq!(statut(e.relier(&c, "son").await), 403);
    assert_eq!(statut(e.relier(&c, "").await), 403);
    assert_eq!(statut(e.relier("absente", "ecran").await), 404);
    let dit = &e.room.cartes.erreurs(&c)[0].message;
    assert_eq!(
        dit,
        "La carte n'a pas de tunnel « son » : ajoute-le à manifeste.tunnels."
    );
    let sans_jeton = format!(
        "ws://{}/api/projects/{}/cartes/{c}/tunnels?nom=ecran",
        e.hote, e.projet
    );
    let r = connect_async(sans_jeton).await.map(|(ws, _)| Page(ws));
    assert_eq!(statut(r), 401);
}

#[tokio::test]
async fn cards_that_share_a_name_are_linked_within_its_scope() {
    let e = Essai::new().await;
    let (sous, _) = e
        .room
        .edit(&Actor::system(), "sous", |doc| {
            ops::create_subcanvas(doc, "root", "Sous", 0.0, 0.0)
        })
        .unwrap();
    let noms = json!({ "projet/son": "complet", "canevas/son": "complet", "son": "complet" });
    let (a, b) = (e.carte(noms.clone()), e.carte(noms.clone()));
    let loin = e.carte_sur(&sous, noms);

    let mut pages = Vec::new();
    for nom in ["projet/son", "canevas/son", "son"] {
        for c in [&a, &b, &loin] {
            pages.push(e.page(c, nom).await);
        }
    }
    let [pa, pb, pl, ca, cb, cl, sa, sb, _] = &mut pages[..] else {
        panic!()
    };
    // Tout le projet.
    pa.ouvert(true).await;
    pb.ouvert(true).await;
    pl.ouvert(true).await;
    pa.envoyer(*b"projet").await;
    assert_eq!(pb.message().await, b"projet");
    assert_eq!(pl.message().await, b"projet");
    assert_eq!(pa.texte().await, json!({ "lus": 1 }), "pas d'écho");
    // Le même canevas.
    ca.ouvert(true).await;
    cb.ouvert(true).await;
    ca.envoyer(*b"canevas").await;
    assert_eq!(cb.message().await, b"canevas");
    cl.rien().await;
    // Chacune pour soi.
    sa.rien().await;
    sa.envoyer(*b"seule").await;
    sb.rien().await;

    // Deux onglets de la même carte ne se parlent pas ; son back-end leur parle
    // à tous les deux, et aux autres cartes.
    let mut double = e.page(&a, "projet/son").await;
    double.ouvert(true).await;
    let prise = e.prise(&a);
    let _garde = servir(&prise).unwrap();
    let mut fond = BackEnd::new(&prise, "tunnel-projet-son.sock").await;
    fond.envoyer(b"tous").await;
    for p in [&mut *pa, &mut *pb, &mut *pl, &mut double] {
        assert_eq!(p.message().await, b"tous");
    }
    double.envoyer(*b"d'un onglet").await;
    assert_eq!(pb.message().await, b"d'un onglet");
    assert_eq!(fond.message().await, b"d'un onglet");
    // Partie, elle laisse les autres reliés.
    drop(double);
    pa.rien().await;
}

/// Envoie des messages de 1 Mio numérotés jusqu'à ce qu'il faille attendre ;
/// rend combien sont partis.
async fn remplir(fond: &mut BackEnd, depuis: u8, au_plus: u8) -> u8 {
    for i in 0..au_plus {
        let m = vec![depuis + i; 1 << 20];
        if timeout(COURT, fond.envoyer(&m)).await.is_err() {
            return i;
        }
    }
    au_plus
}

#[tokio::test]
async fn a_slow_page_holds_the_sender_in_complete_mode() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "ecran": "complet" }));
    let prise = e.prise(&c);
    let _garde = servir(&prise).unwrap();
    let mut page = e.page(&c, "ecran").await;
    let mut fond = BackEnd::new(&prise, "tunnel-ecran.sock").await;
    page.ouvert(true).await;
    // La page reçoit tout ce qu'on lui envoie, mais ne dit pas l'avoir lu.
    let parties = remplir(&mut fond, 0, 40).await;
    assert!(
        (1..8).contains(&parties),
        "{parties} messages sans attendre"
    );
    assert_eq!(page.message().await[0], 0);
    page.rien().await;
    // Chaque message lu en laisse passer un, dans l'ordre.
    for i in 1..parties {
        page.lus(1).await;
        assert_eq!(page.message().await[0], i);
    }
    // Pendant qu'elle retient le back-end, elle peut encore lui parler.
    page.envoyer(*b"stop").await;
    assert_eq!(fond.message().await, b"stop");
}

#[tokio::test]
async fn a_slow_back_end_holds_the_page() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "ecran": "complet" }));
    let prise = e.prise(&c);
    let _garde = servir(&prise).unwrap();
    let mut page = e.page(&c, "ecran").await;
    let mut fond = BackEnd::new(&prise, "tunnel-ecran.sock").await;
    page.ouvert(true).await;
    for i in 0..10u8 {
        page.envoyer(vec![i; 1 << 20]).await;
    }
    let mut lus = 0;
    while let Ok(Some(Ok(Trame::Text(t)))) = timeout(COURT, page.0.next()).await {
        let v: Value = serde_json::from_str(&t).unwrap();
        lus += v["lus"].as_u64().unwrap();
    }
    assert!((1..5).contains(&lus), "{lus} messages acceptés");
    for i in 0..10u8 {
        assert_eq!(fond.message().await, vec![i; 1 << 20]);
    }
    while lus < 10 {
        lus += page.texte().await["lus"].as_u64().unwrap();
    }
    // Une page qui n'attend jamais est coupée.
    let mut coupee = false;
    for _ in 0..40 {
        let m = Trame::Binary(vec![0; 1 << 20].into());
        coupee |= timeout(LONG, page.0.send(m)).await.unwrap().is_err();
    }
    if !coupee {
        page.0.flush().await.ok();
        while let Ok(Some(Ok(Trame::Text(_)))) = timeout(LONG, page.0.next()).await {}
    }
    let mut seconde = e.page(&c, "ecran").await;
    seconde.ouvert(true).await;
}

#[tokio::test]
async fn a_late_page_only_gets_the_last_message_in_direct_mode() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "son": "direct" }));
    let prise = e.prise(&c);
    let _garde = servir(&prise).unwrap();
    let mut page = e.relier(&c, "son").await.unwrap();
    assert_eq!(page.texte().await, json!({ "mode": "direct" }));
    let mut fond = BackEnd::new(&prise, "tunnel-son.sock").await;
    page.ouvert(true).await;
    // Vingt fois ce qu'un tunnel complet retient : rien n'attend.
    assert_eq!(remplir(&mut fond, 0, 40).await, 40);
    attendre(|| e.passage(&c, "son", Cote::BackEnd).messages == 40).await;
    let (a, b) = (page.message().await[0], page.message().await[0]);
    assert!(a < b && b < 39, "{a} puis {b}");
    page.rien().await;
    page.lus(1).await;
    assert_eq!(page.message().await[0], 39);
    page.rien().await;
    page.lus(9).await;
    fond.envoyer(b"suite").await;
    assert_eq!(page.message().await, b"suite");
    // Dans l'autre sens aussi.
    for i in 0..40u8 {
        page.envoyer(vec![i; 1 << 20]).await;
    }
    attendre(|| e.passage(&c, "son", Cote::Page).messages == 40).await;
    let mut vus = vec![fond.message().await[0]];
    while *vus.last().unwrap() != 39 {
        vus.push(fond.message().await[0]);
    }
    assert!(vus.is_sorted() && vus.len() < 40, "{vus:?}");
}

#[tokio::test]
async fn a_card_loses_its_tunnel_with_its_manifest() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "a": "complet", "b": "complet" }));
    let prise = e.prise(&c);
    let _garde = servir(&prise).unwrap();
    let mut pages = [e.page(&c, "a").await, e.page(&c, "b").await];
    let mut fond = BackEnd::new(&prise, "tunnel-a.sock").await;
    pages[0].ouvert(true).await;
    e.manifeste(&c, json!({ "b": "complet" }));
    pages[0].fermee().await;
    fond.ferme().await;
    // Le back-end encore en marche n'y revient pas.
    BackEnd::new(&prise, "tunnel-a.sock").await.ferme().await;
    pages[1].rien().await;
    // Un autre mode : il faut se relier.
    e.manifeste(&c, json!({ "b": "direct" }));
    pages[1].fermee().await;
    assert_eq!(
        e.relier(&c, "b").await.unwrap().texte().await,
        json!({ "mode": "direct" })
    );

    // Une carte déplacée change de voisines, une carte supprimée n'en a plus.
    let noms = json!({ "canevas/x": "complet", "x": "complet" });
    let (d, voisine) = (e.carte(noms.clone()), e.carte(noms));
    let mut ici = e.page(&d, "canevas/x").await;
    let mut seule = e.page(&d, "x").await;
    let mut autre = e.page(&voisine, "canevas/x").await;
    ici.ouvert(true).await;
    autre.ouvert(true).await;
    let deplacer = |doc: &_| {
        let (sous, _) = ops::create_subcanvas(doc, "root", "Sous", 0.0, 0.0)?;
        cartes::ecrire_valeur(doc, &d, "canvas", Some(&json!(sous)))
    };
    e.room.edit(&Actor::system(), "déplacée", deplacer).unwrap();
    ici.fermee().await;
    autre.ouvert(false).await;
    seule.rien().await;
    e.room
        .edit(&Actor::system(), "supprimée", |doc| {
            ops::delete_element(doc, &d)
        })
        .unwrap();
    seule.fermee().await;

    // Le projet se ferme : plus rien ne s'ouvre.
    e.room.close("fini");
    autre.fermee().await;
    let c = e.room.read(|doc| cartes::lire(doc, &voisine)).unwrap();
    let qui = Qui::new(&c, c.manifeste.tunnel("x").unwrap(), Cote::Page);
    assert!(e.room.ouvrir_bout(qui).is_none());
}

#[tokio::test]
async fn small_messages_take_place_too() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "x": "complet" }));
    let c = e.room.read(|doc| cartes::lire(doc, &c)).unwrap();
    let qui = |cote| Qui::new(&c, c.manifeste.tunnel("x").unwrap(), cote);
    let (fond, _) = e.room.ouvrir_bout(qui(Cote::BackEnd)).unwrap();
    // Personne en face : rien n'attend.
    for _ in 0..5000 {
        assert!(fond.diffuser(Bytes::from_static(b"x")).await);
    }
    let (page, _boite) = e.room.ouvrir_bout(qui(Cote::Page)).unwrap();
    let mut n = 0;
    while timeout(COURT, fond.diffuser(Bytes::from_static(b"x")))
        .await
        .is_ok()
    {
        n += 1;
    }
    assert_eq!(n, PLACE / 1025);
    // Celui qui attend repart quand la page s'en va.
    let depart = async {
        tokio::time::sleep(COURT).await;
        drop(page);
    };
    let (envoi, ()) = tokio::join!(
        timeout(LONG, fond.diffuser(Bytes::from_static(b"x"))),
        depart
    );
    assert_eq!(envoi, Ok(true));
}

/// Un back-end écrit avec un des deux SDK : il renvoie chaque message à
/// l'envers, et se coupe quand on lui dit « coupe ».
async fn avec_le_sdk(programme: &str, fichier: &str, code: &str) {
    let e = Essai::new().await;
    let c = e.carte(json!({ "projet/echo": "complet" }));
    let prise = e.prise(&c);
    let garde = servir(&prise).unwrap();
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cartes/sdk");
    let essai = e.dossier.path().join(fichier);
    std::fs::write(&essai, code.replace("SDK", sdk.to_str().unwrap())).unwrap();
    let mut enfant = tokio::process::Command::new(programme)
        .arg(&essai)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("BINOME_PRISE", &prise.dossier)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut page = e.page(&c, "projet/echo").await;
    page.ouvert(true).await;
    assert_eq!(page.message().await, b"ouvert");
    page.envoyer(*b"").await;
    assert_eq!(page.texte().await, json!({ "lus": 1 }));
    assert_eq!(page.message().await, b"");
    page.lus(2).await;
    // Un gros message arrive en morceaux ; plusieurs petits, ensemble.
    let gros: Vec<u8> = (0..3_000_000u32).map(|i| i as u8).collect();
    page.envoyer(gros.clone()).await;
    assert_eq!(page.texte().await, json!({ "lus": 1 }));
    let retour: Vec<u8> = gros.iter().rev().copied().collect();
    assert!(page.message().await == retour);
    page.lus(1).await;
    for m in [&b"ab"[..], b"erreur", b"cd"] {
        page.envoyer(m).await;
    }
    let mut vus = Vec::new();
    while vus.len() < 2 {
        if let Trame::Binary(b) = page.trame().await {
            vus.push(b.to_vec());
        }
    }
    assert_eq!(vus, [b"ba", b"dc"], "une erreur ne coupe pas le tunnel");

    // Coupé par le moteur, il se relie tout seul.
    drop(garde);
    while page.trame().await != Trame::Text(r#"{"ouvert":false}"#.into()) {}
    let _garde = servir(&prise).unwrap();
    page.ouvert(true).await;
    assert_eq!(page.message().await, b"ouvert");
    // Fermé par lui, le programme finit.
    page.envoyer(*b"fin").await;
    let sortie = timeout(LONG, enfant.wait()).await.expect("il finit");
    assert!(sortie.unwrap().success());
    let mut dit = String::new();
    let mut lu = enfant.stdout.take().unwrap();
    lu.read_to_string(&mut dit).await.unwrap();
    assert_eq!(
        dit.lines().collect::<Vec<_>>(),
        ["pas encore ouvert", "coupé", "trop long", "fermé"]
    );
    let mut fautes = String::new();
    let mut lu = enfant.stderr.take().unwrap();
    lu.read_to_string(&mut fautes).await.unwrap();
    assert!(fautes.contains("exprès"), "{fautes}");
}

#[tokio::test]
async fn a_python_back_end_uses_its_tunnel() {
    let code = r#"
import sys, threading
sys.path.insert(0, "SDK")
from tunnel import tunnel

def dire(x):
    print(x, flush=True)

def recu(m):
    if m == b"erreur":
        raise RuntimeError("exprès")
    if m == b"fin":
        try:
            t.envoyer(bytes(16 * 1024 * 1024 + 1))
        except ValueError:
            dire("trop long")
        t.fermer()
        return dire("fermé")
    t.envoyer(m[::-1])

t = tunnel("projet/absent")
try:
    t.envoyer(b"x")
except ConnectionError:
    dire("pas encore ouvert")
t.fermer()
pret = threading.Event()
def ouverture():
    pret.wait()
    t.envoyer(b"ouvert")
t = tunnel("projet/echo", recu, ouverture, lambda: dire("coupé"))
pret.set()
"#;
    avec_le_sdk("python3", "essai.py", code).await;
}

#[tokio::test]
async fn a_javascript_back_end_uses_its_tunnel() {
    let code = r#"
import { tunnel } from "SDK/tunnel.mjs";
const absent = tunnel("projet/absent");
await absent.envoyer(new Uint8Array(1)).catch(() => console.log("pas encore ouvert"));
absent.fermer();
const t = tunnel("projet/echo");
t.surOuverture = () => t.envoyer(new TextEncoder().encode("ouvert"));
t.surFermeture = () => console.log("coupé");
t.surMessage = async (m) => {
  const texte = m.length < 10 ? new TextDecoder().decode(m) : "";
  if (texte === "fin") {
    await t.envoyer(new Uint8Array(16 * 1024 * 1024 + 1)).catch(() => console.log("trop long"));
    t.fermer();
    return console.log("fermé");
  }
  t.envoyer(m.reverse());
};
const f = t.surMessage;
t.surMessage = (m) => {
  if (new TextDecoder().decode(m.subarray(0, 6)) === "erreur") throw new Error("exprès");
  void f(m);
};
"#;
    avec_le_sdk("node", "essai.mjs", code).await;
}

/// La carte d'exemple (web/e2e/exemples/tunnel) : son back-end calcule une
/// courbe à la fréquence que demande sa page.
#[tokio::test]
async fn the_example_back_end_draws_what_its_page_asks() {
    let e = Essai::new().await;
    let c = e.carte(json!({ "mesures": "direct" }));
    let prise = e.prise(&c);
    let _garde = servir(&prise).unwrap();
    let ici = Path::new(env!("CARGO_MANIFEST_DIR"));
    let _fond = tokio::process::Command::new("python3")
        .arg(ici.join("../../web/e2e/exemples/tunnel/backend.py"))
        .env("PYTHONPATH", ici.join("src/cartes/sdk"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("BINOME_PRISE", &prise.dossier)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut page = e.page(&c, "mesures").await;
    page.ouvert(true).await;
    page.envoyer(7f64.to_le_bytes()).await;
    let suivre = async {
        loop {
            if let Trame::Binary(b) = page.trame().await {
                page.lus(1).await;
                assert_eq!(b.len(), 8 + 4 * 200);
                if b[..8] == 7f64.to_le_bytes() {
                    return b;
                }
            }
        }
    };
    let b = timeout(LONG, suivre).await.expect("la fréquence demandée");
    let (points, reste) = b[8..].as_chunks::<4>();
    assert!(reste.is_empty());
    let points: Vec<f32> = points.iter().map(|p| f32::from_le_bytes(*p)).collect();
    // Sept périodes par seconde, une seconde de points : quatorze passages par zéro.
    let zeros = points.windows(2).filter(|p| p[0] * p[1] < 0.0).count();
    assert!((13..=14).contains(&zeros), "{zeros}");
}
