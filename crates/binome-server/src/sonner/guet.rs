//! Ce qui vaut de faire sonner un appareil : une chose nouvelle attend
//! l'humain ou a échoué, ou les agents d'un projet ont tous fini. Chaque chose
//! ne se dit qu'une fois.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use binome_core::protocol::AgentState;
use binome_langue::tr;
use binome_store::bilan::Fini;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::resume::regles::{Lieu, Ligne};

/// Un agent qui passe la main à un autre, ou reprend un message en attente,
/// n'a pas fini : on attend ce calme avant de le dire.
const CALME: Duration = Duration::from_secs(2);
/// Ce qui ne se voit pas dans la trace (un flux, une carte) se relit à ce rythme.
const RYTHME: Duration = Duration::from_secs(20);

/// Ce qui se lit sans rien ouvrir : si elle change, le projet se relit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Trace {
    pub(super) demandes: Vec<String>,
    pub(super) agents: Vec<(String, AgentState, bool)>,
    /// Un tour plus bref que deux regards se voit ici.
    pub(super) changements: u64,
}

impl Trace {
    fn au_travail(&self) -> bool {
        use AgentState::{Starting, Thinking, Waiting};
        let occupe = |e: &AgentState| matches!(e, Starting | Thinking | Waiting);
        self.agents.iter().any(|(_, e, _)| occupe(e))
    }
}

/// Un message fini d'un agent.
#[derive(Debug, Clone)]
pub(super) struct Reponse {
    pub(super) message: String,
    pub(super) auteur: String,
    /// Tel qu'il se montre.
    pub(super) nom: String,
    pub(super) quand: OffsetDateTime,
}

/// Les réponses des agents parmi les messages finis ; `sous` : les agents de passage.
pub(super) fn reponses(
    finis: &[Fini],
    sous: &HashSet<String>,
    nom: impl Fn(&str) -> String,
) -> Vec<Reponse> {
    let agents = finis
        .iter()
        .filter(|m| m.genre == "agent" && !m.erreur && !sous.contains(&m.auteur));
    let reponse = |m: &Fini| {
        Some(Reponse {
            message: m.id.clone(),
            auteur: m.auteur.clone(),
            nom: nom(&m.nom),
            quand: OffsetDateTime::parse(&m.quand, &Rfc3339).ok()?,
        })
    };
    agents.filter_map(reponse).collect()
}

/// Ce qu'on vient de relire d'un projet.
#[derive(Debug, Default)]
pub(super) struct Vu {
    pub(super) attentes: Vec<Ligne>,
    pub(super) echecs: Vec<Ligne>,
    /// Dans l'ordre ; ni les pannes, ni les agents de passage, qui rendent
    /// compte à leur flux.
    pub(super) reponses: Vec<Reponse>,
}

/// Une notification à envoyer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Avis {
    /// Deux avis de même étiquette : le second remplace le premier.
    pub(super) etiquette: String,
    pub(super) texte: String,
    pub(super) ou: Option<Lieu>,
    /// On attend l'humain : le téléphone se réveille.
    pub(super) presse: bool,
}

/// Le guet d'un projet.
pub(super) struct Suivi {
    trace: Trace,
    change: Instant,
    /// `None` : jamais lu ; ce qui est déjà là ne sonne pas.
    lu: Option<Instant>,
    connues: HashSet<String>,
    /// La dernière réponse dont on a tenu compte.
    repere: OffsetDateTime,
}

fn liste(noms: &[&str]) -> String {
    match noms {
        [] => String::new(),
        [seul] => tr!("{seul} a fini."),
        [debut @ .., dernier] => tr!("{} et {dernier} ont fini.", debut.join(", ")),
    }
}

impl Suivi {
    pub(super) fn nouveau(maintenant: Instant, repere: OffsetDateTime) -> Self {
        Self {
            trace: Trace::default(),
            change: maintenant,
            lu: None,
            connues: HashSet::new(),
            repere,
        }
    }

    /// Faut-il relire le projet maintenant ?
    pub(super) fn a_lire(&mut self, trace: Trace, maintenant: Instant) -> bool {
        if trace != self.trace {
            self.trace = trace;
            self.change = maintenant;
            return true;
        }
        let Some(lu) = self.lu else {
            return true;
        };
        let pose = self.change + CALME;
        (lu < pose && maintenant >= pose) || maintenant >= lu + RYTHME
    }

