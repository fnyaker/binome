//! Les documents de bureau (docs/fichier.md § 5) : l'image demandée à
//! l'humain, la conversion dans un conteneur ou par le `soffice` du PC, les
//! PDF gardés. Le moteur de conteneurs et LibreOffice sont des scripts.

use super::fichiers::json_de;
use super::*;

/// Le faux `soffice` du PC : il compte ses lancements.
const SOFFICE: &str = r#"#!/bin/sh
d=$(dirname "$0")
echo lance >> "$d/soffice.log"
while [ $# -gt 1 ]; do [ "$1" = --outdir ] && sortie="$2"; shift; done
mkdir -p "$sortie"
{ printf '%%PDF-1.7 pc '; cat "$1"; } > "$sortie/document.pdf"
"#;

impl Env {
    async fn document(&self, methode: &str, reste: &str) -> Value {
        let (s, corps) = self
            .code_api(methode, &format!("document{reste}"), None)
            .await;
        assert_eq!(s, 200, "{methode} {reste} : {corps}");
        json_de(&corps)
    }

    fn installer_soffice(&self) {
        let p = self.bin.path().join("soffice");
        std::fs::write(&p, SOFFICE).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn signal(&self, nom: &str, oui: bool) {
        let p = self.bin.path().join(nom);
        if oui {
            std::fs::write(p, "").unwrap();
        } else {
            std::fs::remove_file(p).unwrap();
        }
    }

    fn journal(&self, nom: &str) -> Vec<String> {
        let texte = std::fs::read_to_string(self.bin.path().join(nom)).unwrap_or_default();
        texte.lines().map(String::from).collect()
    }

    fn apercus(&self) -> Vec<String> {
        let d = self.data.path().join(&self.project).join("conversions");
        let Ok(d) = std::fs::read_dir(d) else {
            return Vec::new();
        };
        d.map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

fn etat(e: &str) -> Value {
    json!({ "etat": e, "raison": null })
}

fn est(chemin: &'static str, etat: &'static str) -> impl Fn(&Value) -> bool {
    move |v| v["type"] == "document" && v["chemin"] == chemin && v["etat"] == etat
}

#[tokio::test]
async fn a_document_is_converted_in_a_container_once_the_human_agrees() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    e.ecrire_fichier("doc/Un plan.docx", "plan");
    e.ecrire_fichier("copie.docx", "plan");
    let q = "?chemin=doc/Un%20plan.docx";
    assert_eq!(e.document("GET", q).await, etat("a-preparer"));
    assert!(
        !e.journal("moteur.log")
            .iter()
            .any(|l| l.contains(" build ")),
        "rien ne se construit sans l'humain"
    );
    let (s, texte) = e.code_api("GET", &format!("document/pdf{q}"), None).await;
    assert_eq!(s, 404);
    assert!(texte.contains("pas encore converti"), "{texte}");

    assert_eq!(
        e.document("POST", &format!("/preparer{q}")).await,
        etat("preparation")
    );
    assert_eq!(e.document("GET", q).await, etat("preparation"));
    c.expect("la préparation", est("doc/Un plan.docx", "preparation"))
        .await;
    // L'image prête, la conversion suit toute seule.
    c.expect("la conversion", est("doc/Un plan.docx", "conversion"))
        .await;
    let pret = c.expect("le PDF", est("doc/Un plan.docx", "pret")).await;
    assert_eq!(
        pret,
        json!({ "type": "document", "chemin": "doc/Un plan.docx", "etat": "pret", "raison": null })
    );
    assert_eq!(e.document("GET", q).await, etat("pret"));

    let url = format!(
        "http://{}/api/projects/{}/code/document/pdf{q}&token={TOKEN}",
        e.host, e.project
    );
    let r = http().get(&url).send().await.unwrap();
    assert_eq!(r.headers()["content-type"], "application/pdf");
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    assert_eq!(r.text().await.unwrap(), "%PDF-1.7 plan");
    let r = http()
        .get(format!("{url}&telecharger=1"))
        .header("range", "bytes=9-12")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 206);
    let joint = r.headers()["content-disposition"].to_str().unwrap();
    assert!(joint.contains("\"Un plan.pdf\""), "{joint}");
    assert_eq!(r.text().await.unwrap(), "plan");

    // Le conteneur : pas de réseau, le document seul, en lecture.
    let runs = e.engine_calls_starting("podman run");
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert!(run.contains(" --network none "), "{run}");
    assert_eq!(run.matches(" -v ").count(), 1, "{run}");
    assert!(run.contains(":/document:ro ") && !run.contains("espace-agents"));
    let coeurs = std::thread::available_parallelism().map_or(1, |n| n.get());
    for limite in [
        format!(" --label fr.binome.projet={} ", e.project),
        format!(" --cpus {} ", (coeurs / 2).max(1)),
        " --memory 4096m ".into(),
    ] {
        assert!(run.contains(&limite), "{limite} : {run}");
    }
    assert_eq!(e.journal("documents.log"), ["debut document.docx", "fin"]);
    // Le même contenu ailleurs est déjà converti ; un autre non.
    assert_eq!(e.document("GET", "?chemin=copie.docx").await, etat("pret"));
    assert_eq!(e.apercus().len(), 1);
    e.ecrire_fichier("copie.docx", "autre");
    assert_eq!(
        e.document("GET", "?chemin=copie.docx").await,
        etat("conversion")
    );
    c.expect("le second", est("copie.docx", "pret")).await;
    assert_eq!(e.apercus().len(), 2);
}

#[tokio::test]
async fn conversions_wait_their_turn_and_everyone_hears() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.signal("image", true);
    e.signal("document-lent", true);
    let mut c = e.join("Maître").await;
    for (nom, texte) in [("a.docx", "un"), ("b.docx", "un"), ("c.pptx", "deux")] {
        e.ecrire_fichier(nom, texte);
        let q = format!("?chemin={nom}");
        assert_eq!(e.document("GET", &q).await, etat("conversion"), "{nom}");
        assert_eq!(e.document("GET", &q).await, etat("conversion"), "{nom}");
    }
    e.signal("document-lent", false);
    let mut prets = Vec::new();
    while prets.len() < 3 {
        let v = c
            .expect("un PDF", |v| v["type"] == "document" && v["etat"] == "pret")
            .await;
        prets.push(v["chemin"].as_str().unwrap().to_string());
    }
    prets.sort();
    assert_eq!(prets, ["a.docx", "b.docx", "c.pptx"]);
    let journal = e.journal("documents.log");
    assert_eq!(journal.len(), 4, "a et b : une conversion ; {journal:?}");
    assert_eq!(
        (&*journal[1], &*journal[3]),
        ("fin", "fin"),
        "l'une après l'autre"
    );
}

#[tokio::test]
async fn a_failure_says_why_and_can_be_retried() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    e.ecrire_fichier("a.odt", "a");
    let (q, preparer) = ("?chemin=/projet/a.odt", "/preparer?chemin=a.odt");
    e.signal("build-casse", true);
    e.document("POST", preparer).await;
    let v = c.expect("l'échec", est("a.odt", "erreur")).await;
    assert!(
        v["raison"]
            .as_str()
            .unwrap()
            .contains("E: paquet introuvable"),
        "{v}"
    );
    assert_eq!(e.document("GET", q).await["etat"], "erreur");
    e.signal("build-casse", false);
    e.signal("document-casse", true);
    assert_eq!(e.document("POST", preparer).await, etat("preparation"));
    let v = c.expect("l'échec", est("a.odt", "erreur")).await;
    assert!(
        v["raison"].as_str().unwrap().contains("Error: illisible"),
        "{v}"
    );
    // On ne recommence pas tout seul.
    assert_eq!(e.document("GET", q).await["raison"], v["raison"]);
    assert_eq!(e.journal("documents.log").len(), 2);
    e.signal("document-casse", false);
    assert_eq!(e.document("POST", preparer).await, etat("conversion"));
    c.expect("le PDF", est("a.odt", "pret")).await;
    assert_eq!(e.document("POST", preparer).await, etat("pret"));
}

