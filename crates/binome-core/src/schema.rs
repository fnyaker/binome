//! Schéma du document Loro d'un projet.
//!
//! ```text
//! meta       : Map { name, schema }
//! sections   : Map<id, Map { name, order }>
//! documents  : Map<id, Map { title, section, order, body: Text }>
//! canvases   : Map<id, Map { name, parent: id | null, cardNetwork? }>
//! elements   : Map<id, Map { canvas, kind, x, y, w, h, text: Text, target?,
//!              cadre?, (cadre) plie?,
//!              (carte) html: Text, css: Text, js: Text, manifeste, etat: Map,
//!              createur?, reseauAccorde?, reseauRefuse?,
//!              backendAccorde?, backendRefuse?, fichiersConfies?, couleursPropres?,
//!              modele?, parametres? }>
//! modeles    : Map<id, modèle de carte du projet> (voir `docs/modeles.md`)
//! modeleDeProjet : Map { id, nom, version, options, autres? }
//!              (voir `docs/modeles-de-projet.md` § 3)
//! observations : Map<id, Map { agent, agentName, element? | canvas?, action,
//!                instruction?, base?, delayMs? }>
//! memoire    : Map<id, Map { titre, texte, auteur, quand, epingle }>
//!              (voir `docs/connaissances.md` § 4)
//! signets    : Map<id, Map { nom, canevas, x, y, w, h, ordre }>
//!              (écrits par l'interface seulement, voir `docs/reperes.md` § 2)
//! ```
//!
//! L'interface TypeScript (`web/src/schema.ts`) suit exactement ces noms.

/// Version du schéma, incrémentée à chaque changement incompatible.
pub const SCHEMA_VERSION: i64 = 1;

pub const META: &str = "meta";
pub const SECTIONS: &str = "sections";
pub const DOCUMENTS: &str = "documents";
pub const CANVASES: &str = "canvases";
pub const ELEMENTS: &str = "elements";
/// Les observations des agents (voir `docs/notifier.md`).
pub const OBSERVATIONS: &str = "observations";

/// Les modèles de cartes du projet (voir `docs/modeles.md`).
pub const MODELES: &str = "modeles";

/// Le modèle de projet et les options que le projet a reçus (voir
/// `docs/modeles-de-projet.md` § 3) ; absent d'un projet vierge.
pub const MODELE_DE_PROJET: &str = "modeleDeProjet";

/// La mémoire du projet (voir `docs/connaissances.md` § 4).
pub const MEMOIRE: &str = "memoire";

/// Identifiant du canevas principal, créé avec chaque projet.
pub const ROOT_CANVAS: &str = "root";

/// Types d'éléments connus du jalon M0. Les jalons suivants en ajoutent
/// (widget, affirmation, débat, décision…).
pub mod kind {
    pub const NOTE: &str = "note";
    pub const PORTAL: &str = "portal";
    /// Une carte HTML/JS (voir `docs/cartes.md`).
    pub const CARTE: &str = "carte";
    /// Un cadre, qui groupe des éléments (voir `docs/reperes.md` § 3).
    pub const CADRE: &str = "cadre";
}
