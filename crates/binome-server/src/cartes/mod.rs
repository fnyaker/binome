//! Les cartes HTML/JS côté moteur (voir `docs/cartes.md`) : outils MCP,
//! suivi des changements (historique, couleurs, réseau), erreurs, routes de
//! l'interface et origine des cartes.

pub(crate) mod annotations;
pub(crate) mod api;
pub(crate) mod backend;
pub(crate) mod fichiers;
pub(crate) mod file;
pub(crate) mod montrer;
pub(crate) mod origine;
pub(crate) mod outils;
mod pages;
pub(crate) mod pieces;
pub(crate) mod prise;
mod suivi;
pub(crate) mod theme;
pub(crate) mod tunnels;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use binome_core::modeles::Taches;
use binome_core::{Actor, ActorKind};
use binome_langue::tr;

/// Au plus 50 erreurs distinctes gardées par carte.
pub(crate) const MAX_ERREURS: usize = 50;
/// Longueur maximale d'un message d'erreur, et d'une pile.
const MAX_MESSAGE: usize = 1000;
const MAX_PILE: usize = 2000;
/// Au plus 5 demandes à un agent par minute et par carte.
pub(crate) const MAX_DEMANDES: usize = 5;
const FENETRE_DEMANDES: Duration = Duration::from_secs(60);

/// Une erreur remontée par une carte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Erreur {
    pub message: String,
    /// `js`, `html`, `bibliotheque` ou `page` ; absent si inconnu.
    pub champ: Option<String>,
    pub ligne: Option<u32>,
    pub colonne: Option<u32>,
    pub pile: Option<String>,
    pub nombre: u32,
}

impl Erreur {
    /// Une erreur reçue, nettoyée : messages coupés, champ connu ou rien.
    pub(crate) fn nouvelle(
        message: &str,
        champ: Option<&str>,
        ligne: Option<u32>,
        colonne: Option<u32>,
        pile: Option<&str>,
    ) -> Erreur {
        Erreur {
            message: couper(message.trim(), MAX_MESSAGE),
            champ: champ
                .filter(|c| {
                    [
                        "js",
                        "html",
                        "rust",
                        "backend",
                        "bibliotheque",
                        "page",
                        "bus",
                    ]
                    .contains(c)
                })
                .map(String::from),
            ligne,
            colonne,
            pile: pile.map(|p| couper(p, MAX_PILE)),
            nombre: 1,
        }
    }

    /// Où elle s'est produite : « js ligne 12, colonne 5 », « page »…
    pub(crate) fn lieu(&self) -> String {
        let mut lieu = self.champ.clone().unwrap_or_default();
        if let Some(l) = self.ligne {
            lieu = tr!("{lieu} ligne {l}").trim_start().to_string();
            if let Some(c) = self.colonne {
                lieu.push_str(&format!(", colonne {c}"));
            }
        }
        lieu
    }

    /// Sa ligne dans `erreurs_carte`, avec la première ligne de la pile qui
    /// n'est pas le message.
    pub(crate) fn decrire(&self) -> String {
        let lieu = self.lieu();
        let fois = if self.nombre > 1 {
            format!(" (×{})", self.nombre)
        } else {
            String::new()
        };
        let mut texte = if lieu.is_empty() {
            format!("- {}", self.message)
        } else {
            format!("- {lieu}{fois} : {}", self.message)
        };
        if lieu.is_empty() {
            texte.push_str(&fois);
        }
        if let Some(ligne) = self.pile.as_deref().and_then(|p| {
            p.lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && *l != self.message)
        }) {
            texte.push_str(&format!("\n    {ligne}"));
        }
        texte
    }

    fn meme(&self, autre: &Erreur) -> bool {
        (&self.message, &self.champ, self.ligne) == (&autre.message, &autre.champ, autre.ligne)
    }
}

/// Le début d'un texte, au plus `max` caractères (`…` s'il est coupé).
fn couper(texte: &str, max: usize) -> String {
    match texte.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &texte[..at]),
        None => texte.to_string(),
    }
}

/// L'acteur au nom duquel une carte écrit hors d'elle-même.
pub(crate) fn acteur(id: &str, titre: &str) -> Actor {
    Actor {
        id: format!("carte:{id}"),
        name: tr!("carte « {} »", titre.trim()),
        kind: ActorKind::System,
    }
}

/// Ce que le moteur suit des cartes d'un projet : erreurs, demandes en
/// cours, résumé de la prochaine version.
#[derive(Default)]
pub(crate) struct Suivi {
    erreurs: Mutex<HashMap<String, Vec<Erreur>>>,
    /// Les cartes dont le créateur a été prévenu depuis leur dernière modification.
    prevenues: Mutex<HashSet<String>>,
    /// Les cartes qui attendent l'accord du réseau.
    reseau: Mutex<HashSet<String>>,
    /// Le résumé de la prochaine version d'une carte, posé par l'outil qui la change.
    resumes: Mutex<HashMap<String, String>>,
    demandes: Mutex<HashMap<String, VecDeque<Instant>>>,
    /// Où étaient les tâches des kanbans : ce qui change est une arrivée.
    taches: Mutex<HashMap<String, Taches>>,
    /// Un seul passage de la file de tâches à la fois.
    file: Mutex<()>,
    /// Les tâches données par une carte depuis le dernier geste de l'humain.
    donnees: Mutex<HashMap<String, u32>>,
    /// Les rôles que personne n'a, déjà signalés (carte, rôle).
    sans_role: Mutex<HashSet<(String, String)>>,
}