#[tokio::test]
async fn a_failure_is_remembered_whatever_happens_to_the_others() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.signal("image", true);
    e.signal("document-casse", true);
    let mut c = e.join("Maître").await;
    for nom in ["a.odt", "b.odt"] {
        e.ecrire_fichier(nom, nom);
        let q = format!("?chemin={nom}");
        assert_eq!(e.document("GET", &q).await, etat("conversion"));
        c.expect("l'échec", move |v| {
            v["type"] == "document" && v["chemin"] == nom && v["etat"] == "erreur"
        })
        .await;
    }
    // Un autre document lancé, puis relancé : « a » reste en échec.
    assert_eq!(e.document("GET", "?chemin=a.odt").await["etat"], "erreur");
    let encore = e.document("POST", "/preparer?chemin=b.odt").await;
    assert_eq!(encore, etat("conversion"));
    assert_eq!(e.document("GET", "?chemin=a.odt").await["etat"], "erreur");
}

#[tokio::test]
async fn without_containers_the_office_of_the_pc_converts() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    e.ecrire_fichier("a.rtf", "a");
    let q = "?chemin=a.rtf";
    let v = e.document("GET", q).await;
    assert_eq!(v["etat"], "erreur");
    let raison = v["raison"].as_str().unwrap();
    assert!(
        raison.contains("LibreOffice n'est pas installé"),
        "{raison}"
    );
    assert_eq!(e.document("POST", &format!("/preparer{q}")).await, v);
    e.installer_soffice();
    assert_eq!(e.document("GET", q).await, etat("conversion"));
    c.expect("le PDF", est("a.rtf", "pret")).await;
    let (_, pdf) = e.code_api("GET", &format!("document/pdf{q}"), None).await;
    assert_eq!(pdf, "%PDF-1.7 pc a");

    // Une ancienne version se montre aussi.
    let base = e.code_get("infos?chemin=a.rtf").await["empreinte"].clone();
    let put = format!("octets?chemin=a.rtf&base={}", base.as_str().unwrap());
    let r = http()
        .put(format!(
            "http://{}/api/projects/{}/code/{put}",
            e.host, e.project
        ))
        .header("x-binome-token", TOKEN)
        .body("neuf")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let id = e.code_get("versions?chemin=a.rtf").await[0]["id"].clone();
    assert_eq!(e.document("GET", q).await, etat("conversion"));
    let avant = format!("{q}&version={id}&cote=avant");
    assert_eq!(e.document("GET", &avant).await, etat("pret"));
    let (_, pdf) = e
        .code_api("GET", &format!("document/pdf{avant}"), None)
        .await;
    assert_eq!(pdf, "%PDF-1.7 pc a");
    c.expect("la nouvelle", est("a.rtf", "pret")).await;
    assert_eq!(e.journal("soffice.log").len(), 2);
}

