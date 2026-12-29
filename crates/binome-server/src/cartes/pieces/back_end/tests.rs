use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;

use binome_core::cartes::Manifest;
use binome_store::Store;
use serde_json::Value;
use tokio::process::Command;

use super::*;
use crate::AppState;

/// Une prise où écoute le moteur, et son projet.
struct Banc {
    _d: tempfile::TempDir,
    s: AppState,
    prise: Prise,
}

impl Banc {
    fn new() -> Self {
        let d = tempfile::tempdir().unwrap();
        let s = AppState::new(Store::open(d.path().join("projets")).unwrap(), "jeton");
        let projet = s.store().create_project("P").unwrap().id;
        let dossier = d.path().join("prise");
        std::fs::create_dir(&dossier).unwrap();
        let prise = Prise {
            room: s.room(&projet).unwrap(),
            carte: "c".into(),
            manifeste: Manifest::default(),
            dossier,
        };
        Self { _d: d, s, prise }
    }

    fn socket(&self) -> PathBuf {
        self.prise.dossier.join("documents.sock")
    }

    /// Envoie ces octets et lit toute la réponse : sa ligne, et la suite.
    async fn echanger(&self, demande: &[u8]) -> (Value, Vec<u8>) {
        let echange = async {
            let mut f = UnixStream::connect(self.socket()).await.unwrap();
            f.write_all(demande).await.unwrap();
            f.shutdown().await.unwrap();
            let mut tout = Vec::new();
            f.read_to_end(&mut tout).await.unwrap();
            tout
        };
        let mut tout = tokio::time::timeout(Duration::from_secs(10), echange)
            .await
            .expect("une réponse");
        let fin = tout.iter().position(|b| *b == b'\n').unwrap();
        let suite = tout.split_off(fin + 1);
        (serde_json::from_slice(&tout).unwrap(), suite)
    }
}

const BONJOUR: &str = "2cb4b1431b84ec15d35ed83bb927e27e8967d75f4bcd9cc4b25c8d879ae23e18";

#[tokio::test]
async fn a_back_end_deposits_and_reads_by_its_socket() {
    let b = Banc::new();
    let _garde = servir(&b.prise).unwrap();
    let mode = std::fs::metadata(b.socket()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o666);
    let demande =
        b"{\"op\":\"deposer\",\"nom\":\"x/a.csv\",\"type\":\"\",\"taille\":7}\nbonjour de trop";
    let (r, suite) = b.echanger(demande).await;
    let attendue = json!({ "document": BONJOUR, "nom": "a.csv", "type": "text/csv", "taille": 7 });
    assert_eq!((r, suite.len()), (attendue, 0));
    let lire = |d: &str| format!("{{\"op\":\"lire\",\"document\":\"{d}\"}}\n").into_bytes();
    let (r, suite) = b.echanger(&lire(BONJOUR)).await;
    assert_eq!(r, json!({ "document": BONJOUR, "taille": 7 }));
    assert_eq!(suite, b"bonjour");

    // Celui d'un autre projet n'existe pas ici.
    let autre = b.s.store().create_project("Q").unwrap().id;
    let q = Prise {
        room: b.s.room(&autre).unwrap(),
        carte: "c".into(),
        manifeste: Manifest::default(),
        dossier: b.prise.dossier.join("q"),
    };
    std::fs::create_dir(&q.dossier).unwrap();
    let _q = servir(&q).unwrap();
    let ailleurs = Banc {
        _d: tempfile::tempdir().unwrap(),
        s: b.s.clone(),
        prise: q,
    };
    let (r, suite) = ailleurs.echanger(&lire(BONJOUR)).await;
    assert!(
        r["erreur"]
            .as_str()
            .unwrap()
            .starts_with("Document introuvable")
    );
    assert!(suite.is_empty());
}