impl Suivi {
    /// Range une erreur ; rend `true` si c'est la première depuis la
    /// dernière modification du code (le créateur est à prévenir).
    pub(crate) fn erreur(&self, carte: &str, e: Erreur) -> bool {
        let mut erreurs = self.erreurs.lock().unwrap();
        let liste = erreurs.entry(carte.to_string()).or_default();
        match liste.iter_mut().find(|x| x.meme(&e)) {
            Some(deja) => deja.nombre += 1,
            None => {
                liste.push(e);
                if liste.len() > MAX_ERREURS {
                    liste.remove(0);
                }
            }
        }
        self.prevenues.lock().unwrap().insert(carte.to_string())
    }

    pub(crate) fn erreurs(&self, carte: &str) -> Vec<Erreur> {
        self.erreurs
            .lock()
            .unwrap()
            .get(carte)
            .cloned()
            .unwrap_or_default()
    }

    /// Le code a changé : les erreurs passées ne comptent plus.
    pub(crate) fn oublier(&self, carte: &str) {
        self.erreurs.lock().unwrap().remove(carte);
        self.prevenues.lock().unwrap().remove(carte);
    }

    /// Annonce le résumé de la prochaine version d'une carte.
    pub(crate) fn annoncer(&self, carte: &str, resume: &str) {
        self.resumes
            .lock()
            .unwrap()
            .insert(carte.to_string(), resume.to_string());
    }

    pub(crate) fn resume(&self, carte: &str) -> Option<String> {
        self.resumes.lock().unwrap().remove(carte)
    }

    /// Une demande de réseau commence ; `false` si une est déjà en cours.
    fn demander_reseau(&self, carte: &str) -> bool {
        self.reseau.lock().unwrap().insert(carte.to_string())
    }

    fn reseau_fini(&self, carte: &str) {
        self.reseau.lock().unwrap().remove(carte);
    }

    /// Retient où sont les tâches d'une carte ; rend où elles étaient.
    pub(crate) fn retenir_taches(&self, carte: &str, taches: Taches) -> Taches {
        let mut connues = self.taches.lock().unwrap();
        if taches.is_empty() {
            connues.remove(carte)
        } else {
            connues.insert(carte.to_string(), taches)
        }
        .unwrap_or_default()
    }

    /// Une carte donne une tâche de plus ; rend combien elle en avait donné
    /// depuis que l'humain y a touché.
    fn donner_une_tache(&self, carte: &str) -> u32 {
        let mut donnees = self.donnees.lock().unwrap();
        let n = donnees.entry(carte.to_string()).or_default();
        *n = n.saturating_add(1);
        *n - 1
    }

    /// L'humain a touché à la carte.
    fn touchee(&self, carte: &str) {
        self.donnees.lock().unwrap().remove(carte);
    }

    /// Personne n'a ce rôle : est-ce la première fois ?
    fn a_dire(&self, carte: &str, role: &str) -> bool {
        let cle = (carte.to_string(), role.to_string());
        self.sans_role.lock().unwrap().insert(cle)
    }

    fn plus_a_dire(&self, carte: &str, role: &str) {
        let cle = (carte.to_string(), role.to_string());
        self.sans_role.lock().unwrap().remove(&cle);
    }

