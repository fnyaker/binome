//! L'ordonnancement : quelle étape part, laquelle ne sera pas prise, quand un
//! tour de boucle est fini. Une étape part quand toutes ses branches
//! d'arrivée sont décidées et qu'une au moins est prise ; si aucune ne l'est,
//! elle est ignorée, et ce qui la suit aussi. Rien ici n'exécute quoi que ce
//! soit : le serveur dit ce qui a fini, la marche dit ce qui part.

use std::collections::{BTreeMap, BTreeSet};

use binome_langue::tr;

use crate::modele::{Flux, Lien, Sorte};

pub const ENCORE: &str = "encore";
pub const FINI: &str = "fini";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Etat {
    Attente,
    EnCours,
    /// Une boucle qui attend la fin de son tour.
    Tour,
    /// Finie, par cette sortie.
    Fini(String),
    /// Aucune branche n'y mène.
    Ignore,
}

impl Etat {
    fn regle(&self) -> bool {
        matches!(self, Etat::Fini(_) | Etat::Ignore)
    }
}

/// Une étape à exécuter maintenant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    /// Une boucle dont le tour vient de finir ; `true` : une branche y revient,
    /// `false` : le tour en est sorti. `None` : première fois.
    pub retour: Option<bool>,
}

/// Les étapes atteintes depuis `departs`, sans passer par `sans`.
fn atteints<'a>(
    flux: &'a Flux,
    departs: impl Iterator<Item = &'a Lien>,
    sans: &BTreeSet<&str>,
) -> BTreeSet<&'a str> {
    let mut vus = BTreeSet::new();
    let mut pile: Vec<&str> = departs.map(|l| l.vers.as_str()).collect();
    while let Some(id) = pile.pop() {
        if sans.contains(id) {
            continue;
        }
        if vus.insert(id) {
            pile.extend(flux.partants(id).map(|l| l.vers.as_str()));
        }
    }
    vus
}

/// Ce qu'une boucle répète : les étapes atteintes par « encore » et pas par
/// « fini », sans repasser par elle ni par ce qui la précède.
pub fn corps(flux: &Flux, boucle: &str) -> BTreeSet<String> {
    let mut bornes = BTreeSet::from([boucle]);
    if let Some(depart) = flux.depart() {
        // Une étape sans laquelle on n'arrive pas ici précède la boucle, ou est
        // une boucle qui la contient.
        bornes.extend(
            flux.noeuds
                .iter()
                .filter(|n| {
                    let sans = BTreeSet::from([n.id.as_str()]);
                    !atteints(flux, flux.partants(&depart.id), &sans).contains(boucle)
                })
                .map(|n| n.id.as_str()),
        );
    }
    let par = |sortie: &'static str| {
        let liens = flux.partants(boucle).filter(move |l| l.sortie == sortie);
        atteints(flux, liens, &bornes)
    };
    par(ENCORE)
        .difference(&par(FINI))
        .map(|s| s.to_string())
        .collect()
}

/// Ce qui se garde d'une exécution quand on repart de `depuis` : les étapes
/// finies (id et sortie prise) qui ne la suivent pas. Une boucle se garde
/// entière ou se refait entière.
pub fn gardees(
    flux: &Flux,
    finies: &BTreeMap<String, String>,
    depuis: &str,
) -> Result<BTreeMap<String, String>, String> {
    match flux.noeud(depuis) {
        None => return Err(tr!("Cette étape n'existe plus dans le flux.").into()),
        Some(n) if n.sorte == Sorte::Depart => return Ok(BTreeMap::new()),
        Some(_) => {}
    }
    let boucles: Vec<(&str, BTreeSet<String>)> = flux
        .noeuds
        .iter()
        .filter(|n| n.sorte == Sorte::Boucle)
        .map(|n| (n.id.as_str(), corps(flux, &n.id)))
        .collect();
    if let Some((boucle, _)) = boucles.iter().find(|(_, c)| c.contains(depuis)) {
        let nom = flux.noeud(boucle).map_or("", |n| n.nom.as_str());
        return Err(tr!(
            "Cette étape est répétée par « {nom} » : repars de la boucle."
        ));
    }
    let suite = atteints(flux, flux.partants(depuis), &BTreeSet::new());
    let mut out = finies.clone();
    out.retain(|id, _| id != depuis && !suite.contains(id.as_str()));
    for (boucle, corps) in &boucles {
        if out.get(*boucle).is_none_or(|s| s != FINI) {
            out.remove(*boucle);
            out.retain(|id, _| !corps.contains(id));
        }
    }
    Ok(out)
}