#[tokio::test]
async fn a_bad_request_is_answered() {
    let b = Banc::new();
    let _garde = servir(&b.prise).unwrap();
    let erreur = async |demande: &[u8]| {
        let (r, suite) = b.echanger(demande).await;
        assert!(suite.is_empty());
        r["erreur"].as_str().unwrap().to_string()
    };
    for faux in [
        &b"bonjour\n"[..],
        b"",
        b"{\"op\":\"effacer\"}\n",
        b"{\"op\":\"deposer\",\"nom\":\"sans taille\"}\n",
        b"{\"op\":\"deposer\",\"taille\":-1}\n",
    ] {
        let e = erreur(faux).await;
        assert!(e.starts_with("Demande illisible : "), "{e}");
    }
    assert_eq!(
        erreur(b"{\"op\":\"deposer\",\"taille\":9}\ncourt").await,
        "Dépôt interrompu : il manque des octets."
    );
    // Refusé d'avance, alors que plus d'octets qu'une socket n'en garde
    // arrivent : le refus se lit quand même.
    let trop = format!("{{\"op\":\"deposer\",\"taille\":{}}}\n", u64::MAX);
    let mut demande = trop.into_bytes();
    demande.resize(demande.len() + 3_000_000, 7);
    assert_eq!(
        erreur(&demande).await,
        "Document trop gros : 512,0 Mio au plus."
    );
}

/// Un échange fini rend sa place.
#[tokio::test]
async fn finished_exchanges_leave_their_place() {
    let b = Banc::new();
    let _garde = servir(&b.prise).unwrap();
    for _ in 0..=ECHANGES {
        let (r, _) = b.echanger(b"{\"op\":\"deposer\",\"taille\":0}\n").await;
        assert_eq!(r["taille"], 0);
    }
}

/// Un document vide est reçu dès sa ligne : ce qu'il écrit encore, même rien, ne
/// doit pas tomber sur une connexion coupée.
#[tokio::test]
async fn the_answer_waits_for_the_end_of_the_writer() {
    let b = Banc::new();
    let _garde = servir(&b.prise).unwrap();
    let f = UnixStream::connect(b.socket()).await.unwrap();
    let mut f = BufReader::new(f);
    f.write_all(b"{\"op\":\"deposer\",\"taille\":0}\n")
        .await
        .unwrap();
    let mut r = String::new();
    // Tout est dit : la lecture finit sans attendre qu'il ferme.
    f.read_to_string(&mut r).await.unwrap();
    assert!(r.contains("\"taille\":0"), "{r}");
    f.write_all(b"en retard").await.unwrap();
    f.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_line_that_never_ends_is_cut() {
    let b = Banc::new();
    let _garde = servir(&b.prise).unwrap();
    let mut f = UnixStream::connect(b.socket()).await.unwrap();
    f.write_all(&vec![b' '; MAX_LIGNE as usize]).await.unwrap();
    let mut r = String::new();
    f.read_to_string(&mut r).await.unwrap();
    assert!(r.contains("Demande illisible"), "{r}");
}

#[tokio::test]
async fn releasing_the_guard_cuts_everything() {
    let b = Banc::new();
    let garde = servir(&b.prise).unwrap();
    let mut f = UnixStream::connect(b.socket()).await.unwrap();
    f.write_all(b"{\"op\":\"deposer\",\"taille\":9}\nabc")
        .await
        .unwrap();
    // L'échange a commencé.
    let pieces = b.prise.room.rangement();
    let commence = async {
        while pieces.poids() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), commence)
        .await
        .expect("le dépôt commence");
    drop(garde);
    assert!(!b.socket().exists());
    let mut reste = Vec::new();
    let _ = f.read_to_end(&mut reste).await;
    assert!(reste.is_empty());
    assert_eq!(pieces.poids(), 0, "le dépôt en plan est effacé");
    // Le lancement suivant prend la même place.
    let _garde = servir(&b.prise).unwrap();
}

