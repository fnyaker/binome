//! Les services du projet dans un flux (docs/services.md § 5) : fabriquer leurs
//! images, les lancer, demander l'avis de l'humain sur ce qu'ils montrent.

use super::*;
use crate::graphique::{COMPOSE, conteneurs};

const DEPLOYER: &str = "deployer-puis-demander-l-avis";

fn attend(r: &Value) -> bool {
    r["demandes"].as_array().is_some_and(|d| !d.is_empty())
}

/// L'étape qui attend, et ce qu'elle demande.
fn question(r: &Value) -> (String, Value) {
    let d = r["demandes"][0].clone();
    (d["etape"].as_str().unwrap().to_string(), d)
}

#[tokio::test]
async fn images_are_built_then_services_run_then_the_human_judges() {
    let e = conteneurs().await;
    e.services(COMPOSE);
    let flux = livres::livre(DEPLOYER, &[("Correction", "vu")]);
    let id = e.flux(flux);
    let x = e.lancer(&id, json!({})).await;
    // Rien ne se fabrique ni ne part sans que l'humain l'ait lu.
    let r = e.recit_ou(&x, "accord", attend).await;
    let (etape, d) = question(&r);
    assert_eq!(
        (&d["titre"], &d["genre"]),
        (&json!("Images"), &json!("validation"))
    );
    let texte = d["texte"].as_str().unwrap();
    assert!(
        texte.starts_with(
            "Lancer « services » ?\n\nServices : base (postgres:17), site (fabriqué ici)."
        ),
        "{texte}"
    );
    assert_eq!(e.faux("fabriques"), "");
    e.repondre(&x, &etape, json!({ "accepte": true })).await;

    // Le même fichier ne se redemande pas ; vient la question sur l'aperçu.
    let r = e
        .recit_ou(&x, "avis", |r| {
            attend(r) && r["demandes"][0]["titre"] == "Avis"
        })
        .await;
    assert_eq!(e.faux("fabriques"), "site\n");
    let images = passage(&r, "Images");
    assert_eq!(
        images["sortie"],
        json!({ "recette": "services", "images": ["site"] })
    );
    assert_eq!(images["etat"], "finie");
    let lances = passage(&r, "Déployer")["sortie"].clone();
    assert_eq!(
        (
            &lances["recette"],
            &lances["adresse"],
            &lances["services"][1]["etat"]
        ),
        (&json!("services"), &json!(""), &json!("running")),
        "{lances}"
    );
    let (etape, d) = question(&r);
    assert_eq!(d["apercu"], "services");
    let cartes = |e: &Env| {
        e.salle().read(|doc| {
            ops::elements_of(doc, "root")
                .iter()
                .filter_map(|id| binome_core::cartes::lire(doc, id).ok())
                .filter(|c| c.manifeste.apercu.as_deref() == Some("services"))
                .count()
        })
    };
    assert_eq!(cartes(&e), 1, "la carte Aperçu est posée");

    // Refusé : un agent corrige, et tout recommence, sans une autre carte.
    let non = json!({ "accepte": false, "commentaire": "Plus grand" });
    e.repondre(&x, &etape, non).await;
    let r = e
        .recit_ou(&x, "second avis", |r| {
            attend(r) && passage(r, "Avis")["fois"] == 2
        })
        .await;
    assert_eq!(passage(&r, "Correction")["sortie"], "vu");
    assert_eq!(cartes(&e), 1);
    e.repondre(&x, &question(&r).0, json!({ "accepte": true }))
        .await;
    let r = e.fini(&x).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    assert!(
        e.faux("services").contains("running"),
        "ils restent en marche"
    );
}

fn seule(langage: &str, code: &str) -> Value {
    let pas = json!({ "langage": langage, "code": code });
    suite(
        "S",
        json!({}),
        vec![etape("Pas", "script", pas), resultat("{{ pas.sortie }}")],
    )
}

