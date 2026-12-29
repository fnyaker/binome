//! Les connaissances du projet (docs/connaissances.md), de bout en bout : ce
//! qui s'indexe, ce que chacun retrouve et ne retrouve pas, la mémoire. Le
//! modèle de sens est un faux : deux textes sont proches s'ils parlent d'un
//! même sujet connu.

use std::io::Write as _;
use std::os::unix::fs::symlink;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use binome_connaissances::sens::{DIMENSIONS, Sens, Vecteur};
use binome_core::loro::LoroDoc;
use binome_core::schema::ROOT_CANVAS;
use binome_core::{cartes, ops};
use binome_voix::transcription::FakeTranscriber;
use binome_voix::{Voice, catalogue, gestionnaire::Manager};

use super::fichiers::json_de;
use super::*;

const SECRET: &str = "sk-connaissances-0123456789";

/// Une date qu'aucun test ne dépasse.
const PATIENCE: Duration = Duration::from_secs(20);

impl Env {
    async fn conn(&self, methode: &str, reste: &str, corps: Option<Value>) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/connaissances/{reste}",
            self.host, self.project
        );
        let mut r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN);
        if let Some(corps) = corps {
            r = r.json(&corps);
        }
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    pub(super) async fn conn_json(
        &self,
        methode: &str,
        reste: &str,
        corps: Option<Value>,
    ) -> Value {
        let (statut, texte) = self.conn(methode, reste, corps).await;
        assert_eq!(statut, 200, "{methode} {reste} : {texte}");
        json_de(&texte)
    }

    /// Ce que l'humain trouve.
    async fn trouver(&self, q: &str) -> Vec<Value> {
        let v = self
            .conn_json("GET", &format!("chercher?q={q}"), None)
            .await;
        v["resultats"].as_array().unwrap().clone()
    }

    pub(super) async fn refs(&self, q: &str) -> Vec<String> {
        let trouves = self.trouver(q).await;
        let refs = trouves.iter().map(|r| r["ref"].as_str().unwrap().into());
        refs.collect()
    }

    /// Attend que l'état soit comme il faut.
    pub(super) async fn etat_quand(&self, quoi: &str, ok: impl Fn(&Value) -> bool) -> Value {
        self.etat_avant(PATIENCE, quoi, ok).await
    }

    async fn etat_avant(
        &self,
        patience: Duration,
        quoi: &str,
        ok: impl Fn(&Value) -> bool,
    ) -> Value {
        let fin = tokio::time::Instant::now() + patience;
        loop {
            let v = self.conn_json("GET", "etat", None).await;
            if ok(&v) {
                return v;
            }
            assert!(tokio::time::Instant::now() < fin, "{quoi} : {v}");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// Attend que l'humain trouve quelque chose dont la référence commence par
    /// `debut`.
    pub(super) async fn attendre_ref(&self, q: &str, debut: &str) -> Value {
        self.attendre_ref_avant(PATIENCE, q, debut).await
    }

    async fn attendre_ref_avant(&self, patience: Duration, q: &str, debut: &str) -> Value {
        let fin = tokio::time::Instant::now() + patience;
        loop {
            let v = self.trouver(q).await;
            let r = v
                .iter()
                .find(|r| r["ref"].as_str().unwrap().starts_with(debut));
            if let Some(r) = r {
                return r.clone();
            }
            assert!(
                tokio::time::Instant::now() < fin,
                "{q} ne trouve pas {debut} : {v:?}"
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// Attend que plus rien ne réponde à `q`.
    pub(super) async fn attendre_rien(&self, q: &str) {
        let fin = tokio::time::Instant::now() + PATIENCE;
        loop {
            let v = self.refs(q).await;
            if v.is_empty() {
                return;
            }
            assert!(
                tokio::time::Instant::now() < fin,
                "{q} trouve encore : {v:?}"
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    fn dossier_index(&self) -> PathBuf {
        let projet = self.data.path().join(&self.project);
        projet.join("connaissances")
    }

    /// Tout ce que l'index a écrit sur le disque.
    pub(super) fn octets_index(&self) -> String {
        let mut out = String::new();
        for f in std::fs::read_dir(self.dossier_index()).unwrap() {
            let octets = std::fs::read(f.unwrap().path()).unwrap();
            out += &String::from_utf8_lossy(&octets);
        }
        out
    }

    pub(super) async fn reglages_du_projet(&self, champs: Value) {
        let mut corps = json!({ "agents": two_agents() });
        for (k, v) in champs.as_object().unwrap() {
            corps[k] = v.clone();
        }
        let r = self.put_project(corps).await;
        assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
    }

    /// Tout ce qui est écrit est rangé : ce qui suit arrive un par un.
    pub(super) async fn repos(&self) -> Value {
        self.etat_quand("tout est rangé", |v| v["reste"] == 0).await
    }

    /// L'humain change le document du projet.
    fn modifier_le_document(&self, f: impl FnOnce(&LoroDoc)) {
        let humain = binome_core::Actor {
            id: "h".into(),
            name: "Maître".into(),
            kind: binome_core::ActorKind::Human,
        };
        let salle = self.state.room(&self.project).unwrap();
        salle
            .edit(&humain, "essai", |d| {
                f(d);
                Ok::<_, binome_core::CoreError>(())
            })
            .unwrap();
    }

    async fn retenir(&self, titre: &str, texte: &str) -> String {
        let corps = json!({ "titre": titre, "texte": texte, "nom": "Alice" });
        let v = self.conn_json("PUT", "memoire", Some(corps)).await;
        v["id"].as_str().unwrap().into()
    }
}

/// Un PDF d'une page par texte.
fn pdf(pages: &[&str]) -> Vec<u8> {
    let enfants: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + 2 * i))
        .collect();
    let mut objets = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            enfants.join(" "),
            pages.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    ];
    for (i, texte) in pages.iter().enumerate() {
        objets.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
            5 + 2 * i
        ));
        let flux = format!("BT /F1 12 Tf 72 720 Td ({texte}) Tj ET");
        objets.push(format!(
            "<< /Length {} >>\nstream\n{flux}\nendstream",
            flux.len()
        ));
    }
    let (mut out, mut places) = (String::from("%PDF-1.4\n"), Vec::new());
    for (i, o) in objets.iter().enumerate() {
        places.push(out.len());
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let (table, n) = (out.len(), objets.len() + 1);
    out += &format!("xref\n0 {n}\n0000000000 65535 f \n");
    for p in places {
        out += &format!("{p:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n");
    out.into_bytes()
}

// --- Ce qui se retrouve ------------------------------------------------------

#[tokio::test]
async fn everything_in_the_project_is_found_with_its_source() {
    let e = env(two_agents()).await;
    e.ecrire_fichier(
        "src/conteneur.rs",
        "use std::fs;\n\nfn retirerConteneur() {\n    tuer();\n}\n",
    );
    let note = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "Le budget des vacances", "x": 0, "y": 0 }),
        )
        .await,
    );
    let mut c = e.join("Maître").await;
    c.say("La girafe mange des feuilles").await;
    let souvenir = e
        .retenir("Couleurs", "Le violet reste la couleur du projet")
        .await;

    let f = e.attendre_ref("retirer conteneur", "src/").await;
    assert_eq!(f["type"], "fichier");
    assert_eq!(f["chemin"], "src/conteneur.rs");
    assert_eq!(f["page"], Value::Null);
    let l: Vec<u64> = serde_json::from_value(f["lignes"].clone()).unwrap();
    assert!(l[0] <= 3 && l[1] >= 3, "{f}");
    assert_eq!(f["par"], json!(["mots"]));

    let r = e.attendre_ref("vacances", "carte:").await;
    assert_eq!(r["ref"], format!("carte:{note}"));
    assert_eq!((&r["type"], &r["cible"]), (&json!("carte"), &json!(note)));
    assert!(r["canevas"].is_string(), "{r}");
    let extrait: Vec<u16> = r["extrait"].as_str().unwrap().encode_utf16().collect();
    let m: Vec<(usize, usize)> = serde_json::from_value(r["marques"].clone()).unwrap();
    assert_eq!(
        String::from_utf16(&extrait[m[0].0..m[0].1]).unwrap(),
        "vacances"
    );

    let r = e.attendre_ref("girafe", "message:").await;
    assert_eq!(
        (&r["type"], &r["auteur"]),
        (&json!("message"), &json!("Maître"))
    );
    assert!(r["quand"].is_string());

    let r = e.attendre_ref("violet", "memoire:").await;
    assert_eq!(r["ref"], format!("memoire:{souvenir}"));
    assert_eq!(
        (&r["titre"], &r["auteur"]),
        (&json!("Couleurs"), &json!("Alice"))
    );

    // Un type choisi écarte les autres ; le nombre de résultats se borne.
    let compte = |v: Value| v["resultats"].as_array().unwrap().len();
    e.ecrire_fichier("violet.md", "violet");
    e.attendre_ref("violet", "violet.md").await;
    for (q, n) in [
        ("q=violet", 2),
        ("q=violet&types=memoire", 1),
        ("q=violet&types=memoire,fichier", 2),
        ("q=violet&types=document", 0),
        ("q=violet&limite=1", 1),
        ("q=violet&limite=0", 1),
        ("q=%20", 0),
    ] {
        let v = e.conn_json("GET", &format!("chercher?{q}"), None).await;
        assert_eq!(compte(v), n, "{q}");
    }
    let (s, texte) = e.conn("GET", "chercher?q=a&types=images", None).await;
    assert_eq!(s, 400);
    assert!(
        texte.contains("Type inconnu : « images »") && texte.contains("memoire"),
        "{texte}"
    );
}