    /// Une demande à un agent est-elle permise maintenant ? Elle compte si oui.
    pub(crate) fn demande_permise(&self, carte: &str, maintenant: Instant) -> bool {
        let mut demandes = self.demandes.lock().unwrap();
        let liste = demandes.entry(carte.to_string()).or_default();
        while liste
            .front()
            .is_some_and(|t| maintenant.duration_since(*t) >= FENETRE_DEMANDES)
        {
            liste.pop_front();
        }
        if liste.len() >= MAX_DEMANDES {
            return false;
        }
        liste.push_back(maintenant);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(message: &str) -> Erreur {
        Erreur::nouvelle(message, Some("js"), Some(3), None, None)
    }

    #[test]
    fn an_error_is_cleaned_and_described() {
        let x = Erreur::nouvelle(
            "  Boum  ",
            Some("js"),
            Some(12),
            Some(5),
            Some("Boum\n   at f (carte:3:1)\n at g"),
        );
        assert_eq!(x.message, "Boum");
        assert_eq!(x.lieu(), "js ligne 12, colonne 5");
        assert_eq!(
            x.decrire(),
            "- js ligne 12, colonne 5 : Boum\n    at f (carte:3:1)"
        );
        let y = Erreur::nouvelle("x", Some("ailleurs"), None, Some(4), Some("\n\n"));
        assert_eq!(y.champ, None, "champ inconnu");
        assert_eq!(y.lieu(), "", "une colonne sans ligne ne dit rien");
        assert_eq!(y.decrire(), "- x");
        let z = Erreur {
            nombre: 2,
            ..Erreur::nouvelle("x", None, Some(1), None, None)
        };
        assert_eq!(z.decrire(), "- ligne 1 (×2) : x");
        let w = Erreur {
            nombre: 3,
            ..Erreur::nouvelle("y", None, None, None, None)
        };
        assert_eq!(w.decrire(), "- y (×3)");
        for champ in ["html", "bibliotheque", "page", "bus"] {
            assert_eq!(
                Erreur::nouvelle("m", Some(champ), None, None, None).lieu(),
                champ
            );
        }
        let long = Erreur::nouvelle(&"a".repeat(1001), None, None, None, Some(&"p".repeat(2001)));
        assert_eq!(long.message, format!("{}…", "a".repeat(1000)));
        assert_eq!(long.pile.unwrap(), format!("{}…", "p".repeat(2000)));
        assert_eq!(couper("abc", 3), "abc");
    }

    #[test]
    fn errors_are_counted_and_the_first_one_tells_the_creator() {
        let s = Suivi::default();
        assert!(s.erreur("c1", e("a")), "la première prévient");
        assert!(!s.erreur("c1", e("a")));
        assert!(!s.erreur("c1", e("b")));
        assert!(s.erreur("c2", e("a")), "chaque carte a la sienne");
        let liste = s.erreurs("c1");
        assert_eq!(liste.len(), 2);
        assert_eq!((liste[0].nombre, liste[1].nombre), (2, 1));
        // Même message, autre ligne : une autre erreur.
        s.erreur("c1", Erreur::nouvelle("a", Some("js"), Some(4), None, None));
        s.erreur(
            "c1",
            Erreur::nouvelle("a", Some("html"), Some(3), None, None),
        );
        assert_eq!(s.erreurs("c1").len(), 4);
        s.oublier("c1");
        assert!(s.erreurs("c1").is_empty());
        assert!(
            s.erreur("c1", e("a")),
            "après une modification, on prévient encore"
        );
        assert_eq!(s.erreurs("c2").len(), 1);
        assert!(s.erreurs("c9").is_empty());
    }

    #[test]
    fn at_most_fifty_errors_are_kept() {
        let s = Suivi::default();
        for i in 0..=MAX_ERREURS {
            s.erreur("c", e(&i.to_string()));
        }
        let liste = s.erreurs("c");
        assert_eq!(liste.len(), MAX_ERREURS);
        assert_eq!(liste[0].message, "1");
    }

    #[test]
    fn summaries_and_network_requests_are_one_at_a_time() {
        let s = Suivi::default();
        assert_eq!(s.resume("c"), None);
        s.annoncer("c", "création");
        assert_eq!(s.resume("c").as_deref(), Some("création"));
        assert_eq!(s.resume("c"), None, "pris une fois");
        assert!(s.demander_reseau("c"));
        assert!(!s.demander_reseau("c"));
        assert!(s.demander_reseau("d"));
        s.reseau_fini("c");
        assert!(s.demander_reseau("c"));
    }

    #[test]
    fn five_questions_per_minute_at_most() {
        let s = Suivi::default();
        let t0 = Instant::now();
        for _ in 0..MAX_DEMANDES {
            assert!(s.demande_permise("c", t0));
        }
        assert!(!s.demande_permise("c", t0 + Duration::from_secs(59)));
        assert!(s.demande_permise("d", t0), "par carte");
        let t1 = t0 + Duration::from_secs(60);
        for _ in 0..MAX_DEMANDES {
            assert!(s.demande_permise("c", t1), "une minute après");
        }
        assert!(!s.demande_permise("c", t1));
    }

    #[test]
    fn tasks_given_are_counted_until_the_human_acts() {
        let s = Suivi::default();
        assert_eq!([0, 1, 2].map(|_| s.donner_une_tache("c")), [0, 1, 2]);
        assert_eq!(s.donner_une_tache("d"), 0, "par carte");
        s.touchee("c");
        assert_eq!(s.donner_une_tache("c"), 0);
    }

    #[test]
    fn a_missing_role_is_told_once() {
        let s = Suivi::default();
        assert!(s.a_dire("c", "Testeur"));
        assert!(!s.a_dire("c", "Testeur"));
        assert!(s.a_dire("c", "Relecteur") && s.a_dire("d", "Testeur"));
        s.plus_a_dire("c", "Testeur");
        assert!(s.a_dire("c", "Testeur"), "le rôle a de nouveau disparu");
    }

    #[test]
    fn a_card_writes_as_itself() {
        let a = acteur("c1", " Météo ");
        assert_eq!(a.id, "carte:c1");
        assert_eq!(a.name, "carte « Météo »");
        assert_eq!(a.kind, ActorKind::System);
    }
}