#[tokio::test]
async fn services_refused_by_the_human_do_not_start() {
    let e = conteneurs().await;
    e.services(COMPOSE);
    // Une étape « Recettes » demande aussi.
    for (langage, code) in [
        ("services", ""),
        ("image", "services"),
        ("recette", "services"),
    ] {
        let id = e.flux(seule(langage, code));
        let x = e.lancer(&id, json!({})).await;
        let r = e.recit_ou(&x, "accord", attend).await;
        let non = json!({ "accepte": false, "commentaire": "Pas ce soir" });
        e.repondre(&x, &question(&r).0, non).await;
        let r = e.fini(&x).await;
        assert_eq!(r["etat"], "echouee", "{r}");
        assert_eq!(
            r["erreur"], "« Pas » : Tu as refusé de lancer « services » : Pas ce soir",
            "{langage}"
        );
    }
    assert_eq!(e.faux("services") + &e.faux("fabriques"), "");
}

#[tokio::test]
async fn a_file_changed_while_the_human_reads_is_not_launched() {
    let e = conteneurs().await;
    e.services(COMPOSE);
    let id = e.flux(seule("services", ""));
    let x = e.lancer(&id, json!({})).await;
    let r = e.recit_ou(&x, "accord", attend).await;
    e.ecrire_fichier(
        "compose.yaml",
        &COMPOSE.replace("postgres:17", "postgres:18"),
    );
    e.repondre(&x, &question(&r).0, json!({ "accepte": true }))
        .await;
    let r = e.fini(&x).await;
    let dit = r["erreur"].as_str().unwrap();
    assert!(
        dit.ends_with("compose.yaml a changé entre-temps : relance le flux."),
        "{dit}"
    );
    assert_eq!(e.faux("services"), "");
}

#[tokio::test]
async fn what_cannot_run_is_said_without_asking() {
    let e = conteneurs().await;
    e.services("services: { a: { image: x, privileged: true } }");
    let r = e.mener(seule("services", ""), json!({})).await;
    let dit = r["erreur"].as_str().unwrap();
    assert!(dit.contains("Binome ne lance pas compose.yaml"), "{dit}");
    // Rien à fabriquer : rien à demander non plus.
    e.services("services: { a: { image: x, ports: ['80'] } }");
    let r = e.mener(seule("image", ""), json!({})).await;
    assert_eq!(
        r["sortie"],
        json!({ "recette": "services", "images": [] }),
        "{r}"
    );
    // Publier ne part jamais d'un flux, même par un fichier Compose.
    e.recettes(json!({ "deployer": { "compose": "compose.yaml" } }));
    for langage in ["services", "image"] {
        let r = e.mener(seule(langage, ""), json!({})).await;
        let dit = r["erreur"].as_str().unwrap();
        assert!(dit.contains("ne se lance pas depuis un flux"), "{dit}");
    }
    // Un avis sur ce qui ne tourne pas.
    let avis = json!({ "texte": "Bon ?", "apercu": "montrer" });
    let f = suite("A", json!({}), vec![etape("Avis", "validation", avis)]);
    let r = e.mener(f, json!({})).await;
    let dit = r["erreur"].as_str().unwrap();
    assert!(
        dit.contains("Aucune application ne répond : lance d'abord la recette « montrer »."),
        "{dit}"
    );
}

#[tokio::test]
async fn a_build_that_fails_says_why_and_a_published_port_is_the_address() {
    let e = conteneurs().await;
    e.services(&COMPOSE.replace("build: .", "build: { context: ., target: casse }"));
    let id = e.flux(seule("image", ""));
    let x = e.lancer(&id, json!({})).await;
    let r = e.recit_ou(&x, "accord", attend).await;
    e.repondre(&x, &question(&r).0, json!({ "accepte": true }))
        .await;
    let r = e.fini(&x).await;
    let dit = r["erreur"].as_str().unwrap();
    assert!(
        dit.contains("La fabrication a fini avec le code 1.") && dit.contains("COPY : introuvable"),
        "{dit}"
    );

    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    e.services(&COMPOSE.replace("'8000'", &format!("'{port}:8000'")));
    let id = e.flux(seule("services", "services"));
    let x = e.lancer(&id, json!({})).await;
    let r = e.recit_ou(&x, "accord", attend).await;
    e.repondre(&x, &question(&r).0, json!({ "accepte": true }))
        .await;
    let r = e.fini(&x).await;
    assert_eq!(
        r["sortie"]["adresse"],
        format!("http://127.0.0.1:{port}"),
        "{r}"
    );
    // Déjà acceptés et en marche tels quels : un autre passage ne demande rien.
    let x = e.lancer(&id, json!({})).await;
    assert_eq!(e.fini(&x).await["etat"], "reussie");
}