#[tokio::test]
async fn the_index_follows_the_files() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.md", "# Titre\n\nune baleine");
    e.attendre_ref("baleine", "a.md").await;
    e.ecrire_fichier("a.md", "# Titre\n\nun dauphin");
    e.attendre_ref("dauphin", "a.md").await;
    assert!(e.refs("baleine").await.is_empty());
    // Un dossier entier arrive, change de nom, s'en va.
    e.ecrire_fichier("d/e/b.md", "un cachalot");
    e.attendre_ref("cachalot", "d/e/b.md").await;
    std::fs::rename(e.travail().join("d"), e.travail().join("f")).unwrap();
    e.attendre_ref("cachalot", "f/e/b.md").await;
    std::fs::remove_dir_all(e.travail().join("f")).unwrap();
    e.attendre_rien("cachalot").await;
    // Une carte effacée aussi.
    let texte = json!({ "texte": "une méduse", "x": 0, "y": 0 });
    let id = second_word(&e.ok("a1", "ajouter_note", texte).await);
    e.attendre_ref("meduse", "carte:").await;
    e.modifier_le_document(|d| d.get_map("elements").delete(&id).unwrap());
    e.attendre_rien("meduse").await;
}

#[tokio::test]
async fn the_index_follows_each_change_of_a_quiet_project() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("d/e/a.md", "un cachalot");
    let id = e.retenir("Lieu", "au Portugal").await;
    e.attendre_ref("portugal", "memoire:").await;
    e.attendre_ref("cachalot", "d/e/a.md").await;
    e.repos().await;
    // Un message.
    let mut c = e.join("Maître").await;
    c.say("La girafe mange des feuilles").await;
    e.attendre_ref("girafe", "message:").await;
    // Une note corrigée.
    let note = json!({ "id": id, "titre": "Lieu", "texte": "en Finlande", "nom": "Alice" });
    e.conn_json("PUT", "memoire", Some(note)).await;
    e.attendre_ref("finlande", "memoire:").await;
    assert!(e.refs("portugal").await.is_empty());
    // Un dossier sorti d'un coup du projet : le disque ne nomme que lui.
    std::fs::rename(e.travail().join("d"), e.data.path().join("ailleurs")).unwrap();
    e.attendre_rien("cachalot").await;
}

fn message(id: &str, texte: &str) -> binome_core::protocol::ChatMessage {
    binome_core::protocol::ChatMessage {
        id: id.into(),
        channel: "fil".into(),
        author_id: "h".into(),
        author_name: "Maître".into(),
        author_kind: binome_core::ActorKind::Human,
        text: texte.into(),
        thought: String::new(),
        at: "2026-01-01T00:00:00Z".into(),
        status: binome_core::protocol::MessageStatus::Done,
        activities: vec![],
        context: vec![],
        images: vec![],
        dictee: None,
        thread: None,
    }
}

#[tokio::test]
async fn an_old_project_is_searched_back_to_its_first_message() {
    let mut projet = String::new();
    let mut e = env_with(vec![], |store| {
        projet = store.create_project("Ancien").unwrap().id;
        let journal = store.journal(&projet).unwrap();
        for i in 0..205 {
            let texte = if i == 0 { "un narval" } else { "rien" };
            journal
                .add_message(&message(&format!("m{i}"), texte))
                .unwrap();
        }
    })
    .await;
    e.project = projet;
    e.attendre_ref("narval", "message:m0").await;
}

