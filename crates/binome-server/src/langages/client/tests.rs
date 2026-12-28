use std::sync::Arc;

use tokio::io::{BufReader, DuplexStream, ReadHalf, WriteHalf};

use super::*;

/// Le côté serveur d'une conversation.
struct Serveur {
    lire: BufReader<ReadHalf<DuplexStream>>,
    ecrire: WriteHalf<DuplexStream>,
}

impl Serveur {
    async fn recu(&mut self) -> Value {
        let m = tokio::time::timeout(Duration::from_secs(5), trame::lire(&mut self.lire)).await;
        m.expect("rien n'est venu").expect("le client est parti")
    }

    async fn methode(&mut self, voulue: &str) -> Value {
        let m = self.recu().await;
        assert_eq!(m["method"], voulue, "{m}");
        m["params"].clone()
    }

    async fn dire(&mut self, m: Value) {
        self.ecrire.write_all(&trame::ecrire(&m)).await.unwrap();
    }

    async fn publier(&mut self, uri: &str, version: Value, mots: &[&str]) {
        let tous: Vec<Value> = mots.iter().map(|m| remarque(3, m)).collect();
        let p = json!({ "uri": uri, "version": version, "diagnostics": tous });
        self.dire(notification("textDocument/publishDiagnostics", p))
            .await;
    }

    async fn accueillir(&mut self) {
        self.methode("initialize").await;
        self.dire(json!({ "id": 1, "result": {} })).await;
        self.methode("initialized").await;
    }
}

fn remarque(ligne: u64, mot: &str) -> Value {
    let place = |c: u64| json!({ "line": ligne, "character": c });
    json!({ "range": { "start": place(0), "end": place(4) }, "message": mot })
}

fn brancher(r: Reglage) -> (Arc<Client>, Serveur) {
    let (ici, la) = tokio::io::duplex(1 << 16);
    let (client, a_dire) = Client::nouveau(Path::new("/pro jet"), &r);
    let client = Arc::new(client);
    let (lire, ecrire) = tokio::io::split(ici);
    let c = Arc::clone(&client);
    tokio::spawn(async move { c.parler(BufReader::new(lire), ecrire, a_dire).await });
    let (lire, ecrire) = tokio::io::split(la);
    let lire = BufReader::new(lire);
    (client, Serveur { lire, ecrire })
}

type Rendu = Option<(Vec<Constat>, bool)>;

fn demander(c: &Arc<Client>, chemin: &str, texte: &str, ms: u64) -> tokio::task::JoinHandle<Rendu> {
    let (c, chemin, texte) = (Arc::clone(c), PathBuf::from(chemin), texte.to_string());
    let attente = Duration::from_millis(ms);
    tokio::spawn(async move { c.constats(&chemin, "python", &texte, attente).await })
}

fn mots(r: Rendu) -> (Vec<String>, bool) {
    let (l, complet) = r.expect("le serveur est parti");
    (l.into_iter().map(|c| c.texte).collect(), complet)
}

#[tokio::test]
async fn a_file_is_shown_once_and_its_remarks_come_back() {
    let (c, mut s) = brancher(Reglage::default());
    let vue = demander(&c, "/pro jet/é.py", "a", 5000);
    let bonjour = s.methode("initialize").await;
    assert_eq!(bonjour["rootUri"], "file:///pro%20jet");
    s.dire(json!({ "id": 1, "result": {} })).await;
    s.methode("initialized").await;
    let doc = s.methode("textDocument/didOpen").await["textDocument"].clone();
    assert_eq!(doc["uri"], "file:///pro%20jet/%C3%A9.py");
    assert_eq!(doc["languageId"], "python");
    assert_eq!((&doc["text"], &doc["version"]), (&json!("a"), &json!(1)));
    // Une question du serveur a sa réponse ; un autre fichier ne compte pas.
    let q =
        json!({ "id": 7, "method": "workspace/configuration", "params": { "items": [{}, {}] } });
    s.dire(q).await;
    assert_eq!(s.recu().await["result"], json!([null, null]));
    s.dire(json!({ "id": 8, "method": "client/registerCapability" }))
        .await;
    assert_eq!(s.recu().await["result"], Value::Null);
    s.publier("file:///pro jet/%c3%a9.py", Value::Null, &["mal"])
        .await;
    s.publier("file:///pro%20jet/b.py", json!(1), &["ailleurs"])
        .await;
    assert_eq!(mots(vue.await.unwrap()), (vec!["mal".into()], true));
    // Le même texte ne se redonne pas : la réponse est déjà là.
    let encore = demander(&c, "/pro jet/é.py", "a", 60_000);
    let encore = tokio::time::timeout(Duration::from_secs(10), encore).await;
    let encore = encore.expect("il attend encore ce qu'il sait").unwrap();
    assert_eq!(mots(encore), (vec!["mal".into()], true));

    // Changé : ce qui vaut pour l'ancienne version est écarté.
    let vue = demander(&c, "/pro jet/é.py", "b", 5000);
    let p = s.methode("textDocument/didChange").await;
    assert_eq!(p["textDocument"]["version"], 2);
    assert_eq!(p["contentChanges"], json!([{ "text": "b" }]));
    s.publier("file:///pro%20jet/%C3%A9.py", json!(2), &[])
        .await;
    s.publier("file:///pro%20jet/%C3%A9.py", json!(1), &["vieux"])
        .await;
    assert_eq!(mots(vue.await.unwrap()), (vec![], true));

    // Un autre fichier prend sa place.
    let vue = demander(&c, "/pro jet/b.py", "c", 200);
    let ferme = s.methode("textDocument/didClose").await;
    assert_eq!(ferme["textDocument"]["uri"], "file:///pro%20jet/%C3%A9.py");
    assert_eq!(
        s.methode("textDocument/didOpen").await["textDocument"]["version"],
        3
    );
    // Rien reçu à temps : l'analyse continue.
    assert_eq!(mots(vue.await.unwrap()), (vec![], false));
}

