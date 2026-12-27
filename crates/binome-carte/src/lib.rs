//! Ce qu'un module Rust appelle dans Binome (voir `docs/rust.md`).
//!
//! Dans une carte, le module rend des fonctions à la page :
//!
//! ```ignore
//! use binome::Json;
//!
//! fn doubler(entree: Json) -> Vec<f64> {
//!     entree["valeurs"].nombres().iter().map(|v| v * 2.0).collect()
//! }
//!
//! binome::exporter!(doubler);
//! ```
//!
//! La page fait alors `const m = await binome.rust(); m.doubler({ valeurs: [1, 2] })`.
//! Dans une étape de flux, un programme lit [`entree`] et rend avec [`rendre`].

mod json;

use std::cell::RefCell;

pub use json::Json;

thread_local! {
    /// Ce qui passe d'un côté à l'autre : la page y écrit, le module aussi.
    static ECHANGE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Ce que le module demande à la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum Demande {
    Journal = 0,
    /// Seul un module dans sa page en a une.
    #[cfg(target_arch = "wasm32")]
    Panique = 1,
    LireEtat = 2,
    EcrireEtat = 3,
    Parametre = 4,
    Emettre = 5,
    Ecouter = 6,
    LireFichier = 7,
    EcrireFichier = 8,
}

// Les tests tournent sur le PC, qui ne compile pas cette version.
#[cfg(target_arch = "wasm32")]
#[cfg_attr(any(), mutants::skip)]
fn hote(d: Demande, a: &str, b: &str) -> u32 {
    #[link(wasm_import_module = "binome")]
    unsafe extern "C" {
        fn demander(d: u32, a: *const u8, la: usize, b: *const u8, lb: usize) -> u32;
    }
    // SAFETY: la page ne lit que ces deux textes, le temps de l'appel.
    unsafe { demander(d as u32, a.as_ptr(), a.len(), b.as_ptr(), b.len()) }
}

/// Hors d'une page (tests sur le PC), les demandes sont retenues et l'état
/// est vide.
#[cfg(not(target_arch = "wasm32"))]
fn hote(d: Demande, a: &str, b: &str) -> u32 {
    essai::noter(d as u32, a, b)
}

/// Pour essayer un module sur le PC, sans page.
#[cfg(not(target_arch = "wasm32"))]
pub mod essai {
    use super::{ECHANGE, RefCell};

    thread_local! {
        static DEMANDES: RefCell<Vec<(u32, String, String)>> = const { RefCell::new(Vec::new()) };
        static REPONSE: RefCell<String> = const { RefCell::new(String::new()) };
    }

    pub(super) fn noter(d: u32, a: &str, b: &str) -> u32 {
        DEMANDES.with_borrow_mut(|l| l.push((d, a.into(), b.into())));
        let r = REPONSE.with_borrow(|r| r.clone().into_bytes());
        let n = r.len() as u32;
        // Comme la page : sans réponse, la place n'est pas touchée.
        if n > 0 {
            ECHANGE.set(r);
        }
        n
    }

    /// Ce que la page répondra aux prochaines demandes (du JSON).
    pub fn repondre(json: &str) {
        REPONSE.set(json.into());
    }

    /// Les demandes faites à la page depuis la dernière fois.
    pub fn demandes() -> Vec<(u32, String, String)> {
        DEMANDES.take()
    }
}

/// Une demande dont la réponse est une valeur JSON.
fn lire(d: Demande, a: &str) -> Json {
    match hote(d, a, "") {
        0 => Json::Rien,
        _ => {
            let octets = ECHANGE.take();
            let texte = std::str::from_utf8(&octets).unwrap_or_default();
            Json::lire(texte).unwrap_or_default()
        }
    }
}

/// Écrit une ligne dans la console de la page.
pub fn journal(message: impl std::fmt::Display) {
    hote(Demande::Journal, &message.to_string(), "");
}

/// Un paramètre de la carte (docs/modeles.md) ; `Json::Rien` s'il manque.
pub fn parametre(nom: &str) -> Json {
    lire(Demande::Parametre, nom)
}

/// L'état partagé de la carte.
pub mod etat {
    use super::{Demande, Json, hote};

    /// La valeur d'une clé ; `Json::Rien` si elle manque.
    pub fn lire(cle: &str) -> Json {
        super::lire(Demande::LireEtat, cle)
    }

    /// Écrit une clé (`Json::Rien` l'efface).
    pub fn ecrire(cle: &str, valeur: impl Into<Json>) {
        hote(Demande::EcrireEtat, cle, &valeur.into().to_string());
    }
}

/// Le bus des cartes : les sujets du manifeste.
pub mod bus {
    use super::{Demande, Json, hote};

    pub fn emettre(sujet: &str, donnees: impl Into<Json>) {
        hote(Demande::Emettre, sujet, &donnees.into().to_string());
    }

    /// Chaque événement du sujet appelle la fonction exportée `fonction`,
    /// avec l'événement (`{ sujet, donnees, … }`).
    pub fn ecouter(sujet: &str, fonction: &str) {
        hote(Demande::Ecouter, sujet, fonction);
    }
}

/// Les fichiers du manifeste (`fichiers`, `fichiersEcrits`).
pub mod fichiers {
    use super::{Demande, Json, hote};

    /// Lit un fichier de texte, puis appelle la fonction exportée `fonction`
    /// avec `{ chemin, contenu }`, ou `{ chemin, erreur }`.
    pub fn lire(chemin: &str, fonction: &str) {
        hote(Demande::LireFichier, chemin, fonction);
    }

    /// Écrit un fichier, puis appelle `fonction` avec `{ chemin }`, ou
    /// `{ chemin, erreur }`.
    pub fn ecrire(chemin: &str, contenu: &str, fonction: &str) {
        let reste = Json::Liste(vec![contenu.into(), fonction.into()]);
        hote(Demande::EcrireFichier, chemin, &reste.to_string());
    }
}

/// Ce que reçoit une étape de flux : son entrée, lue une fois.
pub fn entree() -> Json {
    let mut texte = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut texte);
    // Un texte simple reste un texte.
    Json::lire(&texte).unwrap_or(Json::Texte(texte))
}