#[tokio::test]
async fn sixteen_exchanges_at_a_time_and_the_others_wait() {
    let b = Banc::new();
    let _garde = servir(&b.prise).unwrap();
    let mut muets = Vec::new();
    for _ in 0..ECHANGES {
        muets.push(UnixStream::connect(b.socket()).await.unwrap());
    }
    let demande = b"{\"op\":\"lire\",\"document\":\"x\"}\n";
    let attend = b.echanger(demande);
    let mut attend = std::pin::pin!(attend);
    let tot = tokio::time::timeout(Duration::from_millis(300), &mut attend).await;
    assert!(tot.is_err(), "servi trop tôt");
    muets.pop();
    let (r, _) = attend.await;
    assert!(r["erreur"].is_string());
}

/// Lance un programme qui importe la bibliothèque donnée aux cartes.
async fn lancer(programme: &str, args: &[&str], b: &Banc, code: &str) {
    let sdk = concat!(env!("CARGO_MANIFEST_DIR"), "/src/cartes/sdk");
    let sortie = Command::new(programme)
        .kill_on_drop(true)
        .args(args)
        .arg(code)
        .env("SDK", sdk)
        .env("BINOME_CARTE", &b.prise.dossier)
        .env("PYTHONPATH", sdk)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .current_dir(&b.prise.dossier)
        .stdin(Stdio::null())
        .output();
    let sortie = tokio::time::timeout(Duration::from_secs(60), sortie)
        .await
        .expect("le programme finit")
        .unwrap();
    let erreurs = String::from_utf8_lossy(&sortie.stderr);
    assert!(sortie.status.success(), "{erreurs}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_python_library_does_the_same() {
    let b = Banc::new();
    let _garde = servir(&b.prise).unwrap();
    let code = r#"
import os
import binome_documents as d
r = d.deposer("héhé", nom="a.txt")
assert r["nom"] == "a.txt" and r["type"] == "text/plain" and r["taille"] == 6, r
assert d.lire(r) == "héhé".encode()
gros = os.urandom(3_000_000)
r = d.deposer(gros, nom="a.bin", type="application/x-essai")
assert r["type"] == "application/x-essai" and d.lire(r["document"]) == gros
assert d.lire(d.deposer(b"")) == b""
d.lire_dans(r, "copie.csv")
f = d.deposer_fichier("copie.csv")
assert (f["document"], f["nom"], f["type"]) == (r["document"], "copie.csv", "text/csv"), f
for faire in (lambda: d.lire("a" * 64), lambda: d.lire("../x")):
    try:
        faire()
    except d.ErreurDocument as e:
        assert "introuvable" in str(e), e
    else:
        raise AssertionError("lu")
"#;
    lancer("python3", &["-c"], &b, code).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_javascript_library_does_the_same() {
    let b = Banc::new();
    let _garde = servir(&b.prise).unwrap();
    let code = r#"
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
const d = await import(process.env.SDK + "/documents.mjs");
let r = await d.deposer("héhé", { nom: "a.txt" });
assert.deepEqual([r.nom, r.type, r.taille], ["a.txt", "text/plain", 6]);
assert.equal((await d.lire(r)).toString(), "héhé");
const gros = randomBytes(3_000_000);
r = await d.deposer(gros, { nom: "a.bin", type: "application/x-essai" });
assert.equal(r.type, "application/x-essai");
assert.ok((await d.lire(r.document)).equals(gros));
const milieu = new Uint8Array(gros.buffer, gros.byteOffset + 2, 5);
assert.ok((await d.lire(await d.deposer(milieu))).equals(gros.subarray(2, 7)));
assert.equal((await d.lire(await d.deposer(new ArrayBuffer(0)))).length, 0);
await d.lireDans(r, "copie.csv");
assert.ok(readFileSync("copie.csv").equals(gros));
const f = await d.deposerFichier("copie.csv");
assert.deepEqual([f.document, f.nom, f.type], [r.document, "copie.csv", "text/csv"]);
await assert.rejects(d.lire("a".repeat(64)), /introuvable/);
await assert.rejects(d.lireDans("../x", "rien"), /introuvable/);
"#;
    lancer("node", &["--input-type=module", "-e"], &b, code).await;
}
