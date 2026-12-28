//! Le coût d'un nombre de jetons, et celui d'une tâche moyenne.

use crate::{Prix, Tarif, Trouve};

/// Des jetons, chacun compté une seule fois.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Jetons {
    /// Reçus par le modèle, hors cache.
    pub entree: u64,
    pub sortie: u64,
    pub cache_lu: u64,
    pub cache_ecrit: u64,
}

impl Tarif {
    /// Ce que coûtent ces jetons, en millionièmes de dollar : une seule fois
    /// arrondi, au plus proche (la moitié monte), et borné au plus grand nombre.
    pub fn cout(&self, j: &Jetons) -> u64 {
        let parts = [
            (self.entree, j.entree),
            (self.sortie, j.sortie),
            (self.cache_lu, j.cache_lu),
            (self.cache_ecrit, j.cache_ecrit),
        ];
        // Le produit de deux `u64` tient dans un `u128` ; la somme se borne.
        let total = parts.iter().fold(500_000u128, |total, (prix, n)| {
            total.saturating_add(u128::from(*prix) * u128::from(*n))
        });
        u64::try_from(total / 1_000_000).unwrap_or(u64::MAX)
    }
}

/// Le nombre de tours mesurés à partir duquel leur moyenne remplace la tâche
/// supposée. Un tour va d'une question à une heure de travail : sur vingt, un
/// tour hors norme ne pèse plus qu'un vingtième, et le nombre reste vite atteint.
pub const TOURS_MIN: u64 = 20;

/// Les jetons d'une tâche moyenne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tache {
    pub jetons: Jetons,
    /// `false` : supposés, pas encore mesurés.
    pub mesuree: bool,
}

impl Default for Tache {
    /// Un agent relit surtout son contexte, à chaque appel d'outil.
    fn default() -> Self {
        Self {
            jetons: Jetons {
                entree: 100_000,
                sortie: 20_000,
                cache_lu: 1_500_000,
                cache_ecrit: 0,
            },
            mesuree: false,
        }
    }
}

impl Tache {
    /// La moyenne de `tours` tours mesurés, ou la tâche supposée s'il n'y en a
    /// pas assez.
    pub fn moyenne(tours: u64, jetons: Jetons) -> Self {
        if tours < TOURS_MIN {
            return Self::default();
        }
        Self {
            jetons,
            mesuree: true,
        }
    }
}

/// Ce que coûterait une tâche. Des nombres : la phrase est à celui qui montre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimation {
    /// En millionièmes de dollar, au prix de base.
    pub cout: u64,
    /// Combien de fois le coût du modèle de celui qui demande (0,4 : moins de
    /// la moitié). `None` : son prix est inconnu, ou nul.
    pub rapport: Option<f64>,
    /// La taille de contexte au-delà de laquelle ce modèle coûte plus cher
    /// qu'ici.
    pub palier: Option<u64>,
}