/// Sur une machine lente, une longue rafale arrive entre deux lectures.
#[tokio::test]
async fn a_long_burst_of_messages_is_found_from_its_start() {
    let e = env(vec![]).await;
    let mut c = e.join("Maître").await;
    c.say("un morse").await;
    e.attendre_ref("morse", "message:").await;
    let journal = e.state.store().journal(&e.project).unwrap();
    for i in 0..1000 {
        let texte = if i == 0 { "un narval" } else { "rien" };
        journal
            .add_message(&message(&format!("m{i}"), texte))
            .unwrap();
    }
    c.say("une otarie").await;
    // Mille textes à ranger un par un : long sur un disque chargé.
    let patience = Duration::from_secs(90);
    e.attendre_ref_avant(patience, "otarie", "message:").await;
    e.attendre_ref("narval", "message:m0").await;
}

#[tokio::test]
async fn a_workbook_is_found_by_its_cells() {
    let e = env(two_agents()).await;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (nom, texte) in [
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        (
            "content.xml",
            r#"<table:table table:name="Zoo"><table:table-row><table:table-cell><text:p>un tamarin</text:p></table:table-cell></table:table-row></table:table>"#,
        ),
    ] {
        z.start_file(nom, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(texte.as_bytes()).unwrap();
    }
    e.ecrire_fichier("c.ods", z.finish().unwrap().into_inner());
    let r = e.attendre_ref("tamarin", "c.ods").await;
    assert_eq!(r["titre"], "Zoo", "{r}");
}

#[tokio::test]
async fn what_is_not_text_is_put_aside_with_its_reason() {
    let e = env_mcp(two_agents()).await;
    e.ecrire_fichier("photo.png", b"\x89PNG\r\n\x1a\n\0\0");
    e.ecrire_fichier("donnees.bin", b"\0\x01\0\x02");
    // Des trous : ils ne prennent pas de place sur le disque.
    let limite = 50 << 20;
    for (nom, taille) in [
        ("limite.pdf", limite),
        ("enorme.pdf", limite + 1),
        ("geant.pdf", limite + 9),
    ] {
        let f = std::fs::File::create(e.travail().join(nom)).unwrap();
        f.set_len(taille).unwrap();
    }
    e.ecrire_fichier("fin.md", "un okapi");
    e.attendre_ref("okapi", "fin.md").await;
    // Un PDF de 50 Mio : sa lecture a droit à une minute.
    let etat = e
        .etat_avant(Duration::from_secs(90), "tout est vu", |v| {
            v["reste"] == 0 && v["ecartes"].as_array().unwrap().len() == 4
        })
        .await;
    assert_eq!(
        etat["ecartes"],
        json!([
            { "raison": "PDF de plus de 50 Mio", "nombre": 2 },
            { "raison": "PDF illisibles", "nombre": 1 },
            { "raison": "fichiers sans texte", "nombre": 1 },
            { "raison": "images, sons et vidéos", "nombre": 1 }
        ])
    );
}

#[tokio::test]
async fn a_card_is_read_with_its_own_annotations() {
    let e = env(two_agents()).await;
    let mut ids = Vec::new();
    e.modifier_le_document(|d| {
        for (nom, dit) in [("Contrat", "un tapir"), ("Facture", "un okapi")] {
            let (code, m) = (cartes::Code::default(), cartes::Manifest::default());
            let place = (0.0, 0.0, 1.0, 1.0);
            let id = cartes::creer(d, ROOT_CANVAS, place, nom, &code, &m, None).unwrap();
            let v = json!({ "chemin": "a.md", "auteur": "Alice", "quand": "q", "texte": dit });
            cartes::ecrire_etat(d, &id, "annotation:1", Some(&v)).unwrap();
            ids.push(id);
        }
    });
    e.attendre_ref("tapir", "carte:").await;
    e.attendre_ref("okapi", "carte:").await;
    let r = json!({ "ref": format!("carte:{}", ids[0]) });
    let lu = e.ok("a1", "lire_source", r).await;
    assert!(lu.contains("[Annotation sur a.md]\nun tapir"), "{lu}");
    assert!(!lu.contains("okapi"), "{lu}");
}

#[tokio::test]
async fn a_number_of_passages_is_a_whole_number() {
    let e = env(two_agents()).await;
    let args = json!({ "question": "x", "limite": 2.5 });
    let refus = e.fails("a1", "chercher", args).await;
    assert!(refus.contains("« limite » invalide"), "{refus}");
}

#[tokio::test]
async fn pdf_and_converted_documents_are_read() {
    let e = env_mcp(two_agents()).await;
    e.ecrire_fichier(
        "rapport.pdf",
        pdf(&["Le premier chapitre", "Un ornithorynque"]),
    );
    e.ecrire_fichier("casse.pdf", "%PDF-1.4 rien de bon");
    let r = e.attendre_ref("ornithorynque", "rapport.pdf").await;
    assert_eq!(
        (&r["ref"], &r["page"], &r["lignes"]),
        (&json!("rapport.pdf p.2"), &json!(2), &Value::Null)
    );
    let lu = e
        .ok(
            "a1",
            "lire_source",
            json!({ "ref": "rapport.pdf p.2", "autour": 0 }),
        )
        .await;
    assert!(
        lu.contains("ornithorynque") && !lu.contains("premier"),
        "{lu}"
    );
    // Le PDF piégé est écarté, dit, et n'arrête rien.
    let etat = e.etat_quand("tout est lu", |v| v["reste"] == 0).await;
    assert_eq!(etat["ecartes"][0]["nombre"], 1, "{etat}");

    // Un document de bureau, une fois converti.
    e.ecrire_fichier("lettre.rtf", pdf(&["Chere marmotte"]));
    let soffice = "#!/bin/sh\nwhile [ $# -gt 1 ]; do [ \"$1\" = --outdir ] && sortie=\"$2\"; shift; done\nmkdir -p \"$sortie\"; cat \"$1\" > \"$sortie/document.pdf\"\n";
    let p = e.bin.path().join("soffice");
    std::fs::write(&p, soffice).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    e.etat_quand("la lettre est vue", |v| {
        v["reste"] == 0 && v["ecartes"].as_array().unwrap().len() == 2
    })
    .await;
    assert!(e.refs("marmotte").await.is_empty());
    e.code_get("document?chemin=lettre.rtf").await;
    e.attendre_ref("marmotte", "lettre.rtf").await;
}

// --- Ce qui ne se retrouve pas -----------------------------------------------

#[tokio::test]
async fn an_agent_finds_nothing_of_a_channel_it_is_not_in() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let canal = c.open_channel(Some("Revue"), &["a2"]).await;
    c.say_in(canal["id"].as_str().unwrap(), "Le panda est un secret")
        .await;
    let r = e.attendre_ref("panda", "message:").await;
    let q = json!({ "question": "panda" });
    let lire = json!({ "ref": r["ref"] });
    assert!(
        e.ok("a2", "chercher", q.clone())
            .await
            .contains(r["ref"].as_str().unwrap())
    );
    assert!(
        e.ok("a2", "lire_source", lire.clone())
            .await
            .contains("panda")
    );
    let rien = e.ok("a1", "chercher", q).await;
    assert!(rien.starts_with("Rien trouvé pour « panda »."), "{rien}");
    assert!(!rien.contains("lire_source"), "rien à lire : {rien}");
    // Une référence devinée répond comme une référence inconnue.
    let refus = e.fails("a1", "lire_source", lire).await;
    let inconnue = e
        .fails("a1", "lire_source", json!({ "ref": "message:m-inconnu" }))
        .await;
    assert_eq!(
        refus.replace(r["ref"].as_str().unwrap(), "R"),
        inconnue.replace("message:m-inconnu", "R")
    );
}

