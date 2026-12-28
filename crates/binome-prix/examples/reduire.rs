//! Refait le tarif livré, `donnees/tarifs.json`, depuis un `api.json` déjà
//! téléchargé, et le jour où il l'a été :
//!
//! ```sh
//! curl -o /tmp/api.json https://models.dev/api.json
//! cargo run -p binome-prix --example reduire -- /tmp/api.json 2026-12-28
//! ```

use std::path::Path;

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(source), Some(date)) = (args.next(), args.next()) else {
        eprintln!("usage : reduire <api.json> <AAAA-MM-JJ>");
        std::process::exit(2);
    };
    let json = std::fs::read_to_string(&source).expect("api.json illisible");
    let reduit = binome_prix::reduire(&json, &date).expect("aucun prix dans ce fichier");
    let cible = Path::new(env!("CARGO_MANIFEST_DIR")).join("donnees/tarifs.json");
    std::fs::write(&cible, &reduit).expect("tarif non écrit");
    println!("{} : {} octets", cible.display(), reduit.len());
}