/// La même tâche, par ce modèle et par celui de qui demande.
pub fn estimer(modele: &Trouve, demandeur: Option<&Trouve>, tache: &Tache) -> Estimation {
    let cout_de = |t: &Trouve| match t {
        Trouve::Api(prix) => prix.base.cout(&tache.jetons),
        Trouve::Local => 0,
    };
    let cout = cout_de(modele);
    let palier = match modele {
        Trouve::Api(Prix { paliers, .. }) => paliers.iter().map(|p| p.au_dela).min(),
        Trouve::Local => None,
    };
    Estimation {
        cout,
        rapport: demandeur
            .map(cout_de)
            .filter(|sien| *sien != 0)
            .map(|sien| cout as f64 / sien as f64),
        palier,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lecture::Palier;

    fn t(entree: u64, sortie: u64, cache_lu: u64, cache_ecrit: u64) -> Tarif {
        Tarif {
            entree,
            sortie,
            cache_lu,
            cache_ecrit,
        }
    }

    fn j(entree: u64, sortie: u64, cache_lu: u64, cache_ecrit: u64) -> Jetons {
        Jetons {
            entree,
            sortie,
            cache_lu,
            cache_ecrit,
        }
    }

    fn api(base: Tarif, paliers: Vec<Palier>) -> Trouve {
        Trouve::Api(Prix { base, paliers })
    }

    const M: u64 = 1_000_000;

    #[test]
    fn each_kind_of_token_has_its_own_price() {
        // 2, 10, 0,1 et 2,5 dollars par million.
        let sonnet = t(2 * M, 10 * M, M / 10, 5 * M / 2);
        assert_eq!(sonnet.cout(&j(M, 0, 0, 0)), 2 * M);
        assert_eq!(sonnet.cout(&j(0, M, 0, 0)), 10 * M);
        assert_eq!(sonnet.cout(&j(0, 0, M, 0)), M / 10);
        assert_eq!(sonnet.cout(&j(0, 0, 0, M)), 5 * M / 2);
        assert_eq!(sonnet.cout(&j(3, 5, 10, 2)), 6 + 50 + 1 + 5);
        assert_eq!(sonnet.cout(&Jetons::default()), 0);
    }

    #[test]
    fn a_cost_is_rounded_once_to_the_nearest() {
        let dixieme = t(M / 10, M / 10, M / 10, M / 10);
        assert_eq!(dixieme.cout(&j(4, 0, 0, 0)), 0);
        assert_eq!(dixieme.cout(&j(5, 0, 0, 0)), 1);
        assert_eq!(dixieme.cout(&j(14, 0, 0, 0)), 1);
        // Quatre petites parts font une vraie somme.
        assert_eq!(dixieme.cout(&j(3, 3, 3, 3)), 1);
    }

    #[test]
    fn a_huge_cost_stops_at_the_largest_number() {
        let max = u64::MAX;
        assert_eq!(t(max, max, max, max).cout(&j(max, max, max, max)), max);
        assert_eq!(t(M, 0, 0, 0).cout(&j(max, 0, 0, 0)), max);
        assert_eq!(t(2 * M, 0, 0, 0).cout(&j(max, 0, 0, 0)), max);
    }

    #[test]
    fn a_task_is_a_guess_until_enough_turns_were_measured() {
        let mesure = j(1, 2, 3, 4);
        let supposee = Tache {
            jetons: j(100_000, 20_000, 1_500_000, 0),
            mesuree: false,
        };
        assert_eq!(Tache::default(), supposee);
        assert_eq!(Tache::moyenne(0, mesure), supposee);
        assert_eq!(Tache::moyenne(TOURS_MIN - 1, mesure), supposee);
        let vraie = Tache {
            jetons: mesure,
            mesuree: true,
        };
        assert_eq!(Tache::moyenne(TOURS_MIN, mesure), vraie);
    }

    #[test]
    fn a_task_is_compared_to_the_model_of_the_one_who_asks() {
        let tache = Tache::default();
        let opus = api(t(4 * M, 20 * M, M / 5, 5 * M), vec![]);
        let sonnet = api(t(2 * M, 10 * M, M / 10, 5 * M / 2), vec![]);
        // 1,5 × 0,1 + 0,1 × 2 + 0,02 × 10 dollars.
        let e = estimer(&sonnet, Some(&opus), &tache);
        assert_eq!(e.cout, 550_000);
        assert_eq!(e.rapport, Some(0.5));
        assert_eq!(estimer(&opus, Some(&sonnet), &tache).rapport, Some(2.0));
        assert_eq!(estimer(&sonnet, None, &tache).rapport, None);
        // Un modèle local ne coûte rien ; on ne se compare pas à zéro.
        let e = estimer(&Trouve::Local, Some(&opus), &tache);
        assert_eq!((e.cout, e.rapport), (0, Some(0.0)));
        assert_eq!(estimer(&opus, Some(&Trouve::Local), &tache).rapport, None);
    }

    #[test]
    fn a_dearer_step_is_told_with_the_cost() {
        let palier = |au_dela| Palier {
            au_dela,
            tarif: t(9, 9, 9, 9),
        };
        let deux = api(t(M, M, M, M), vec![palier(200_000), palier(32_000)]);
        let tache = Tache::default();
        let e = estimer(&deux, None, &tache);
        assert_eq!((e.cout, e.palier), (1_620_000, Some(32_000)));
        assert_eq!(estimer(&Trouve::Local, None, &tache).palier, None);
    }
}