#[tokio::test]
async fn an_agent_finds_nothing_of_a_folder_it_does_not_see() {
    let docs = tempfile::tempdir().unwrap();
    std::fs::write(docs.path().join("plan.md"), "un tamanoir").unwrap();
    let e = env(two_agents()).await;
    let mut agents = two_agents();
    agents[1]["folders"] = json!([]);
    // Le second travaille aussi dans sa copie : cela ne lui ouvre rien.
    agents[1]["workspace"] = json!("copy");
    let dossiers = json!([{ "path": docs.path(), "name": "Docs", "write": false }]);
    e.reglages_du_projet(json!({ "agents": agents, "extraFolders": dossiers }))
        .await;
    e.ecrire_fichier("commun.md", "un wombat");
    e.attendre_ref("wombat", "commun.md").await;
    let r = e.attendre_ref("tamanoir", "/dossiers/Docs/").await;
    assert_eq!(r["chemin"], "/dossiers/Docs/plan.md");
    let q = json!({ "question": "tamanoir" });
    let dans = json!({ "question": "tamanoir", "dossier": "/dossiers/Docs" });
    for ok in [&q, &dans] {
        let vu = e.ok("a1", "chercher", ok.clone()).await;
        assert!(vu.contains("/dossiers/Docs/plan.md:1"), "{vu}");
        assert!(vu.ends_with("Lis la suite avec lire_source."), "{vu}");
        let vu = e.ok("a2", "chercher", ok.clone()).await;
        assert!(vu.starts_with("Rien trouvé"), "{vu}");
    }
    for r in ["/dossiers/Docs/plan.md:1", "/dossiers/Docs/plan.md"] {
        e.ok("a1", "lire_source", json!({ "ref": r })).await;
        let refus = e.fails("a2", "lire_source", json!({ "ref": r })).await;
        assert!(refus.starts_with("Source introuvable"), "{refus}");
    }
    // Il garde ce que le projet montre à tous, et sait que ce n'est pas sa copie.
    let vu = e
        .ok("a2", "chercher", json!({ "question": "wombat" }))
        .await;
    assert!(
        vu.contains("commun.md:1") && vu.contains("pas ceux de ta copie"),
        "{vu}"
    );
    let vu = e
        .ok("a1", "chercher", json!({ "question": "wombat" }))
        .await;
    assert!(!vu.contains("copie de travail"), "{vu}");
    // Le dossier retiré du projet quitte l'index.
    e.reglages_du_projet(json!({ "agents": agents, "extraFolders": [] }))
        .await;
    e.attendre_rien("tamanoir").await;
}

#[tokio::test]
async fn what_must_stay_out_is_never_in_the_index() {
    let dehors = tempfile::tempdir().unwrap();
    std::fs::write(dehors.path().join("x.md"), "zzinterdit").unwrap();
    let e = env(two_agents()).await;
    e.ecrire_fichier(".gitignore", "ignore/\n*.log\n");
    for f in [
        "ignore/a.md",
        "b.log",
        ".git/config",
        ".env",
        ".env.local",
        "cle.pem",
        "sous/id_rsa",
        "credentials.json",
        "prive/note.md",
    ] {
        e.ecrire_fichier(f, "zzinterdit");
    }
    symlink(dehors.path(), e.travail().join("lien")).unwrap();
    symlink(dehors.path().join("x.md"), e.travail().join("lien.md")).unwrap();
    e.reglages_du_projet(json!({ "knowledgeExclude": ["prive/"] }))
        .await;
    e.ecrire_fichier("permis.md", "un okapi");
    e.attendre_ref("okapi", "permis.md").await;
    let etat = e.etat_quand("tout est lu", |v| v["reste"] == 0).await;
    assert_eq!(e.refs("zzinterdit").await, Vec::<String>::new());
    assert!(!e.octets_index().contains("zzinterdit"));
    let nombres: Vec<u64> = etat["ecartes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["nombre"].as_u64().unwrap())
        .collect();
    assert_eq!(nombres.iter().sum::<u64>(), 6, "{etat}");
    // Ce qui change ensuite, un par un, n'entre pas davantage.
    for f in ["b.log", ".env", "sous/id_rsa", "prive/note.md"] {
        e.ecrire_fichier(f, "zzinterdit encore");
    }
    // Lu en dernier : les autres ont eu leur tour.
    e.ecrire_fichier("zz.md", "un tatou");
    e.attendre_ref("tatou", "zz.md").await;
    e.repos().await;
    assert_eq!(e.refs("zzinterdit").await, Vec::<String>::new());
    // Le motif retiré, le dossier revient ; les secrets, jamais.
    e.reglages_du_projet(json!({ "knowledgeExclude": [] }))
        .await;
    e.attendre_ref("zzinterdit", "prive/note.md").await;
    assert_eq!(e.refs("zzinterdit").await, ["prive/note.md:1"]);
    for r in [".env", "ignore/a.md", ".git/config", "lien.md", "../x"] {
        e.fails("a1", "lire_source", json!({ "ref": r })).await;
    }
    let r = e
        .put_project(json!({ "agents": two_agents(), "knowledgeExclude": ["../x"] }))
        .await;
    assert_eq!(r.status(), 400);
}

#[tokio::test]
async fn the_values_of_the_vault_are_masked() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let secret = |nom: &str, valeur: &str| json!({ "name": nom, "value": valeur });
    let (s, _) = e
        .secrets(reqwest::Method::PUT, secret("JETON", SECRET))
        .await;
    assert_eq!(s, 200);
    e.ecrire_fichier("conf.md", format!("capybara {SECRET} plus-tard-987654"));
    let r = e.attendre_ref("capybara", "conf.md").await;
    assert_eq!(
        r["extrait"], "capybara [secret JETON] plus-tard-987654",
        "{r}"
    );
    assert!(!e.octets_index().contains(SECRET));
    // Un secret déclaré après coup se masque aussi, jusque dans la base.
    let (s, _) = e
        .secrets(reqwest::Method::PUT, secret("AUTRE", "plus-tard-987654"))
        .await;
    assert_eq!(s, 200);
    let lu = e.ok("a1", "lire_source", json!({ "ref": "conf.md" })).await;
    assert!(
        lu.contains("capybara [secret JETON] [secret AUTRE]"),
        "{lu}"
    );
    e.attendre_rien("987654").await;
    // Un agent qui l'écrit dans la mémoire n'y met que son nom.
    let args = json!({ "titre": "Accès", "texte": format!("Le jeton est {SECRET}") });
    e.ok("a1", "retenir", args).await;
    let notes = e.conn_json("GET", "memoire", None).await;
    assert_eq!(notes[0]["texte"], "Le jeton est [secret JETON]");
}