#[tokio::test]
async fn remarks_that_come_in_two_times_are_all_read() {
    let (c, mut s) = brancher(Reglage::default());
    let vue = demander(&c, "/p/a.py", "a", 5000);
    s.accueillir().await;
    s.methode("textDocument/didOpen").await;
    s.publier("file:///p/a.py", json!(1), &["un"]).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    s.publier("file:///p/a.py", json!(1), &["un", "deux"]).await;
    let attendus = vec!["un".to_string(), "deux".to_string()];
    assert_eq!(mots(vue.await.unwrap()), (attendus, true));
}

#[tokio::test]
async fn a_server_that_reads_the_whole_project_first_is_waited_for() {
    let (c, mut s) = brancher(Reglage {
        options: json!({ "a": 1 }),
        dit_son_repos: true,
    });
    let vue = demander(&c, "/p/a.rs", "a", 900);
    assert_eq!(
        s.methode("initialize").await["initializationOptions"],
        json!({ "a": 1 })
    );
    s.dire(json!({ "id": 1, "result": {} })).await;
    s.methode("initialized").await;
    s.methode("textDocument/didOpen").await;
    s.publier("file:///p/a.rs", json!(1), &["trop tôt"]).await;
    assert_eq!(mots(vue.await.unwrap()), (vec!["trop tôt".into()], false));
    let statut = |q: bool| notification("experimental/serverStatus", json!({ "quiescent": q }));
    s.dire(statut(true)).await;
    let vue = demander(&c, "/p/a.rs", "a", 5000).await.unwrap();
    assert!(mots(vue).1);
    // Au repos, son silence dit qu'il n'a rien trouvé.
    let vue = demander(&c, "/p/a.rs", "b", 5000);
    s.methode("textDocument/didChange").await;
    assert_eq!(mots(vue.await.unwrap()), (vec![], true));
    // De nouveau occupé.
    s.dire(statut(false)).await;
    let vue = demander(&c, "/p/a.rs", "c", 900);
    s.methode("textDocument/didChange").await;
    assert!(!mots(vue.await.unwrap()).1);
}

#[tokio::test]
async fn a_server_that_is_slow_or_gone_is_told_apart() {
    let (c, mut s) = brancher(Reglage::default());
    let vue = demander(&c, "/p/a.py", "a", 100).await.unwrap();
    assert_eq!(mots(vue), (vec![], false));
    s.accueillir_apres(&c).await;
    drop(s);
    let vue = demander(&c, "/p/a.py", "z", 5000);
    assert!(vue.await.unwrap().is_none());
}

impl Serveur {
    /// Accueille un client qui redemande.
    async fn accueillir_apres(&mut self, c: &Arc<Client>) {
        let vue = demander(c, "/p/a.py", "a", 300);
        self.accueillir().await;
        self.methode("textDocument/didOpen").await;
        assert_eq!(mots(vue.await.unwrap()), (vec![], false));
    }
}

#[tokio::test]
async fn a_server_that_does_not_speak_the_protocol_is_left() {
    let (c, mut s) = brancher(Reglage::default());
    let vue = demander(&c, "/p/a.py", "a", 60_000);
    s.accueillir().await;
    // Du JSON, mais pas un message.
    s.dire(Value::Null).await;
    let vue = tokio::time::timeout(Duration::from_secs(10), vue).await;
    assert!(vue.expect("il attend encore").unwrap().is_none());
}

#[test]
fn a_remark_keeps_what_matters_within_reason() {
    let mut d = remarque(4, &"é".repeat(1500));
    d["severity"] = json!(2);
    d["code"] = json!("E1");
    d["source"] = json!("Pyright");
    let c = constat(&d).unwrap();
    assert_eq!(
        (c.ligne, c.colonne, c.fin_ligne, c.fin_colonne),
        (5, 1, 5, 5)
    );
    assert_eq!(c.texte.chars().count(), 1001);
    assert_eq!(
        (c.gravite, &*c.source),
        (Gravite::Avertissement, "Pyright E1")
    );
    d["code"] = json!(7);
    d["source"] = Value::Null;
    assert_eq!(constat(&d).unwrap().source, "7");
    let noms: Vec<_> = [None, Some(1), Some(2), Some(3), Some(4)]
        .map(|n| Gravite::de(n).nom())
        .to_vec();
    assert_eq!(
        noms,
        ["erreur", "erreur", "avertissement", "info", "indice"]
    );
    assert_eq!(constat(&json!({ "message": "sans place" })), None);
    // Les premières du fichier d'abord.
    let tous: Vec<Value> = (0..300).rev().map(|n| remarque(n, "x")).collect();
    let l = constats(&json!({ "diagnostics": tous }));
    assert_eq!((l.len(), l[0].ligne, l[199].ligne), (200, 1, 200));
}

#[test]
fn a_path_is_the_same_however_it_is_written() {
    assert_eq!(uri(Path::new("/a b/é-1.rs")), "file:///a%20b/%C3%A9-1.rs");
    for u in ["file:///a:é", "file:///a%3A%c3%A9", "/a:é"] {
        assert_eq!(chemin_de(u), "/a:é".as_bytes(), "{u}");
    }
    assert_eq!(chemin_de("file:///100%/%zz/%C"), b"/100%/%zz/%C");
}
