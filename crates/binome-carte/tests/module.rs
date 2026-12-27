//! Un module tel que l'humain ou l'agent l'écrit, appelé comme la page le fait.

use binome::{Json, bus, essai, etat, fichiers, objet};

fn doubler(e: Json) -> Vec<f64> {
    e["valeurs"].nombres().iter().map(|v| v * 2.0).collect()
}
fn petits(_: Json) -> Vec<f32> {
    vec![0.5]
}
fn octets(_: Json) -> Vec<u8> {
    vec![1, 255]
}
fn dire(e: Json) -> Json {
    objet! { "recu" => e, "ok" => true }
}
fn rien(_: Json) {}

binome::exporter!(doubler, petits, octets, dire, rien);

/// Ce que fait la page : écrire le nom et l'argument, appeler, lire.
fn appeler(nom: &str, argument: &str) -> (u32, Vec<u8>) {
    let texte = format!("{nom}{argument}");
    let place = binome_place(texte.len());
    // SAFETY: la place fait la longueur du texte.
    unsafe { std::ptr::copy_nonoverlapping(texte.as_ptr(), place, texte.len()) };
    let sorte = binome_appeler(nom.len());
    (sorte, lue())
}

fn lue() -> Vec<u8> {
    // SAFETY: l'adresse et la longueur sont celles de la même place.
    unsafe { std::slice::from_raw_parts(binome_adresse(), binome_longueur()) }.to_vec()
}

#[test]
fn a_page_calls_the_exported_functions_by_name() {
    let (sorte, o) = appeler("doubler", r#"{"valeurs":[1,"x",2.5]}"#);
    let lus: Vec<f64> = o
        .chunks(8)
        .map(|c| f64::from_le_bytes(c.try_into().unwrap()))
        .collect();
    assert_eq!((sorte, lus), (1, vec![2.0, 5.0]));
    assert_eq!(
        appeler("petits", "null"),
        (2, 0.5f32.to_le_bytes().to_vec())
    );
    assert_eq!(appeler("octets", "null"), (3, vec![1, 255]));
    let (sorte, o) = appeler("dire", "[1]");
    assert_eq!((sorte, &*o), (0, &br#"{"recu":[1],"ok":true}"#[..]));
    assert_eq!(appeler("rien", "1"), (0, b"null".to_vec()));
}

#[test]
fn an_unknown_function_and_a_broken_argument_are_told_apart() {
    assert_eq!(appeler("absente", "null").0, 4);
    assert_eq!(appeler("doubler", "{").0, 5);
    // Un nom plus long que la place ne sort pas de la mémoire.
    binome_place(1);
    assert_eq!(binome_appeler(99), 4);
    binome_noms();
    assert_eq!(
        lue(),
        br#"["doubler","petits","octets","dire","rien"]"#.to_vec()
    );
}

#[test]
fn the_module_asks_the_page_through_one_door() {
    essai::repondre("[1,2]");
    assert_eq!(etat::lire("points").nombres(), [1.0, 2.0]);
    essai::repondre("");
    assert!(binome::parametre("pas").est_rien());
    essai::repondre("{");
    assert!(binome::parametre("abime").est_rien());
    etat::ecrire("t", 3);
    etat::ecrire("t", ());
    bus::emettre("a/b", "x");
    bus::ecouter("a/b", "dire");
    fichiers::lire("n.txt", "dire");
    fichiers::ecrire("n.txt", "é", "rien");
    binome::journal(format_args!("{} pas", 3));
    let faites = essai::demandes();
    let faites: Vec<(u32, &str, &str)> = faites.iter().map(|(d, a, b)| (*d, &**a, &**b)).collect();
    assert_eq!(
        faites,
        [
            (2, "points", ""),
            (4, "pas", ""),
            (4, "abime", ""),
            (3, "t", "3"),
            (3, "t", "null"),
            (5, "a/b", "\"x\""),
            (6, "a/b", "dire"),
            (7, "n.txt", "dire"),
            (8, "n.txt", "[\"é\",\"rien\"]"),
            (0, "3 pas", ""),
        ]
    );
    assert!(essai::demandes().is_empty());
}
