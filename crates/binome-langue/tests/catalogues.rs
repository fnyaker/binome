//! Les catalogues suivent le code (docs/langues.md) : même contrôle que
//! `cargo run -q -p binome-langue --example textes -- verifier`.

#[path = "../outil/mod.rs"]
mod outil;

#[test]
fn chaque_texte_est_traduit_et_aucun_nouveau_n_est_en_dur() {
    let fautes = outil::catalogue::verifier().unwrap();
    assert!(fautes.is_empty(), "\n{}\n", fautes.join("\n"));
}