#[tokio::test]
async fn without_an_engine_the_pc_is_not_used_instead() {
    let e = env_container(two_agents(), ContainerPref::Auto, &[]).await;
    e.installer_soffice();
    e.ecrire_fichier("a.docx", "a");
    let v = e.document("GET", "?chemin=a.docx").await;
    assert_eq!(v["etat"], "erreur");
    assert!(v["raison"].as_str().unwrap().contains("Podman"), "{v}");
    assert!(e.journal("soffice.log").is_empty());
}

#[tokio::test]
async fn only_office_documents_are_converted() {
    let e = env(two_agents()).await;
    e.installer_soffice();
    e.ecrire_fichier("a.pdf", "%PDF");
    e.ecrire_fichier(".git/a.docx", "x");
    std::os::unix::fs::symlink("/etc", e.travail().join("etc")).unwrap();
    // 50 Mio passent, un octet de plus non ; un gros se lit deux fois pareil.
    let mut gros = vec![b'a'; 50 * 1024 * 1024];
    e.ecrire_fichier("gros.docx", &gros);
    gros.push(b'a');
    e.ecrire_fichier("trop.docx", &gros);
    for (chemin, statut) in [
        ("a.pdf", 400),
        ("absent.docx", 404),
        (".git/a.docx", 403),
        ("etc/a.docx", 403),
        ("../a.docx", 400),
        ("trop.docx", 413),
    ] {
        for (m, op) in [("GET", ""), ("POST", "/preparer"), ("GET", "/pdf")] {
            let url = format!("document{op}?chemin={chemin}");
            let (s, texte) = e.code_api(m, &url, None).await;
            assert_eq!(s, statut, "{m} {url} : {texte}");
        }
    }
    assert!(e.journal("soffice.log").is_empty());
    let mut c = e.join("Maître").await;
    let q = "?chemin=gros.docx";
    assert_eq!(e.document("GET", q).await, etat("conversion"));
    c.expect("le gros", est("gros.docx", "pret")).await;
    assert_eq!(e.document("GET", q).await, etat("pret"));
}