    /// Ce qui est nouveau dans ce qu'on vient de relire.
    pub(super) fn nouveautes(&mut self, vu: Vu, maintenant: Instant) -> Vec<Avis> {
        let premiere = self.lu.replace(maintenant).is_none();
        let avant = std::mem::take(&mut self.connues);
        let presses = vu.attentes.into_iter().map(|l| (l, true));
        let lignes = presses.chain(vu.echecs.into_iter().map(|l| (l, false)));
        let mut avis = Vec::new();
        for (l, presse) in lignes {
            if !premiere && !avant.contains(&l.cle) {
                avis.push(Avis {
                    etiquette: l.cle.clone(),
                    texte: l.texte,
                    ou: l.ou,
                    presse,
                });
            }
            self.connues.insert(l.cle);
        }
        if premiere {
            self.repere = vu.reponses.last().map_or(self.repere, |r| r.quand);
        } else if !self.trace.au_travail() && maintenant >= self.change + CALME {
            avis.extend(self.fini(&vu.reponses));
        }
        avis
    }

    /// Plus aucun agent ne travaille : un seul avis pour tous ceux qui ont
    /// répondu depuis le dernier.
    fn fini(&mut self, reponses: &[Reponse]) -> Option<Avis> {
        let neuves: Vec<_> = reponses.iter().filter(|r| r.quand > self.repere).collect();
        let derniere = neuves.last()?;
        self.repere = derniere.quand;
        // Chacun une fois, à la place de sa dernière réponse.
        let rangs: BTreeMap<&str, usize> = neuves
            .iter()
            .enumerate()
            .map(|(i, r)| (r.auteur.as_str(), i))
            .collect();
        let noms: Vec<_> = neuves
            .iter()
            .enumerate()
            .filter(|(i, r)| rangs[r.auteur.as_str()] == *i)
            .map(|(_, r)| r.nom.as_str())
            .collect();
        Some(Avis {
            etiquette: format!("fin:{}", derniere.message),
            texte: liste(&noms),
            ou: Some(Lieu::Message(derniere.message.clone())),
            presse: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);
    const T0: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn trace(etat: AgentState) -> Trace {
        Trace {
            demandes: vec![],
            agents: vec![("a".into(), etat, false)],
            changements: 0,
        }
    }

    fn ligne(cle: &str) -> Ligne {
        Ligne {
            cle: cle.into(),
            texte: format!("Texte {cle}."),
            quand: None,
            ou: Some(Lieu::Flux("f".into())),
        }
    }

    fn reponse(id: &str, auteur: &str, s: i64) -> Reponse {
        Reponse {
            message: id.into(),
            auteur: auteur.into(),
            nom: auteur.to_uppercase(),
            quand: T0 + time::Duration::seconds(s),
        }
    }

    fn repondu(l: &[(&str, &str, i64)]) -> Vu {
        Vu {
            reponses: l.iter().map(|(i, a, s)| reponse(i, a, *s)).collect(),
            ..Vu::default()
        }
    }

    fn textes(l: &[Avis]) -> Vec<&str> {
        l.iter().map(|a| a.texte.as_str()).collect()
    }

    #[test]
    fn only_the_answers_of_the_main_agents_count() {
        let fini = |id: &str, auteur: &str, genre: &str, erreur: bool, quand: &str| Fini {
            id: id.into(),
            auteur: auteur.into(),
            nom: auteur.into(),
            genre: genre.into(),
            erreur,
            quand: quand.into(),
        };
        let q = "1970-01-01T00:00:05Z";
        let finis = [
            fini("m1", "a", "agent", false, q),
            fini("m2", "toi", "human", false, q),
            fini("m3", "a", "agent", true, q),
            fini("m4", "sous", "agent", false, q),
            fini("m5", "a", "agent", false, "hier"),
        ];
        let lues = reponses(
            &finis,
            &HashSet::from(["sous".to_string()]),
            str::to_uppercase,
        );
        let lues: Vec<_> = lues
            .iter()
            .map(|r| {
                (
                    r.message.as_str(),
                    r.auteur.as_str(),
                    r.nom.as_str(),
                    r.quand,
                )
            })
            .collect();
        assert_eq!(lues, [("m1", "a", "A", T0 + 5 * S)]);
    }

    #[test]
    fn what_was_there_before_stays_quiet_and_each_thing_rings_once() {
        let t = Instant::now();
        let mut s = Suivi::nouveau(t, T0);
        let vu = |attentes: &[&str], echecs: &[&str]| Vu {
            attentes: attentes.iter().map(|c| ligne(c)).collect(),
            echecs: echecs.iter().map(|c| ligne(c)).collect(),
            reponses: vec![],
        };
        assert_eq!(s.nouveautes(vu(&["1"], &["e1"]), t), []);
        let neufs = s.nouveautes(vu(&["1", "2"], &["e1", "e2"]), t);
        assert_eq!(textes(&neufs), ["Texte 2.", "Texte e2."]);
        assert_eq!((neufs[0].presse, neufs[1].presse), (true, false));
        assert_eq!(neufs[0].etiquette, "2");
        assert_eq!(neufs[0].ou, Some(Lieu::Flux("f".into())));
        assert_eq!(s.nouveautes(vu(&["1", "2"], &["e1", "e2"]), t), []);
        // Réglée, puis de retour : c'est une autre fois.
        assert_eq!(s.nouveautes(vu(&["1"], &[]), t), []);
        assert_eq!(textes(&s.nouveautes(vu(&["1", "2"], &[]), t)), ["Texte 2."]);
    }

    #[test]
    fn the_project_is_read_when_it_moves_then_once_calm_then_now_and_then() {
        let t = Instant::now();
        let mut s = Suivi::nouveau(t, T0);
        assert!(s.a_lire(Trace::default(), t), "jamais lu");
        s.nouveautes(Vu::default(), t + 3 * S);
        assert!(!s.a_lire(Trace::default(), t + 3 * S), "déjà calme");
        let t = t + 4 * S;
        assert!(s.a_lire(trace(AgentState::Thinking), t));
        s.nouveautes(Vu::default(), t);
        assert!(!s.a_lire(trace(AgentState::Thinking), t + S));
        assert!(s.a_lire(trace(AgentState::Thinking), t + CALME), "calme");
        s.nouveautes(Vu::default(), t + CALME);
        assert!(!s.a_lire(trace(AgentState::Thinking), t + CALME + S));
        assert!(!s.a_lire(trace(AgentState::Thinking), t + CALME + RYTHME - S));
        assert!(s.a_lire(trace(AgentState::Thinking), t + CALME + RYTHME));
    }

    #[test]
    fn the_end_is_told_once_everyone_is_calm() {
        let t = Instant::now();
        let mut s = Suivi::nouveau(t, T0);
        let vieux = ("m0", "a", 5);
        s.a_lire(trace(AgentState::Idle), t);
        assert_eq!(s.nouveautes(repondu(&[vieux]), t + CALME), []);
        assert_eq!(s.repere, T0 + time::Duration::seconds(5));
        assert_eq!(s.nouveautes(repondu(&[vieux]), t + CALME), [], "d'avant");

        let tout = [
            vieux,
            ("m1", "a", 6),
            ("m2", "b", 7),
            ("m3", "c", 8),
            ("m4", "b", 9),
        ];
        for etat in [
            AgentState::Starting,
            AgentState::Thinking,
            AgentState::Waiting,
        ] {
            s.a_lire(trace(etat), t);
            assert_eq!(s.nouveautes(repondu(&tout), t + 9 * S), [], "{etat:?}");
        }
        s.a_lire(trace(AgentState::Idle), t + 10 * S);
        assert_eq!(s.nouveautes(repondu(&tout), t + 11 * S), [], "trop tôt");
        let fin = s.nouveautes(repondu(&tout), t + 12 * S);
        assert_eq!(textes(&fin), ["A, C et B ont fini."]);
        assert_eq!(fin[0].etiquette, "fin:m4");
        assert_eq!(fin[0].ou, Some(Lieu::Message("m4".into())));
        assert!(!fin[0].presse);
        assert_eq!(s.nouveautes(repondu(&tout), t + 13 * S), []);
        let seul = s.nouveautes(repondu(&[("m5", "a", 10)]), t + 14 * S);
        assert_eq!(textes(&seul), ["A a fini."]);
        assert_eq!(liste(&["A", "B"]), "A et B ont fini.");
        assert_eq!(liste(&[]), "");
    }
}
