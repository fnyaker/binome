//! Refait les modules WASM des modèles livrés (voir `docs/rust.md` § 7) :
//!
//! ```sh
//! rustup target add wasm32-unknown-unknown
//! cargo run -p binome-core --example modules-livres
//! ```
//!
//! À côté de chaque `carte.wasm`, `carte.empreinte` dit de quoi il a été fait :
//! `tests/modules_livres.rs` échoue si la source a changé depuis.

use std::path::{Path, PathBuf};
use std::process::Command;

use binome_core::rust::{Sorte, cargo_toml, fichiers};
use sha2::{Digest, Sha256};

/// Les modèles livrés qui ont un module.
pub const MODELES: [&str; 2] = ["thermique", "rust"];

pub fn dossier(modele: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("livres")
        .join(modele)
}

/// Le projet Cargo que Binome compile pour ce modèle.
fn projet(modele: &str) -> Vec<(String, String)> {
    let source = std::fs::read_to_string(dossier(modele).join("carte.rs")).expect("carte.rs");
    let cargo = cargo_toml(Sorte::Carte, &[], &[]).expect("sans crate, rien à refuser");
    fichiers(Sorte::Carte, &cargo, &source)
}

/// L'empreinte de tout ce qui se compile, puis celle du module.
pub fn empreintes(modele: &str, module: &[u8]) -> String {
    let hex = |h: Sha256| -> String { h.finalize().iter().map(|o| format!("{o:02x}")).collect() };
    let mut source = Sha256::new();
    for (nom, texte) in projet(modele) {
        source.update(format!("{nom}\0{}\0{texte}", texte.len()));
    }
    format!(
        "source {}\nmodule {}\n",
        hex(source),
        hex(Sha256::new_with_prefix(module))
    )
}

fn main() {
    for modele in MODELES {
        let ici = std::env::temp_dir().join(format!("binome-module-{modele}"));
        let _ = std::fs::remove_dir_all(&ici);
        for (nom, texte) in projet(modele) {
            let f = ici.join(nom);
            std::fs::create_dir_all(f.parent().expect("un dossier")).expect("dossier créé");
            std::fs::write(f, texte).expect("source écrite");
        }
        let cible = "wasm32-unknown-unknown";
        let fini = Command::new("cargo")
            .args(["build", "--release", "--offline", "--target", cible])
            .env("CARGO_TARGET_DIR", ici.join("cible"))
            .current_dir(&ici)
            .status()
            .expect("cargo se lance");
        assert!(fini.success(), "{modele} ne se compile pas");
        let fait = ici.join("cible").join(cible).join("release/module.wasm");
        let module = std::fs::read(fait).expect("module compilé");
        std::fs::write(dossier(modele).join("carte.wasm"), &module).expect("module rangé");
        let dit = empreintes(modele, &module);
        std::fs::write(dossier(modele).join("carte.empreinte"), dit).expect("empreinte rangée");
        let _ = std::fs::remove_dir_all(&ici);
        println!("{modele} : {} Kio", module.len() / 1024);
    }
}
