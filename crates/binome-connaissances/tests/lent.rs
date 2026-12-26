//! Le vrai modèle, à la main :
//! `BINOME_MODELE_SENS=<dossier> cargo test -p binome-connaissances --release --test lent -- --ignored --nocapture`
#![cfg(feature = "granite")]

use binome_connaissances::granite::Granite;
use binome_connaissances::index::{Demande, Index, Source};
use binome_connaissances::{decoupe, sens::Sens};

/// Des questions qui ne reprennent pas les mots de ce qu'elles cherchent.
const QUESTIONS: [(&str, &str); 6] = [
    (
        "où est la limite de température ?",
        "Le moteur chauffe au-delà de 80 °C après dix minutes de marche à pleine charge.",
    ),
    (
        "comment supprime-t-on un conteneur ?",
        "fn retirer_conteneur(nom: &str) { Command::new(\"podman\").args([\"rm\", \"-f\", nom]); }",
    ),
    (
        "à quelle fréquence les projets sont-ils sauvegardés ?",
        "# Copies\nChaque projet modifié est copié toutes les 24 heures dans ~/Binome.",
    ),
    (
        "somme de contrôle",
        "def compute_checksum(data: bytes) -> int:\n    return sum(data) & 0xFFFF",
    ),
    (
        "quelle base de données a-t-on choisie ?",
        "Décision : on garde SQLite plutôt que Postgres, pour ne rien installer.",
    ),
    (
        "autonomie de la batterie",
        "The battery lasts four hours when the radio is off.",
    ),
];

#[test]
#[ignore = "demande le vrai modèle (200 Mo)"]
fn the_real_model_finds_what_is_meant() {
    let dossier = std::env::var("BINOME_MODELE_SENS").expect("BINOME_MODELE_SENS");
    let mut m = Granite::charger(dossier.as_ref()).unwrap();
    let d = tempfile::tempdir().unwrap();
    let index = Index::ouvrir(d.path()).unwrap();
    for (i, (_, t)) in QUESTIONS.iter().enumerate() {
        let s = Source {
            cle: i.to_string(),
            genre: "fichier".into(),
            portee: "tous".into(),
            titre: String::new(),
            donnees: String::new(),
            passages: decoupe::simple(t),
        };
        index.poser(&s).unwrap();
    }
    let debut = std::time::Instant::now();
    let sens: Vec<_> = index
        .sans_vecteur(100)
        .unwrap()
        .into_iter()
        .map(|(id, t)| (id, m.vecteur(&t).unwrap()))
        .collect();
    index.poser_vecteurs(&sens).unwrap();
    println!("6 passages en {:?}", debut.elapsed());
    let portees = ["tous".to_string()];
    let mut justes = 0;
    for (i, (question, _)) in QUESTIONS.iter().enumerate() {
        let v = m.vecteur(question).unwrap();
        let d = Demande {
            question,
            portees: &portees,
            vecteur: Some(&v),
            limite: 3,
            ..Default::default()
        };
        let cles: Vec<_> = index
            .chercher(&d)
            .unwrap()
            .into_iter()
            .map(|t| t.cle)
            .collect();
        println!("{question} : {cles:?}");
        justes += usize::from(cles.first() == Some(&i.to_string()));
    }
    assert!(justes >= 5, "{justes} sur 6");
    // Un texte plus long que ce que le modèle lit ne casse rien.
    m.vecteur(&"mot ".repeat(3000)).unwrap();
}
