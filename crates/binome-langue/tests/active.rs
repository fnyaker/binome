//! La langue choisie vaut pour tout le processus : un essai à elle seule.

use binome_langue::{accorde, choisir, dire, langue, traduit};

#[test]
fn les_textes_se_cherchent_dans_la_langue_choisie() {
    let mots = "Essai : {n} mot de {nom}";
    let lus = || (traduit("Essai : simple"), [1, 2].map(|n| accorde(mots, n)));
    assert_eq!(lus(), (None, [None, None]));
    assert!(choisir("en") && !choisir("de"));
    assert_eq!(langue().nom, "English");
    assert_eq!(dire("Essai : simple"), "Trial: simple");
    let accordes = ["Trial: {n} word from {nom}", "Trial: {n} words from {nom}"];
    assert_eq!(lus(), (Some("Trial: simple"), accordes.map(Some)));
}
