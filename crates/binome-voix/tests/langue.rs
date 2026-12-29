//! La langue choisie vaut pour tout le processus : un essai à elle seule.

use binome_voix::catalogue::dire;

#[test]
fn le_catalogue_se_lit_dans_la_langue_choisie() {
    assert_eq!(dire("Pour un petit PC."), "Pour un petit PC.");
    assert!(binome_langue::choisir("en"));
    assert_eq!(dire("Pour un petit PC."), "For a small PC.");
    assert_eq!(dire("Sans traduction"), "Sans traduction");
}