#[tokio::test]
async fn nothing_enters_the_index_while_the_vault_is_closed() {
    let e = env_with(two_agents(), |store| {
        let mut s = store.settings().unwrap();
        s.secrets.push(binome_store::coffre::SecretRef {
            name: "JETON".into(),
            agents: None,
        });
        store.save_settings(&s).unwrap();
    })
    .await;
    e.state.set_vault(Arc::new(super::coffre::Ferme));
    e.ecrire_fichier("conf.md", format!("capybara {SECRET}"));
    let etat = e.etat_quand("bloqué", |v| v["erreur"].is_string()).await;
    assert!(
        etat["erreur"]
            .as_str()
            .unwrap()
            .contains("les secrets du projet"),
        "{etat}"
    );
    assert_eq!(e.refs("capybara").await, Vec::<String>::new());
    // Le trousseau ouvert, l'humain n'a qu'à redemander.
    let coffre = e.memory_vault();
    binome_store::coffre::Trousseau::write(&*coffre, "application/JETON", SECRET).unwrap();
    e.conn_json("POST", "refaire", None).await;
    let r = e.attendre_ref("capybara", "conf.md").await;
    assert_eq!(r["extrait"], "capybara [secret JETON]");
}

// --- La mémoire ----------------------------------------------------------------

#[tokio::test]
async fn the_memory_belongs_to_everyone_and_pinned_notes_to_the_human() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let dit = e
        .ok(
            "a1",
            "retenir",
            json!({ "titre": "Tests", "texte": "Toujours avant le code" }),
        )
        .await;
    let annonce = c
        .expect("la mémoire a changé", |v| {
            v["type"] == "connaissances" && v["memoire"] == true
        })
        .await;
    assert_eq!(annonce["etat"]["actif"], true);
    let notes = e.conn_json("GET", "memoire", None).await;
    let id = notes[0]["id"].as_str().unwrap().to_string();
    assert!(dit.contains(&format!("memoire:{id}")), "{dit}");
    assert_eq!(notes[0]["auteur"], "Assistant");
    // Un autre agent la corrige, avec la référence telle que chercher la donne.
    let corrige =
        json!({ "id": format!("memoire:{id}"), "titre": "Tests", "texte": "Avant, toujours" });
    e.ok("a2", "retenir", corrige.clone()).await;
    // L'humain l'épingle : les agents n'y touchent plus.
    let epingle =
        json!({ "id": id, "titre": "Tests", "texte": "Avant", "epingle": true, "nom": "" });
    let v = e.conn_json("PUT", "memoire", Some(epingle)).await;
    assert_eq!(
        (&v["epingle"], &v["auteur"]),
        (&json!(true), &json!("Humain"))
    );
    let e1 = e.fails("a1", "retenir", corrige).await;
    let e2 = e.fails("a1", "oublier", json!({ "id": id })).await;
    assert!(
        e1.contains("épinglée") && e2.contains("épinglée"),
        "{e1} {e2}"
    );
    let autre = e.retenir("Autre", "une note").await;
    e.ok("a2", "oublier", json!({ "id": autre })).await;
    // L'humain peut tout ; ce qui n'existe plus se dit.
    let (s, _) = e
        .conn("DELETE", &format!("memoire/{id}?nom=Alice"), None)
        .await;
    assert_eq!(s, 204);
    let (s, _) = e.conn("DELETE", &format!("memoire/{id}"), None).await;
    assert_eq!(s, 404);
    let perdue = json!({ "id": id, "titre": "T", "texte": "t" });
    assert_eq!(e.conn("PUT", "memoire", Some(perdue)).await.0, 404);
    let vide = json!({ "titre": " ", "texte": "t" });
    assert_eq!(e.conn("PUT", "memoire", Some(vide)).await.0, 400);
    assert_eq!(e.conn_json("GET", "memoire", None).await, json!([]));
}

#[tokio::test]
async fn the_human_can_keep_the_memory_for_themselves() {
    let e = env(two_agents()).await;
    e.reglages_du_projet(json!({ "agentMemory": false })).await;
    let id = e.retenir("Règle", "un casoar").await;
    e.attendre_ref("casoar", "memoire:").await;
    let note = json!({ "titre": "T", "texte": "t" });
    let refus = e.fails("a1", "retenir", note).await;
    assert!(refus.contains("L'humain garde la mémoire"), "{refus}");
    e.fails("a1", "oublier", json!({ "id": id })).await;
    // Il la lit toujours.
    let r = json!({ "ref": format!("memoire:{id}") });
    assert!(e.ok("a1", "lire_source", r).await.contains("un casoar"));
}

#[tokio::test]
async fn an_archived_project_is_read_but_not_written() {
    let e = env(two_agents()).await;
    let id = e.retenir("Règle", "un casoar").await;
    e.attendre_ref("casoar", "memoire:").await;
    e.reglages_du_projet(json!({ "archived": true })).await;
    assert_eq!(e.refs("casoar").await, [format!("memoire:{id}")]);
    let note = json!({ "titre": "T", "texte": "t" });
    assert_eq!(e.conn("PUT", "memoire", Some(note.clone())).await.0, 403);
    let effacer = format!("memoire/{id}");
    assert_eq!(e.conn("DELETE", &effacer, None).await.0, 403);
    e.fails("a1", "retenir", note).await;
    e.fails("a1", "oublier", json!({ "id": id })).await;
    let q = json!({ "question": "casoar" });
    assert!(e.ok("a1", "chercher", q).await.contains(&id));
    let lire = json!({ "ref": format!("memoire:{id}") });
    e.ok("a1", "lire_source", lire).await;
    assert_eq!(
        e.conn_json("GET", "memoire", None).await[0]["texte"],
        "un casoar"
    );
}

// --- Les réglages et la vie de l'index ----------------------------------------------

