use super::*;
use binome_store::Store;
use serde_json::{Value, json};
use std::io::{Cursor, Write};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn claude(id: &str, modifie: &str, texte: &str) -> Value {
    json!({ "uuid": id, "name": id, "created_at": "2025-01-01T00:00:00Z", "updated_at": modifie,
        "chat_messages": [{ "sender": "human", "text": texte }] })
}

fn zip(entrees: &[(&str, String)]) -> Vec<u8> {
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    for (nom, texte) in entrees {
        z.start_file(*nom, SimpleFileOptions::default()).unwrap();
        z.write_all(texte.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

struct Banc {
    _d: tempfile::TempDir,
    base: Historique,
}

impl Banc {
    fn new() -> Banc {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let id = store.create_project("p").unwrap().id;
        let base = store.historique_a_remplir(&id).unwrap();
        Banc { _d: d, base }
    }

    fn ranger_dans(&mut self, octets: &[u8], bornes: Bornes) -> Result<Bilan, String> {
        let mut f = tempfile::tempfile().unwrap();
        f.write_all(octets).unwrap();
        f.rewind().unwrap();
        ranger(&mut self.base, f, bornes)
    }

    fn ranger(&mut self, octets: &[u8]) -> Result<Bilan, String> {
        self.ranger_dans(octets, BORNES_ARCHIVE)
    }

    fn titres(&self) -> Vec<String> {
        let l = self.base.liste(None, 0, 100).unwrap();
        l.into_iter().map(|f| f.titre).collect()
    }
}

#[test]
fn only_the_conversations_of_an_archive_are_read() {
    for oui in [
        "conversations.json",
        "conversations-012.json",
        "export/conversations.json",
        "conversations/0a1b.json",
    ] {
        assert!(est_conversations(oui), "{oui}");
    }
    for non in [
        "shared_conversations.json",
        "conversations.html",
        "__MACOSX/._conversations.json",
        "conversations/.x.json",
        "user.json",
        "conversations/images/a.json",
    ] {
        assert!(!est_conversations(non), "{non}");
    }
}

#[test]
fn an_archive_in_parts_is_read_whole_and_counted() {
    let mut b = Banc::new();
    let jour = |n: u32| format!("2025-01-0{n}T00:00:00Z");
    let un = json!([claude("a", &jour(1), "x"), claude("b", &jour(2), " "), 3]);
    let deux = json!([claude("c", &jour(3), "y")]);
    let archive = zip(&[
        ("user.json", "pas du JSON".into()),
        ("conversations-000.json", un.to_string()),
        ("conversations-001.json", deux.to_string()),
    ]);
    let attendu = Bilan {
        neuves: 2,
        vides: 1,
        illisibles: 1,
        ..Default::default()
    };
    assert_eq!(b.ranger(&archive), Ok(attendu));
    assert_eq!(b.titres(), ["c", "a"]);
    // Le fichier seul, un peu plus tard.
    let suite = json!([claude("a", &jour(4), "z"), claude("c", &jour(3), "y")]);
    let attendu = Bilan {
        mises_a_jour: 1,
        connues: 1,
        ..Default::default()
    };
    assert_eq!(b.ranger(suite.to_string().as_bytes()), Ok(attendu));
    assert_eq!(b.titres(), ["a", "c"]);
}

#[test]
fn a_refused_file_leaves_nothing() {
    let mut b = Banc::new();
    let bonne = claude("a", "2025-01-01T00:00:00Z", "x").to_string();
    let coupe = zip(&[
        ("conversations-0.json", format!("[{bonne}]")),
        ("conversations-1.json", format!("[{bonne},")),
    ]);
    let refus = |b: &mut Banc, o: &[u8]| b.ranger(o).unwrap_err();
    assert!(refus(&mut b, &coupe).contains("abîmé"));
    assert!(refus(&mut b, b"PK rien").contains("décompresse-la"));
    let ailleurs = zip(&[("binome.json", "{}".into())]);
    for vide in [&ailleurs[..], b"[]", b"[3]"] {
        assert!(refus(&mut b, vide).contains("Aucune conversation"));
    }
    assert!(refus(&mut b, b"bonjour").contains("abîmé"));
    // Une bombe s'arrête, sans rien garder de ce qu'elle a déjà donné.
    let serre = Bornes {
        plancher: 1000,
        rapport: 1,
        ..BORNES_ARCHIVE
    };
    let gonfle = zip(&[(
        "conversations.json",
        format!("[{bonne}{}]", " ".repeat(100_000)),
    )]);
    let e = b.ranger_dans(&gonfle, serre).unwrap_err();
    assert!(e.contains("décompresser"), "{e}");
    assert_eq!(b.titres(), [""; 0]);
}

#[test]
fn a_very_big_history_fits_in_the_limits() {
    const GIO: u64 = 1 << 30;
    assert_eq!(
        (BORNES_ARCHIVE.fichier, BORNES_ARCHIVE.total),
        (3 * GIO, 3 * GIO)
    );
    assert_eq!(BORNES_ARCHIVE.entrees, 65_535);
}