pub struct Marche {
    flux: Flux,
    corps: BTreeMap<String, BTreeSet<String>>,
    etats: BTreeMap<String, Etat>,
}

impl Marche {
    /// Une exécution qui commence : l'étape de départ est déjà faite.
    pub fn nouvelle(flux: Flux) -> Marche {
        let corps = flux
            .noeuds
            .iter()
            .filter(|n| n.sorte == Sorte::Boucle)
            .map(|n| (n.id.clone(), corps(&flux, &n.id)))
            .collect();
        let etats = flux
            .noeuds
            .iter()
            .map(|n| {
                let etat = match n.sorte {
                    Sorte::Depart => Etat::Fini(crate::modele::SORTIE.into()),
                    _ => Etat::Attente,
                };
                (n.id.clone(), etat)
            })
            .collect();
        Marche { flux, corps, etats }
    }

    /// Une exécution qui en reprend une autre : ces étapes ont déjà fini, par
    /// ces sorties.
    pub fn reprise(flux: Flux, finies: &BTreeMap<String, String>) -> Marche {
        let mut m = Marche::nouvelle(flux);
        for (id, sortie) in finies {
            m.etats.insert(id.clone(), Etat::Fini(sortie.clone()));
        }
        m
    }

    pub fn flux(&self) -> &Flux {
        &self.flux
    }

    pub fn etat(&self, id: &str) -> &Etat {
        self.etats.get(id).unwrap_or(&Etat::Ignore)
    }

    /// Le lien ramène-t-il à une boucle, depuis ce qu'elle répète ?
    fn retour(&self, l: &Lien) -> bool {
        self.corps.get(&l.vers).is_some_and(|c| c.contains(&l.de))
    }

    /// Le lien est-il pris ? `None` : on ne sait pas encore.
    fn pris(&self, l: &Lien) -> Option<bool> {
        match self.etat(&l.de) {
            Etat::Attente | Etat::EnCours => None,
            // Ce qui la suit attend, avec tout ce qu'il mène : « fini » dira.
            Etat::Tour => (l.sortie == ENCORE).then_some(true),
            Etat::Fini(sortie) => Some(*sortie == l.sortie),
            Etat::Ignore => Some(false),
        }
    }