#[tokio::test]
async fn turning_the_search_off_erases_the_index() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.md", "un tapir");
    e.attendre_ref("tapir", "a.md").await;
    assert!(e.dossier_index().join("index.sqlite").exists());
    e.reglages_du_projet(json!({ "knowledge": "off" })).await;
    let etat = e.etat_quand("éteint", |v| v["actif"] == false).await;
    assert_eq!(
        etat,
        json!({ "actif": false, "passages": 0, "reste": 0, "plein": false, "sens": "eteint",
                "sensReste": 0, "ecartes": [], "erreur": null })
    );
    assert!(!e.dossier_index().exists());
    let (s, texte) = e.conn("GET", "chercher?q=tapir", None).await;
    assert_eq!(s, 409);
    assert!(texte.contains("désactivée"), "{texte}");
    for (outil, args) in [
        ("chercher", json!({ "question": "tapir" })),
        ("lire_source", json!({ "ref": "a.md" })),
    ] {
        let refus = e.fails("a1", outil, args).await;
        assert!(refus.contains("désactivée"), "{refus}");
    }
    // La mémoire, elle, reste.
    e.ok("a1", "retenir", json!({ "titre": "T", "texte": "t" }))
        .await;
    e.reglages_du_projet(json!({ "knowledge": "on" })).await;
    e.etat_quand("rallumé", |v| v["actif"] == true).await;
    e.attendre_ref("tapir", "a.md").await;
}

#[tokio::test]
async fn the_index_is_made_again_when_asked_or_broken() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.md", "un tapir");
    e.attendre_ref("tapir", "a.md").await;
    // Tout ce que l'index avait écrit s'efface.
    let ancien = e.dossier_index().join("ancien");
    std::fs::write(&ancien, "").unwrap();
    let etat = e.conn_json("POST", "refaire", None).await;
    assert!(etat["reste"].as_u64().unwrap() > 0, "{etat}");
    let fin = tokio::time::Instant::now() + PATIENCE;
    while ancien.exists() {
        assert!(tokio::time::Instant::now() < fin, "rien ne s'efface");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    e.attendre_ref("tapir", "a.md").await;
    // Une base abîmée à l'ouverture se refait seule.
    e.reglages_du_projet(json!({ "knowledge": "off" })).await;
    e.etat_quand("éteint", |v| v["actif"] == false).await;
    std::fs::create_dir_all(e.dossier_index()).unwrap();
    std::fs::write(e.dossier_index().join("index.sqlite"), "pas une base").unwrap();
    e.reglages_du_projet(json!({ "knowledge": "on" })).await;
    e.etat_quand("rallumé", |v| v["actif"] == true).await;
    e.attendre_ref("tapir", "a.md").await;
}

#[tokio::test]
async fn a_deleted_project_leaves_no_index() {
    let e = env(two_agents()).await;
    for i in 0..300 {
        e.ecrire_fichier(&format!("d/{i}.md"), "un tapir ".repeat(200));
    }
    e.etat_quand("au travail", |v| v["passages"].as_u64() > Some(0))
        .await;
    let r = http()
        .delete(format!("http://{}/api/projects/{}", e.host, e.project))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "confirm": "supprimer projet" }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!e.dossier_index().exists());
    assert_eq!(e.conn("GET", "etat", None).await.0, 404);
}

#[tokio::test]
async fn questions_come_from_the_project() {
    let e = env(two_agents()).await;
    let questions = || e.conn_json("GET", "questions", None);
    assert_eq!(questions().await, json!([]));
    // Les fichiers à lire, le dernier changé d'abord ; un nom, une question.
    for f in ["a/devis.md", "outil.rs", "plan.md", "b/devis.md"] {
        e.ecrire_fichier(f, "un devis");
        e.attendre_ref("devis", f).await;
    }
    e.repos().await;
    let (devis, plan) = ("Que dit devis.md ?", "Que dit plan.md ?");
    assert_eq!(questions().await, json!([devis, plan]));
    // D'un fichier vide, rien à dire.
    e.ecrire_fichier("vide.txt", "");
    e.ecrire_fichier("fin.md", "un devis");
    e.attendre_ref("devis", "fin.md").await;
    e.repos().await;
    let fin = "Que dit fin.md ?";
    assert_eq!(questions().await, json!([fin, devis, plan]));
    std::fs::remove_file(e.travail().join("fin.md")).unwrap();
    e.attendre_rien("fin").await;
    // Puis un document ou un sous-canevas, un de chaque, trois au plus.
    e.modifier_le_document(|d| {
        ops::create_subcanvas(d, ROOT_CANVAS, " ", 0.0, 0.0).unwrap();
        ops::create_subcanvas(d, ROOT_CANVAS, "Ventes", 0.0, 0.0).unwrap();
    });
    let ventes = "Où en est « Ventes » ?";
    assert_eq!(questions().await, json!([devis, ventes, plan]));
    e.modifier_le_document(|d| {
        let s = ops::create_section(d, "S", 0.0).unwrap();
        ops::create_document(d, &s, "Ventes", "").unwrap();
    });
    std::fs::remove_file(e.travail().join("plan.md")).unwrap();
    e.attendre_rien("plan").await;
    assert_eq!(questions().await, json!([devis, ventes]));
}

/// Rouvrir un projet n'annonce pas que sa mémoire a changé.
#[tokio::test]
async fn a_reopened_project_remembers_its_memory() {
    let e = env(two_agents()).await;
    e.retenir("Port", "8080").await;
    e.state.flush_all();
    e.state.room(&e.project).unwrap().close("essai");
    let store = Store::open(e.data.path()).unwrap();
    let agents = Agents::with_search(store.root(), Search::default());
    let state = AppState::with_agents(store, TOKEN, agents);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(binome_server::serve(listener, state));
    let mut c = Client::join(&host, &e.project, "Maître").await;
    let annonces = c
        .until("l'index est prêt", |v| {
            v["type"] == "connaissances" && v["etat"]["reste"] == 0
        })
        .await;
    let memoire = annonces.iter().filter(|v| v["type"] == "connaissances");
    assert!(
        memoire.clone().all(|v| v["memoire"] == false),
        "{annonces:?}"
    );
}

#[tokio::test]
async fn the_routes_need_the_token() {
    let e = env(two_agents()).await;
    let url = format!(
        "http://{}/api/projects/{}/connaissances/etat",
        e.host, e.project
    );
    assert_eq!(http().get(url).send().await.unwrap().status(), 401);
}

// --- La consigne ---------------------------------------------------------------------

