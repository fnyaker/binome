//! Les macros, dans les deux langues. Un seul test : la langue vaut pour tout
//! le processus.

use binome_langue::{choisir, dire, texte, tr, trn};

const AIDE: &str = texte!("Annuler||bouton");

#[test]
fn les_textes_suivent_la_langue() {
    let (nom, taille, max) = ("a.md", 1.25_f64, 3);
    let textes = || {
        [
            dire(AIDE).to_string(),
            tr!("Rien à lire.").to_string(),
            tr!("« {nom} » pèse {taille:.1} Mo, sur {} Mo {{max}}.", max),
            tr!("Au plus {max} : {}.", nom.len(), max = max + 1),
            trn!(0, "Un fichier de {nom}", "{n} fichiers de {nom}"),
            trn!(
                vec![1, 2].len(),
                "Un fichier de {nom}",
                "{n} fichiers de {nom}",
                nom = "x"
            ),
        ]
    };
    assert_eq!(
        textes(),
        [
            "Annuler",
            "Rien à lire.",
            "« a.md » pèse 1.2 Mo, sur 3 Mo {max}.",
            "Au plus 4 : 4.",
            "Un fichier de a.md",
            "2 fichiers de x",
        ]
    );
    // Les traductions de cet essai sont dans `langues/en.json` sous « Essai ».
    assert!(choisir("en"));
    let essai = [
        trn!(1, "Essai : {n} mot de {nom}", "Essai : {n} mots de {nom}"),
        trn!(2, "Essai : {n} mot de {nom}", "Essai : {n} mots de {nom}"),
        tr!("Essai : {} avant {nom:?}", 1),
        tr!("Essai : jamais traduit").to_string(),
        dire(texte!("Essai : simple")).to_string(),
    ];
    assert!(choisir("fr"));
    assert_eq!(
        essai,
        [
            "Trial: 1 word from a.md",
            "Trial: 2 words from a.md",
            "Trial: \"a.md\" after 1",
            "Essai : jamais traduit",
            "Trial: simple",
        ]
    );
}

#[test]
fn les_valeurs_s_ecrivent_comme_avec_format() {
    let n = 3;
    // Une comparaison n'est pas une valeur nommée ; une virgule peut finir.
    assert_eq!(tr!("Trois : {}", n == 3), "Trois : true");
    assert_eq!(tr!("{} puis {x}", n, x = 1,), "3 puis 1");
    let appel = |v: usize| v;
    assert_eq!(tr!("{}", appel(n)), "3");
}
