//! Un module livré est bien celui de sa source. Le vérifier vraiment demanderait
//! de le recompiler : on compare des empreintes, écrites par la commande qui l'a
//! fait (`examples/modules-livres.rs`).

#[path = "../examples/modules-livres.rs"]
#[allow(dead_code)]
mod outil;

use binome_core::modeles::livres;

#[test]
fn a_shipped_module_was_built_from_its_present_source() {
    for modele in outil::MODELES {
        let ici = outil::dossier(modele);
        let module = std::fs::read(ici.join("carte.wasm")).unwrap();
        assert_eq!(
            std::fs::read_to_string(ici.join("carte.empreinte")).unwrap(),
            outil::empreintes(modele, &module),
            "« {modele} » a changé : refais son module avec `cargo run -p binome-core --example modules-livres`"
        );
    }
    let avec: Vec<&str> = livres()
        .iter()
        .filter(|m| !m.rust.is_empty())
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(avec, outil::MODELES);
}