#[tokio::test]
async fn the_first_turn_tells_how_to_search_and_what_the_project_holds() {
    let e = env_mcp(two_agents()).await;
    e.ecrire_fichier("sources/a.md", "a");
    e.retenir("Langue", "Tout en français").await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let consigne = e.prompts_of("Assistant")[0][0].clone();
    for attendu in [
        "cherche dans le projet avec chercher",
        "cite sa référence",
        "Garde avec retenir",
        "Dossiers : sources",
        "Langue : Tout en français",
    ] {
        assert!(consigne.contains(attendu), "{attendu} : {consigne}");
    }
}

#[tokio::test]
async fn the_first_turn_says_nothing_of_what_is_off() {
    let e = env_mcp(two_agents()).await;
    e.reglages_du_projet(json!({ "knowledgeCitations": false, "agentMemory": false }))
        .await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let consigne = e.prompts_of("Assistant")[0][0].clone();
    assert!(consigne.contains("avec chercher"), "{consigne}");
    assert!(!consigne.contains("cite sa référence"), "{consigne}");
    assert!(!consigne.contains("retenir"), "{consigne}");
}

#[tokio::test]
async fn the_first_turn_does_not_speak_of_a_search_turned_off() {
    let e = env_mcp(two_agents()).await;
    e.reglages_du_projet(json!({ "knowledge": "off" })).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let consigne = e.prompts_of("Assistant")[0][0].clone();
    assert!(!consigne.contains("avec chercher"), "{consigne}");
    assert!(consigne.contains("Garde avec retenir"), "{consigne}");
    assert!(!consigne.contains("Le projet en bref"), "{consigne}");
}

#[tokio::test]
async fn a_big_project_stays_brief_in_the_first_turn() {
    let e = env_mcp(two_agents()).await;
    for i in 0..30 {
        e.ecrire_fichier(&format!("un-dossier-au-nom-bien-long-{i:02}/a.md"), "a");
    }
    for i in 0..15 {
        e.retenir(&format!("Note {i:02}"), &"mot ".repeat(75)).await;
    }
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let consigne = e.prompts_of("Assistant")[0][0].clone();
    let debut = consigne.find("\nLe projet en bref.").unwrap();
    let fin = " ; chercher, types memoire.)";
    let bref = &consigne[debut..consigne.find(fin).unwrap() + fin.len()];
    let dossiers = bref.lines().find(|l| l.starts_with("Dossiers")).unwrap();
    assert!(dossiers.chars().count() < 520, "la mémoire a sa place");
    let taille = bref.chars().count();
    assert!((1500..=2000).contains(&taille), "{taille} : {bref}");
}

// --- Le sens ---------------------------------------------------------------------------

/// Deux sujets connus : les félins et la mer ; tout le reste est ailleurs.
pub(super) struct FauxSens;

impl Sens for FauxSens {
    fn vecteur(&self, texte: &str) -> Result<Vecteur, String> {
        let mut v = [0.0; DIMENSIONS];
        let sujet = |mots: &[&str]| mots.iter().any(|m| texte.to_lowercase().contains(m));
        let i = match () {
            () if sujet(&["chat", "félin"]) => 0,
            () if sujet(&["bateau", "navire"]) => 1,
            () => 2,
        };
        v[i] = 1.0;
        Vecteur::de(&v).ok_or_else(|| "nul".into())
    }
}

/// Compte ce qu'on lui demande, et ne répond qu'une fois ouvert.
#[derive(Default)]
struct Porte {
    demandes: AtomicUsize,
    ouverte: AtomicBool,
}

struct SensRetenu(Arc<Porte>);

impl Sens for SensRetenu {
    fn vecteur(&self, texte: &str) -> Result<Vecteur, String> {
        self.0.demandes.fetch_add(1, Ordering::SeqCst);
        let debut = std::time::Instant::now();
        while !self.0.ouverte.load(Ordering::SeqCst) && debut.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(5));
        }
        FauxSens.vecteur(texte)
    }
}

const MODELE: &[u8] = b"modele";

/// Un projet dont le modèle de sens s'installe en écrivant `modele(..)`.
pub(super) async fn env_sens(modeles: &Path) -> Env {
    env_sens_quand(modeles, Arc::new(tokio::sync::Semaphore::new(9))).await
}

/// De même ; le modèle ne se télécharge que quand `permis` le permet.
async fn env_sens_quand(modeles: &Path, permis: Arc<tokio::sync::Semaphore>) -> Env {
    let fichier = axum::routing::get(move || async move {
        permis.acquire().await.unwrap().forget();
        MODELE
    });
    let app = axum::Router::new().route("/m.bin", fichier);
    let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/m.bin", ecoute.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(ecoute, app).await.unwrap() });
    let empreinte = <sha2::Sha256 as sha2::Digest>::digest(MODELE);
    let empreinte: String = empreinte.iter().map(|o| format!("{o:02x}")).collect();
    let catalogue = catalogue::parse(
        &json!([{
            "id": "sens-essai", "name": "Essai", "engine": "granite", "usage": "sens",
            "languages": "fr", "license": "MIT", "page": "https://x", "why": "pour le test",
            "files": [{ "name": "m.bin", "url": url, "size": MODELE.len(),
                        "sha256": empreinte }]
        }])
        .to_string(),
    )
    .unwrap();
    let voix = Voice::with_fake(
        Manager::new(catalogue, modeles.to_path_buf()),
        vec![],
        Arc::new(|| (vec![], None)),
        FakeTranscriber::new(""),
    );
    build_env(
        two_agents(),
        |_| {},
        false,
        ContainerPref::Off,
        &[],
        Vec::new(),
        Some(voix),
    )
    .await
}

pub(super) fn installer(modeles: &Path) {
    std::fs::create_dir_all(modeles.join("sens-essai")).unwrap();
    std::fs::write(modeles.join("sens-essai/m.bin"), MODELE).unwrap();
}

#[tokio::test]
async fn the_meaning_finds_what_the_words_miss() {
    let modeles = tempfile::tempdir().unwrap();
    installer(modeles.path());
    let e = env_sens(modeles.path()).await;
    e.state
        .set_sens(Arc::new(|_: &Path| Ok(Box::new(FauxSens) as Box<dyn Sens>)));
    e.ecrire_fichier("a.md", "Le chat dort");
    e.ecrire_fichier("b.md", "Un navire au port");
    e.attendre_ref("dort", "a.md").await;
    e.etat_quand("prêt", |v| v["sens"] == "pret" && v["reste"] == 0)
        .await;
    let r = e.trouver("f%C3%A9lins").await;
    assert_eq!(
        (&r[0]["ref"], &r[0]["par"]),
        (&json!("a.md:1"), &json!(["sens"]))
    );
    let dit = e
        .ok("a1", "chercher", json!({ "question": "félins" }))
        .await;
    assert!(
        dit.contains("a.md:1") && !dit.contains("par les mots seulement"),
        "{dit}"
    );
    // Éteint, il n'en reste rien ; rallumé, tout se recalcule.
    e.reglages_du_projet(json!({ "knowledgeModel": "off" }))
        .await;
    e.etat_quand("éteint", |v| v["sens"] == "eteint").await;
    assert!(e.refs("f%C3%A9lins").await.is_empty());
    e.reglages_du_projet(json!({})).await;
    e.etat_quand("de retour", |v| v["sens"] == "pret").await;
    e.attendre_ref("f%C3%A9lins", "a.md").await;
}