    /// Les étapes à lancer maintenant ; elles passent en cours. Celles
    /// qu'aucune branche n'atteindra plus sont ignorées.
    pub fn partir(&mut self) -> Vec<Part> {
        let mut out = Vec::new();
        let mut change = true;
        while std::mem::take(&mut change) {
            for n in &self.flux.noeuds {
                match self.etat(&n.id) {
                    Etat::Attente => {
                        let pris: Vec<Option<bool>> = self
                            .flux
                            .arrivants(&n.id)
                            .filter(|l| !self.retour(l))
                            .map(|l| self.pris(l))
                            .collect();
                        if pris.contains(&None) {
                            continue;
                        }
                        let etat = if pris.contains(&Some(true)) {
                            out.push(Part {
                                id: n.id.clone(),
                                retour: None,
                            });
                            Etat::EnCours
                        } else {
                            Etat::Ignore
                        };
                        self.etats.insert(n.id.clone(), etat);
                        change = true;
                    }
                    Etat::Tour if self.corps[&n.id].iter().all(|c| self.etat(c).regle()) => {
                        let revient = self
                            .flux
                            .arrivants(&n.id)
                            .any(|l| self.retour(l) && self.pris(l) == Some(true));
                        out.push(Part {
                            id: n.id.clone(),
                            retour: Some(revient),
                        });
                        self.etats.insert(n.id.clone(), Etat::EnCours);
                        change = true;
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// Une étape en cours a fini, par cette sortie. Une boucle qui sort par
    /// « encore » commence un tour : ce qu'elle répète redevient à faire.
    pub fn finir(&mut self, id: &str, sortie: &str) {
        let etat = match self.corps.get(id) {
            Some(corps) if sortie == ENCORE => {
                for c in corps {
                    self.etats.insert(c.clone(), Etat::Attente);
                }
                Etat::Tour
            }
            _ => Etat::Fini(sortie.to_string()),
        };
        self.etats.insert(id.to_string(), etat);
    }

    /// Les étapes d'où l'on arrive : celles du tour pour une boucle qui
    /// reprend, celles d'avant sinon.
    pub fn sources<'a>(&'a self, id: &'a str, retour: bool) -> Vec<&'a str> {
        let mut out: Vec<&str> = Vec::new();
        for l in self.flux.arrivants(id) {
            if self.retour(l) == retour
                && self.pris(l) == Some(true)
                && !out.contains(&l.de.as_str())
            {
                out.push(&l.de);
            }
        }
        out
    }

    /// Plus rien ne tourne ni ne partira.
    pub fn finie(&self) -> bool {
        self.etats.values().all(Etat::regle)
    }
}

/// Un lien qui fait tourner en rond hors d'une boucle, s'il y en a un.
pub fn cercle(flux: &Flux) -> Option<&Lien> {
    let boucles: BTreeMap<&str, BTreeSet<String>> = flux
        .noeuds
        .iter()
        .filter(|n| n.sorte == Sorte::Boucle)
        .map(|n| (n.id.as_str(), corps(flux, &n.id)))
        .collect();
    let mut droit = flux.clone();
    droit.liens.retain(|l| {
        !boucles
            .get(l.vers.as_str())
            .is_some_and(|c| c.contains(&l.de))
    });
    let fautif = droit.liens.iter().position(|l| {
        l.de == l.vers
            || atteints(&droit, droit.partants(&l.vers), &BTreeSet::new()).contains(l.de.as_str())
    })?;
    let id = &droit.liens[fautif].id;
    flux.liens.iter().find(|l| l.id == *id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `"a>b c.oui>d"` : des liens entre étapes ; `s` dit les sortes spéciales.
    fn flux(sortes: &[(&str, &str)], liens: &str) -> Flux {
        let mut noms: Vec<&str> = Vec::new();
        let mut l = Vec::new();
        for mot in liens.split_whitespace() {
            let (de, vers) = mot.split_once('>').unwrap();
            let (de, sortie) = de.split_once('.').unwrap_or((de, ""));
            for n in [de, vers] {
                if !noms.contains(&n) {
                    noms.push(n);
                }
            }
            l.push(json!({ "de": de, "sortie": sortie, "vers": vers }));
        }
        let noeuds: Vec<_> = noms
            .iter()
            .map(|n| {
                let sorte = sortes
                    .iter()
                    .find(|(nom, _)| nom == n)
                    .map_or(if *n == "d" { "depart" } else { "script" }, |(_, s)| *s);
                json!({ "id": n, "nom": n, "sorte": sorte })
            })
            .collect();
        Flux::lire(&json!({ "nom": "f", "noeuds": noeuds, "liens": l })).unwrap()
    }

    fn ids(parts: &[Part]) -> String {
        parts
            .iter()
            .map(|p| match p.retour {
                None => p.id.clone(),
                Some(r) => format!("{}:{r}", p.id),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn part(m: &mut Marche) -> String {
        ids(&m.partir())
    }

    #[test]
    fn branches_run_together_and_the_merge_waits_for_all() {
        let mut m = Marche::nouvelle(flux(&[], "d>a d>b a>r b>r r>z"));
        assert_eq!(part(&mut m), "a b");
        assert_eq!(m.flux().noeuds.len(), 5);
        assert_eq!(part(&mut m), "", "une étape ne part qu'une fois");
        assert_eq!(*m.etat("a"), Etat::EnCours);
        m.finir("b", "sortie");
        assert_eq!(part(&mut m), "", "a n'a pas fini");
        m.finir("a", "sortie");
        assert_eq!(m.sources("r", false), ["a", "b"]);
        assert_eq!(part(&mut m), "r");
        m.finir("r", "sortie");
        assert!(!m.finie());
        assert_eq!(part(&mut m), "z");
        m.finir("z", "sortie");
        assert!(m.finie());
        assert_eq!(*m.etat("inconnu"), Etat::Ignore);
    }

    #[test]
    fn a_branch_not_taken_is_skipped_with_what_follows() {
        let f = flux(&[("c", "condition")], "d>c c.oui>a c.non>b b>e a>r e>r");
        let mut m = Marche::nouvelle(f);
        assert_eq!(part(&mut m), "c");
        m.finir("c", "oui");
        assert_eq!(part(&mut m), "a");
        assert_eq!((m.etat("b"), m.etat("e")), (&Etat::Ignore, &Etat::Ignore));
        m.finir("a", "sortie");
        // La réunion part avec la seule branche prise.
        assert_eq!(m.sources("r", false), ["a"]);
        assert_eq!(part(&mut m), "r");
    }

    #[test]
    fn a_run_starts_again_from_a_step_with_what_came_before() {
        let sortes = [("c", "condition"), ("b", "boucle")];
        // d, puis a et e ensemble ; c choisit ; b répète t ; z finit.
        let f = flux(
            &sortes,
            "d>a d>e a>c c.oui>b c.non>n b.encore>t t>b b.fini>z e>z",
        );
        let finies = |l: &[(&str, &str)]| -> BTreeMap<String, String> {
            l.iter()
                .map(|(i, s)| (i.to_string(), s.to_string()))
                .collect()
        };
        let toutes = finies(&[
            ("a", "sortie"),
            ("e", "sortie"),
            ("c", "oui"),
            ("b", "fini"),
            ("t", "sortie"),
            ("z", "sortie"),
        ]);
        let garde = |depuis: &str| -> String {
            let l = gardees(&f, &toutes, depuis).unwrap();
            l.into_keys().collect::<Vec<_>>().join(" ")
        };
        assert_eq!(garde("z"), "a b c e t");
        assert_eq!(garde("b"), "a c e", "la boucle se refait avec son tour");
        assert_eq!(garde("c"), "a e");
        assert_eq!(garde("a"), "e");
        assert_eq!(garde("d"), "");
        // Du départ, tout se refait, même une étape détachée depuis.
        let mut detache = f.clone();
        detache.liens.retain(|l| l.vers != "e");
        assert_eq!(gardees(&detache, &toutes, "d"), Ok(BTreeMap::new()));
        assert_eq!(
            gardees(&f, &toutes, "t").unwrap_err(),
            "Cette étape est répétée par « b » : repars de la boucle."
        );
        assert!(gardees(&f, &toutes, "x").is_err());
        // Arrêtée au milieu d'un tour : la boucle repart du premier.
        let coupee = finies(&[
            ("a", "sortie"),
            ("c", "oui"),
            ("b", "encore"),
            ("t", "sortie"),
        ]);
        let l = gardees(&f, &coupee, "e").unwrap();
        assert_eq!(l.into_keys().collect::<Vec<_>>(), ["a", "c"]);

        // Ce qui est gardé ne repart pas ; la branche laissée reste ignorée.
        let mut m = Marche::reprise(f.clone(), &gardees(&f, &toutes, "b").unwrap());
        assert_eq!(part(&mut m), "b");
        assert_eq!(m.sources("b", false), ["c"]);
        assert_eq!(*m.etat("n"), Etat::Ignore);
        m.finir("b", FINI);
        assert_eq!(part(&mut m), "z");
        m.finir("z", "sortie");
        assert!(m.finie());
    }

    #[test]
    fn a_step_nothing_leads_to_is_skipped() {
        let mut f = flux(&[], "d>a x>y");
        f.liens.retain(|l| l.de == "d");
        let mut m = Marche::nouvelle(f);
        assert_eq!(part(&mut m), "a");
        assert_eq!(*m.etat("x"), Etat::Ignore);
    }

    #[test]
    fn an_error_takes_its_own_exit() {
        let mut m = Marche::nouvelle(flux(&[], "d>a a>b a.erreur>c"));
        part(&mut m);
        m.finir("a", "erreur");
        assert_eq!(part(&mut m), "c");
        assert_eq!(*m.etat("b"), Etat::Ignore);
    }

    #[test]
    fn a_loop_repeats_its_body_then_goes_on() {
        let f = flux(&[("b", "boucle")], "d>b b.encore>x x>y y>b b.fini>z x>z");
        assert_eq!(corps(&f, "b"), BTreeSet::from(["x".into(), "y".into()]));
        let mut m = Marche::nouvelle(f);
        assert_eq!(part(&mut m), "b");
        assert_eq!(m.sources("b", false), ["d"]);
        for _ in 0..3 {
            m.finir("b", "encore");
            assert_eq!(*m.etat("b"), Etat::Tour);
            assert_eq!(part(&mut m), "x");
            m.finir("x", "sortie");
            // z attend la fin de la boucle, même si x a fini.
            assert_eq!(part(&mut m), "y");
            m.finir("y", "sortie");
            assert_eq!(m.sources("b", true), ["y"]);
            assert_eq!(part(&mut m), "b:true");
            assert_eq!(part(&mut m), "");
        }
        m.finir("b", "fini");
        assert_eq!(part(&mut m), "z");
        assert_eq!(m.sources("z", false), ["b", "x"]);
        m.finir("z", "sortie");
        assert!(m.finie());
    }

    #[test]
    fn a_loop_whose_turn_goes_out_says_it() {
        let f = flux(
            &[("b", "boucle"), ("c", "condition")],
            "d>b b.encore>c c.oui>s c.non>b b.fini>z",
        );
        // Une feuille du tour en fait partie : elle s'exécute à ce tour.
        assert!(corps(&f, "b").contains("s"));
        let mut m = Marche::nouvelle(f);
        part(&mut m);
        m.finir("b", "encore");
        part(&mut m);
        m.finir("c", "oui");
        assert_eq!(part(&mut m), "s");
        m.finir("s", "sortie");
        assert_eq!(part(&mut m), "b:false");
        m.finir("b", "fini");
        assert_eq!(part(&mut m), "z");
    }

    #[test]
    fn a_skipped_loop_skips_its_body() {
        let f = flux(
            &[("c", "condition"), ("b", "boucle")],
            "d>c c.oui>b b.encore>x x>b b.fini>z c.non>y",
        );
        let mut m = Marche::nouvelle(f);
        part(&mut m);
        m.finir("c", "non");
        assert_eq!(part(&mut m), "y");
        m.finir("y", "sortie");
        assert!(m.finie());
    }

    #[test]
    fn a_loop_inside_a_loop_starts_again_at_each_turn() {
        let f = flux(
            &[("a", "boucle"), ("b", "boucle")],
            "d>a a.encore>p p>b b.encore>x x>b b.fini>c c>a a.fini>z",
        );
        assert_eq!(corps(&f, "b"), BTreeSet::from(["x".into()]));
        let dedans = ["b", "c", "p", "x"].map(String::from);
        assert_eq!(corps(&f, "a"), BTreeSet::from(dedans));
        let mut m = Marche::nouvelle(f);
        part(&mut m);
        for _ in 0..2 {
            m.finir("a", "encore");
            assert_eq!(part(&mut m), "p");
            m.finir("p", "sortie");
            assert_eq!(part(&mut m), "b", "comme la première fois");
            m.finir("b", "encore");
            part(&mut m);
            m.finir("x", "sortie");
            assert_eq!(part(&mut m), "b:true");
            m.finir("b", "fini");
            assert_eq!(part(&mut m), "c");
            m.finir("c", "sortie");
            assert_eq!(part(&mut m), "a:true");
        }
        m.finir("a", "fini");
        assert_eq!(part(&mut m), "z");
    }

    #[test]
    fn an_inner_loop_can_go_straight_back_to_the_outer_one() {
        let f = flux(
            &[("a", "boucle"), ("b", "boucle")],
            "d>a a.encore>p p>b b.encore>x x>a a.fini>z",
        );
        assert_eq!(corps(&f, "b"), BTreeSet::from(["x".into()]));
        assert_eq!(cercle(&f), None);
        let mut m = Marche::nouvelle(f);
        part(&mut m);
        m.finir("a", "encore");
        part(&mut m);
        m.finir("p", "sortie");
        part(&mut m);
        m.finir("b", "encore");
        part(&mut m);
        m.finir("x", "sortie");
        assert_eq!(part(&mut m), "b:false");
        m.finir("b", "fini");
        assert_eq!(part(&mut m), "a:true");
    }

    #[test]
    fn going_round_outside_a_loop_is_found() {
        assert_eq!(cercle(&flux(&[], "d>a a>b b>c")), None);
        let f = flux(&[], "d>a a>b b>a b>c");
        let l = cercle(&f).unwrap();
        // Revenir avant la boucle : l'étape « a » attendrait « x », qui l'attend.
        let g = flux(&[("b", "boucle")], "d>a a>b b.encore>x x>a b.fini>z");
        assert!(cercle(&g).is_some());
        assert_eq!((l.de.as_str(), l.vers.as_str()), ("a", "b"));
        // Revenir à une boucle depuis après sa fin tourne en rond aussi.
        let f = flux(&[("b", "boucle")], "d>b b.encore>x x>b b.fini>z z>b");
        assert!(cercle(&f).is_some());
        let f = flux(&[("b", "boucle")], "d>b b.encore>x x>b b.fini>z");
        assert_eq!(cercle(&f), None);
    }
}
