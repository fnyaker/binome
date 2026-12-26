//! Les connaissances du projet (docs/connaissances.md), de bout en bout : ce
//! qui s'indexe, ce que chacun retrouve et ne retrouve pas, la mémoire. Le
//! modèle de sens est un faux : deux textes sont proches s'ils parlent d'un
//! même sujet connu.

use std::os::unix::fs::symlink;
use std::sync::Arc;

use binome_connaissances::sens::{DIMENSIONS, Sens, Vecteur};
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

    async fn conn_json(&self, methode: &str, reste: &str, corps: Option<Value>) -> Value {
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

    async fn refs(&self, q: &str) -> Vec<String> {
        let trouves = self.trouver(q).await;
        let refs = trouves.iter().map(|r| r["ref"].as_str().unwrap().into());
        refs.collect()
    }

    /// Attend que l'état soit comme il faut.
    async fn etat_quand(&self, quoi: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let fin = tokio::time::Instant::now() + PATIENCE;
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
    async fn attendre_ref(&self, q: &str, debut: &str) -> Value {
        let fin = tokio::time::Instant::now() + PATIENCE;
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
    async fn attendre_rien(&self, q: &str) {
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
    fn octets_index(&self) -> String {
        let mut out = String::new();
        for f in std::fs::read_dir(self.dossier_index()).unwrap() {
            let octets = std::fs::read(f.unwrap().path()).unwrap();
            out += &String::from_utf8_lossy(&octets);
        }
        out
    }

    async fn reglages_du_projet(&self, champs: Value) {
        let mut corps = json!({ "agents": two_agents() });
        for (k, v) in champs.as_object().unwrap() {
            corps[k] = v.clone();
        }
        let r = self.put_project(corps).await;
        assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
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
    e.state
        .room(&e.project)
        .unwrap()
        .edit(
            &binome_core::Actor {
                id: "h".into(),
                name: "Maître".into(),
                kind: binome_core::ActorKind::Human,
            },
            "effacée",
            |d| {
                d.get_map("elements")
                    .delete(&id)
                    .map_err(binome_core::CoreError::from)
            },
        )
        .unwrap();
    e.attendre_rien("meduse").await;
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
    let etat = e.conn_json("POST", "refaire", None).await;
    assert!(etat["reste"].as_u64().unwrap() > 0, "{etat}");
    e.etat_quand("refait", |v| v["reste"] == 0).await;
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
    assert_eq!(e.conn_json("GET", "questions", None).await, json!([]));
    e.ecrire_fichier("devis.md", "un devis");
    e.ecrire_fichier("outil.rs", "fn main() {}");
    e.attendre_ref("devis", "devis.md").await;
    e.etat_quand("tout est lu", |v| v["reste"] == 0).await;
    assert_eq!(
        e.conn_json("GET", "questions", None).await,
        json!(["Que dit devis.md ?"])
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

// --- Le sens ---------------------------------------------------------------------------

/// Deux sujets connus : les félins et la mer ; tout le reste est ailleurs.
struct FauxSens;

impl Sens for FauxSens {
    fn vecteur(&mut self, texte: &str) -> Result<Vecteur, String> {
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

/// Un projet dont le modèle de sens s'installe en écrivant `modele(..)`.
async fn env_sens(modeles: &Path) -> Env {
    let catalogue = catalogue::parse(
        &json!([{
            "id": "sens-essai", "name": "Essai", "engine": "granite", "usage": "sens",
            "languages": "fr", "license": "MIT", "page": "https://x", "why": "pour le test",
            "files": [{ "name": "m.bin", "url": "http://127.0.0.1:9/x", "size": 6,
                        "sha256": "0".repeat(64) }]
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

fn installer(modeles: &Path) {
    std::fs::create_dir_all(modeles.join("sens-essai")).unwrap();
    std::fs::write(modeles.join("sens-essai/m.bin"), b"modele").unwrap();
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
