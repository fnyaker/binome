//! Le contenu livré suit la langue de Binome. À part : la langue vaut pour tout
//! le processus.

use binome_core::{bus, modeles, projets};

#[test]
fn shipped_content_follows_the_language() {
    let lu = || {
        (
            modeles::livres()
                .iter()
                .find(|m| m.id == "tableau")
                .unwrap()
                .nom
                .clone(),
            projets::livres()[0].nom.clone(),
            bus::types()[0].role.clone(),
            bus::guide().lines().next().unwrap().to_string(),
        )
    };
    let francais = lu();
    assert_eq!(francais.0, "Tableau");
    assert!(binome_langue::choisir("en"));
    let anglais = lu();
    assert_eq!(anglais.0, "Table");
    assert_eq!(anglais.1, "Software");
    assert_eq!(anglais.2, "a single value: slider, button, sensor, setting");
    assert_eq!(anglais.3, "# Making cards talk to each other");
    assert!(binome_langue::choisir("fr"));
    assert_eq!(lu(), francais);
}