/// Rend le résultat d'une étape de flux.
pub fn rendre(valeur: impl Into<Json>) {
    println!("{}", valeur.into());
}

/// Ce qu'une fonction exportée peut rendre : du JSON (et ce qui en devient),
/// ou un tableau de nombres, qui passe sans être écrit en texte.
pub trait Rendu {
    #[doc(hidden)]
    fn en_octets(self) -> (u32, Vec<u8>);
}

macro_rules! rendu_json {
    ($($t:ty),*) => {$(
        impl Rendu for $t {
            fn en_octets(self) -> (u32, Vec<u8>) {
                (0, Json::from(self).to_string().into_bytes())
            }
        }
    )*};
}
rendu_json!(Json, (), bool, f64, f32, i32, u32, usize, String, &str);

impl Rendu for Vec<f64> {
    fn en_octets(self) -> (u32, Vec<u8>) {
        (1, self.iter().flat_map(|v| v.to_le_bytes()).collect())
    }
}

impl Rendu for Vec<f32> {
    fn en_octets(self) -> (u32, Vec<u8>) {
        (2, self.iter().flat_map(|v| v.to_le_bytes()).collect())
    }
}

impl Rendu for Vec<u8> {
    fn en_octets(self) -> (u32, Vec<u8>) {
        (3, self)
    }
}

/// Aucune fonction de ce nom.
const INCONNUE: u32 = 4;
/// L'argument n'est pas du JSON.
const ILLISIBLE: u32 = 5;

#[doc(hidden)]
pub type Fonction = fn(Json) -> (u32, Vec<u8>);

/// Le contrat avec la page, derrière [`exporter!`].
#[doc(hidden)]
pub mod __page {
    use super::*;

    /// Une place de `n` octets où écrire.
    pub fn place(n: usize) -> *mut u8 {
        ECHANGE.with_borrow_mut(|v| {
            v.clear();
            v.resize(n, 0);
            v.as_mut_ptr()
        })
    }

    pub fn adresse() -> *const u8 {
        ECHANGE.with_borrow(|v| v.as_ptr())
    }

    pub fn longueur() -> usize {
        ECHANGE.with_borrow(Vec::len)
    }

    /// Appelle la fonction dont le nom tient dans les `nom` premiers octets de
    /// la place ; le reste est son argument.
    pub fn appeler(fonctions: &[(&str, Fonction)], nom: usize) -> u32 {
        dire_les_paniques();
        let octets = ECHANGE.take();
        let (nom, argument) = octets.split_at(nom.min(octets.len()));
        let Some((_, f)) = fonctions.iter().find(|(n, _)| n.as_bytes() == nom) else {
            return INCONNUE;
        };
        let argument = std::str::from_utf8(argument).map(Json::lire);
        let Ok(Ok(argument)) = argument else {
            return ILLISIBLE;
        };
        let (sorte, rendu) = f(argument);
        ECHANGE.set(rendu);
        sorte
    }

    /// Les noms des fonctions, en JSON, dans la place.
    pub fn noms(fonctions: &[(&str, Fonction)]) {
        let noms: Vec<&str> = fonctions.iter().map(|(n, _)| *n).collect();
        ECHANGE.set(Json::from(noms).to_string().into_bytes());
    }

    /// Une panique dit son message et sa ligne à la page avant d'arrêter le
    /// module. (Absente du PC, donc des tests.)
    #[cfg(target_arch = "wasm32")]
    #[cfg_attr(any(), mutants::skip)]
    fn dire_les_paniques() {
        static UNE_FOIS: std::sync::Once = std::sync::Once::new();
        UNE_FOIS.call_once(|| {
            std::panic::set_hook(Box::new(|p| {
                let message = p
                    .payload_as_str()
                    .unwrap_or("le module s'est arrêté")
                    .to_string();
                let lieu = p
                    .location()
                    .map(|l| format!("{}:{}", l.file(), l.line()))
                    .unwrap_or_default();
                hote(Demande::Panique, &message, &lieu);
            }));
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn dire_les_paniques() {}
}

/// Rend ces fonctions à la page : `binome::exporter!(avancer, regler);`. Chacune
/// prend un [`Json`] et rend du JSON ou un tableau de nombres ([`Rendu`]).
#[macro_export]
macro_rules! exporter {
    ($($f:ident),+ $(,)?) => {
        #[doc(hidden)]
        const BINOME_FONCTIONS: &[(&str, $crate::Fonction)] =
            &[$((stringify!($f), |e| $crate::Rendu::en_octets($f(e)))),+];

        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub extern "C" fn binome_place(n: usize) -> *mut u8 {
            $crate::__page::place(n)
        }

        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub extern "C" fn binome_adresse() -> *const u8 {
            $crate::__page::adresse()
        }

        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub extern "C" fn binome_longueur() -> usize {
            $crate::__page::longueur()
        }

        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub extern "C" fn binome_appeler(nom: usize) -> u32 {
            $crate::__page::appeler(BINOME_FONCTIONS, nom)
        }

        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub extern "C" fn binome_noms() {
            $crate::__page::noms(BINOME_FONCTIONS)
        }
    };
}
