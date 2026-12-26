//! Les modèles de projet livrés avec Binome, dans `crates/binome-core/projets/`.

use std::sync::OnceLock;

use super::ModeleDeProjet;

const SOURCES: [&str; 4] = [
    include_str!("../../projets/logiciel.json"),
    include_str!("../../projets/hardware.json"),
    include_str!("../../projets/jeu-video.json"),
    include_str!("../../projets/apprentissage.json"),
];

/// Les modèles livrés, dans l'ordre où on les propose.
pub fn livres() -> &'static [ModeleDeProjet] {
    static LIVRES: OnceLock<Vec<ModeleDeProjet>> = OnceLock::new();
    LIVRES.get_or_init(|| {
        SOURCES
            .iter()
            .filter_map(|s| ModeleDeProjet::lire(&serde_json::from_str(s).ok()?).ok())
            .collect()
    })
}