#[tokio::test]
async fn a_model_installed_later_serves_the_open_projects() {
    let modeles = tempfile::tempdir().unwrap();
    let permis = Arc::new(tokio::sync::Semaphore::new(0));
    let e = env_sens_quand(modeles.path(), Arc::clone(&permis)).await;
    e.state
        .set_sens(Arc::new(|_: &Path| Ok(Box::new(FauxSens) as Box<dyn Sens>)));
    let mut c = e.join("Maître").await;
    e.ecrire_fichier("a.md", "Le chat dort");
    e.attendre_ref("dort", "a.md").await;
    e.etat_quand("sans modèle", |v| v["sens"] == "absent" && v["reste"] == 0)
        .await;
    let url = format!("http://{}/api/voix/modeles/sens-essai", e.host);
    let r = http()
        .post(url)
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 202);
    // Une fois cela dit, l'index dort : seule la fin du téléchargement le réveille.
    c.expect("il arrive", |v| {
        v["type"] == "connaissances"
            && v["etat"]["sens"] == "installation"
            && v["etat"]["reste"] == 0
    })
    .await;
    permis.add_permits(1);
    e.attendre_ref("f%C3%A9lins", "a.md").await;
}

#[tokio::test]
async fn without_a_working_model_the_words_still_answer() {
    let modeles = tempfile::tempdir().unwrap();
    let e = env_sens(modeles.path()).await;
    e.ecrire_fichier("a.md", "Le chat dort");
    e.attendre_ref("chat", "a.md").await;
    let etat = e.etat_quand("tout est lu", |v| v["reste"] == 0).await;
    assert_eq!(
        (&etat["sens"], &etat["erreur"]),
        (&json!("absent"), &Value::Null)
    );
    let dit = e.ok("a1", "chercher", json!({ "question": "chat" })).await;
    assert!(dit.contains("par les mots seulement"), "{dit}");
    // Un modèle qui ne se charge pas se dit, et n'empêche pas de chercher.
    e.state
        .set_sens(Arc::new(|_: &Path| Err("fichier abîmé".into())));
    installer(modeles.path());
    e.reglages_du_projet(json!({})).await;
    let etat = e.etat_quand("en erreur", |v| v["erreur"].is_string()).await;
    assert_eq!(etat["erreur"], "Recherche par le sens : fichier abîmé");
    assert_eq!(e.refs("chat").await, ["a.md:1"]);
}

#[tokio::test]
async fn an_installed_model_serves_at_once_and_only_when_allowed() {
    let modeles = tempfile::tempdir().unwrap();
    let e = env_sens(modeles.path()).await;
    let porte = Arc::new(Porte::default());
    let p = Arc::clone(&porte);
    e.state.set_sens(Arc::new(move |_: &Path| {
        Ok(Box::new(SensRetenu(Arc::clone(&p))) as Box<dyn Sens>)
    }));
    let mut c = e.join("Maître").await;
    e.ecrire_fichier("a.md", "Le chat dort");
    c.expect("le fil a fini son tour", |v| {
        v["type"] == "connaissances" && v["etat"]["passages"] == 1 && v["etat"]["reste"] == 0
    })
    .await;
    // Installé depuis les réglages : le projet ouvert s'en sert aussitôt.
    let url = format!("http://{}/api/voix/modeles/sens-essai", e.host);
    let r = http().post(url).header("x-binome-token", TOKEN);
    assert_eq!(r.send().await.unwrap().status(), 202);
    let etat = e.etat_quand("au calcul", |v| v["sens"] == "calcul").await;
    assert_eq!(etat["sensReste"], 1, "{etat}");
    porte.ouverte.store(true, Ordering::SeqCst);
    let etat = e.etat_quand("prêt", |v| v["sens"] == "pret").await;
    assert_eq!(etat["sensReste"], 0, "{etat}");
    // Éteint, une question ne le réveille pas.
    e.reglages_du_projet(json!({ "knowledgeModel": "off" }))
        .await;
    e.etat_quand("éteint", |v| v["sens"] == "eteint").await;
    let avant = porte.demandes.load(Ordering::SeqCst);
    e.trouver("dort").await;
    assert_eq!(porte.demandes.load(Ordering::SeqCst), avant);
    // Rallumé, il recalcule ce qui avait été oublié.
    e.reglages_du_projet(json!({})).await;
    e.etat_quand("de retour", |v| v["sens"] == "pret").await;
    assert_eq!(porte.demandes.load(Ordering::SeqCst), avant + 1);
}

#[tokio::test]
async fn a_broken_model_waits_for_the_human() {
    let modeles = tempfile::tempdir().unwrap();
    installer(modeles.path());
    let e = env_sens(modeles.path()).await;
    let essais = Arc::new(AtomicUsize::new(0));
    let n = Arc::clone(&essais);
    e.state.set_sens(Arc::new(move |_: &Path| {
        n.fetch_add(1, Ordering::SeqCst);
        Err("fichier abîmé".into())
    }));
    // Deux fichiers, l'un après l'autre : le tour du premier est fini.
    let deux = async |a: &str, b: &str| {
        for nom in [a, b] {
            e.ecrire_fichier(nom, "un tapir");
            e.attendre_ref("tapir", nom).await;
        }
        essais.load(Ordering::SeqCst)
    };
    e.ecrire_fichier("z.md", "un chat");
    e.etat_quand("en erreur", |v| v["erreur"].is_string()).await;
    let avant = deux("a.md", "b.md").await;
    assert!(avant > 0);
    assert_eq!(
        deux("c.md", "d.md").await,
        avant,
        "ni le fil, ni une question"
    );
    // L'humain l'a réparé, et enregistre ses réglages : il ressert.
    e.state
        .set_sens(Arc::new(|_: &Path| Ok(Box::new(FauxSens) as Box<dyn Sens>)));
    e.reglages_du_projet(json!({})).await;
    let etat = e.etat_quand("réparé", |v| v["sens"] == "pret").await;
    assert_eq!(etat["erreur"], Value::Null);
}
