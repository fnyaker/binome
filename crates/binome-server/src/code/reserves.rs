//! Les fichiers réservés (voir `docs/reserves.md`) : un agent dit sur quoi il
//! travaille, les autres le savent au début de leur tour, et celui qui y écrit
//! quand même est prévenu, comme l'humain. Rien n'est bloqué. Les
//! réservations vivent en mémoire : un moteur relancé les oublie.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use binome_core::fichiers::Chemin;
use binome_langue::tr;
use serde::Serialize;

use super::tours::maintenant;
use super::{Code, verrou};

/// Un agent n'en garde pas plus.
const MAX_RESERVES: usize = 100;
/// Au plus autant de lignes dans ce qu'un agent lit.
const MAX_LIGNES: usize = 30;

/// Un fichier ou un dossier réservé, avec tout ce qu'il contient.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reserve {
    chemin: String,
    agent: String,
    nom: String,
    /// Vide : l'agent ne l'a pas dit.
    pourquoi: String,
    /// RFC 3339.
    depuis: String,
    /// Le dernier signe de vie de l'agent.
    #[serde(skip)]
    vu: Instant,
}

/// Les réservations d'un projet, et ce qu'il reste à en dire aux agents.
#[derive(Debug, Default)]
pub(super) struct Reserves {
    liste: Vec<Reserve>,
    /// Par agent : ce qu'il lira au début de son prochain tour.
    avis: BTreeMap<String, Vec<String>>,
}

/// `dedans` est-il `dossier`, ou dans ce dossier ?
fn couvre(dossier: &str, dedans: &str) -> bool {
    dedans
        .strip_prefix(dossier)
        .is_some_and(|reste| reste.is_empty() || reste.starts_with('/'))
}

impl Reserve {
    /// « src/a.rs », réservé par « Relecteur » (raison).
    fn dite(&self) -> String {
        let raison = match self.pourquoi.as_str() {
            "" => String::new(),
            p => format!(" ({p})"),
        };
        tr!("{}, réservé par « {} »{raison}", self.chemin, self.nom)
    }
}

impl Reserves {
    /// Oublie celles dont l'agent ne donne plus signe de vie. Rend `true`
    /// s'il y en avait.
    fn oublier(&mut self, duree: Option<Duration>, la: Instant) -> bool {
        let avant = self.liste.len();
        if let Some(duree) = duree {
            self.liste
                .retain(|r| la.saturating_duration_since(r.vu) < duree);
        }
        avant != self.liste.len()
    }

    fn prolonger(&mut self, agent: &str, la: Instant) {
        for r in self.liste.iter_mut().filter(|r| r.agent == agent) {
            r.vu = la;
        }
    }

    /// Toutes, ou aucune : le premier chemin déjà pris fait tout refuser.
    fn prendre(
        &mut self,
        (agent, nom): (&str, &str),
        chemins: &[String],
        pourquoi: &str,
        la: Instant,
    ) -> Result<(), String> {
        for c in chemins {
            let prise = self
                .liste
                .iter()
                .find(|r| r.agent != agent && (couvre(&r.chemin, c) || couvre(c, &r.chemin)));
            if let Some(r) = prise {
                return Err(tr!(
                    "Déjà pris : {}. Rien n'est réservé. Vois avec cet agent, ou travaille ailleurs.",
                    r.dite()
                ));
            }
        }
        // Reprise : la nouvelle raison remplace l'ancienne.
        self.liste
            .retain(|r| r.agent != agent || !chemins.contains(&r.chemin));
        if self.liste.iter().filter(|r| r.agent == agent).count() + chemins.len() > MAX_RESERVES {
            return Err(tr!(
                "Un agent réserve {MAX_RESERVES} chemins au plus : réserve plutôt un dossier."
            ));
        }
        let depuis = maintenant();
        for chemin in chemins {
            self.liste.push(Reserve {
                chemin: chemin.clone(),
                agent: agent.into(),
                nom: nom.into(),
                pourquoi: pourquoi.into(),
                depuis: depuis.clone(),
                vu: la,
            });
        }
        self.prolonger(agent, la);
        Ok(())
    }

    /// Rend les chemins libérés ; `chemins` vide : tous ceux de l'agent.
    fn rendre(&mut self, agent: &str, chemins: &[String]) -> Vec<String> {
        let mut rendus = Vec::new();
        self.liste.retain(|r| {
            let part = r.agent == agent && (chemins.is_empty() || chemins.contains(&r.chemin));
            if part {
                rendus.push(r.chemin.clone());
            }
            !part
        });
        rendus
    }

    /// `agent` vient d'écrire dans `chemin` : ce que le fil en dit, si un
    /// autre l'avait réservé. Les deux agents le liront à leur prochain tour.
    fn ecrit(&mut self, (agent, nom): (&str, &str), chemin: &str) -> Option<String> {
        let r = self
            .liste
            .iter()
            .find(|r| r.agent != agent && couvre(&r.chemin, chemin))?;
        let lui = tr!("- Tu as écrit dans {chemin} ({}).", r.dite());
        let siens = self.avis.entry(agent.into()).or_default();
        if siens.contains(&lui) {
            return None;
        }
        siens.push(lui);
        self.avis
            .entry(r.agent.clone())
            .or_default()
            .push(tr!("- « {nom} » a écrit dans {chemin}, que tu as réservé."));
        Some(tr!(
            "« {nom} » a écrit dans {chemin}, que « {} » avait réservé. Les deux seront prévenus à leur prochain tour.",
            r.nom
        ))
    }

    /// Ce que `agent` lit au début de son tour ; ne se dit qu'une fois, sauf
    /// ce qui est encore réservé.
    fn a_dire(&mut self, agent: &str) -> Option<String> {
        let mut dit = Vec::new();
        if let Some(avis) = self.avis.remove(agent) {
            dit.push(tr!(
                "[Binome] Deux agents sur le même fichier : relisez-le et mettez-vous d'accord avant d'y revenir.\n{}",
                avis.join("\n")
            ));
        }
        let autres: Vec<String> = self
            .liste
            .iter()
            .filter(|r| r.agent != agent)
            .map(|r| format!("- {}", r.dite()))
            .collect();
        if !autres.is_empty() {
            let mut lignes = autres[..autres.len().min(MAX_LIGNES)].join("\n");
            if autres.len() > MAX_LIGNES {
                lignes.push_str(&format!("\n- … et {} autres", autres.len() - MAX_LIGNES));
            }
            dit.push(tr!(
                "[Binome] Réservé par d'autres agents, n'y écris pas sans leur accord :\n{lignes}"
            ));
        }
        (!dit.is_empty()).then(|| dit.join("\n\n"))
    }
}

/// Le délai du réglage, en minutes ; `0` : aucune ne se libère seule.
fn delai(minutes: u32) -> Option<Duration> {
    (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
}

impl Code {
    /// Fait `f` sur les réservations encore valables ; `f` rend aussi si elles
    /// ont changé.
    fn sur_reserves<T>(&self, f: impl FnOnce(&mut Reserves, Instant) -> (T, bool)) -> T {
        let duree = self.reglages().ok().and_then(|r| delai(r.reserve));
        let la = Instant::now();
        let (rendu, change) = {
            let mut reserves = verrou(&self.reserves);
            let perimees = reserves.oublier(duree, la);
            let (rendu, change) = f(&mut reserves, la);
            (rendu, change || perimees)
        };
        if change {
            self.annoncer_reserves();
        }
        rendu
    }

    pub(crate) fn reserves(&self) -> Vec<Reserve> {
        self.sur_reserves(|r, _| (r.liste.clone(), false))
    }

    pub(crate) fn reserver(
        &self,
        agent: (&str, &str),
        chemins: &[String],
        pourquoi: &str,
    ) -> Result<(), String> {
        self.sur_reserves(|r, la| {
            let fait = r.prendre(agent, chemins, pourquoi, la);
            let change = fait.is_ok();
            (fait, change)
        })
    }

    /// Libère ces chemins de l'agent, ou tous. Rend ceux qui l'étaient.
    pub(crate) fn liberer(&self, agent: &str, chemins: &[String]) -> Vec<String> {
        self.sur_reserves(|r, _| {
            let rendus = r.rendre(agent, chemins);
            let change = !rendus.is_empty();
            (rendus, change)
        })
    }

    /// Oublie celles des agents partis. `la` : l'agent est encore du projet.
    pub(crate) fn garder_reserves(&self, la: &dyn Fn(&str) -> bool) {
        self.sur_reserves(|r, _| {
            let avant = r.liste.len();
            r.liste.retain(|x| la(&x.agent));
            r.avis.retain(|agent, _| la(agent));
            ((), avant != r.liste.len())
        });
    }

    /// L'agent a écrit dans ces fichiers. Rend ce que le fil doit en dire.
    pub(crate) fn a_ecrit(&self, agent: (&str, &str), chemins: &[String]) -> Vec<String> {
        // Le cas courant, à chaque outil d'un agent : rien n'est réservé.
        if verrou(&self.reserves).liste.is_empty() {
            return Vec::new();
        }
        self.sur_reserves(|r, _| {
            let dits = chemins.iter().filter_map(|c| r.ecrit(agent, c)).collect();
            (dits, false)
        })
    }

    /// L'agent commence un tour : ses réservations tiennent, et il lit
    /// celles des autres.
    pub(crate) fn avis_reserves(&self, agent: &str) -> Option<String> {
        self.sur_reserves(|r, la| {
            r.prolonger(agent, la);
            (r.a_dire(agent), false)
        })
    }
}

/// Les chemins qu'un agent donne, comme le projet les nomme.
pub(super) fn chemins(bruts: &[&str]) -> Result<Vec<String>, String> {
    let mut lus = Vec::new();
    for brut in bruts {
        let chemin = Chemin::lire(brut.trim_end_matches('/'))
            .map_err(|e| format!("« {brut} » : {e}"))?
            .texte();
        if !lus.contains(&chemin) {
            lus.push(chemin);
        }
    }
    Ok(lus)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: (&str, &str) = ("a", "Ada");
    const B: (&str, &str) = ("b", "Bob");

    fn v(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    fn prises(r: &Reserves) -> Vec<(&str, &str)> {
        let dites = r.liste.iter();
        dites
            .map(|r| (r.agent.as_str(), r.chemin.as_str()))
            .collect()
    }

    #[test]
    fn the_delay_is_in_minutes_and_zero_is_none() {
        assert_eq!(delai(2), Some(Duration::from_secs(120)));
        assert_eq!(delai(0), None);
    }

    #[test]
    fn a_path_covers_itself_and_what_it_holds() {
        assert!(couvre("src", "src"));
        assert!(couvre("src", "src/a.rs"));
        assert!(!couvre("src", "srcs/a.rs"));
        assert!(!couvre("src/a.rs", "src"));
    }

    #[test]
    fn a_taken_path_refuses_the_whole_request() {
        let la = Instant::now();
        let mut r = Reserves::default();
        r.prendre(A, &v(&["src/a.rs"]), "refonte", la).unwrap();
        for pris in ["src/a.rs", "src"] {
            let refus = r.prendre(B, &v(&["b.txt", pris]), "", la).unwrap_err();
            assert_eq!(
                refus,
                "Déjà pris : src/a.rs, réservé par « Ada » (refonte). Rien n'est réservé. Vois avec cet agent, ou travaille ailleurs."
            );
        }
        assert_eq!(prises(&r), [("a", "src/a.rs")]);
        r.prendre(B, &v(&["src/b.rs"]), "", la).unwrap();
        // Le même agent reprend, avec une autre raison.
        r.prendre(A, &v(&["src/a.rs"]), "tests", la).unwrap();
        assert_eq!(prises(&r), [("b", "src/b.rs"), ("a", "src/a.rs")]);
        assert_eq!(r.liste[1].pourquoi, "tests");
    }

    #[test]
    fn an_agent_holds_a_hundred_paths_at_most() {
        let la = Instant::now();
        let mut r = Reserves::default();
        let cent: Vec<String> = (0..100).map(|i| format!("f{i}")).collect();
        r.prendre(A, &cent, "", la).unwrap();
        assert!(
            r.prendre(A, &v(&["de-trop"]), "", la)
                .unwrap_err()
                .contains("réserve plutôt un dossier")
        );
        r.prendre(B, &v(&["b"]), "", la).unwrap();
        r.prendre(A, &cent, "encore", la).unwrap();
        assert_eq!(r.liste.len(), 101);
    }

    #[test]
    fn an_agent_gives_back_its_own_paths_only() {
        let la = Instant::now();
        let mut r = Reserves::default();
        r.prendre(A, &v(&["x", "y", "z"]), "", la).unwrap();
        r.prendre(B, &v(&["b"]), "", la).unwrap();
        assert_eq!(r.rendre("a", &v(&["y", "b"])), ["y"]);
        assert_eq!(r.rendre("a", &[]), ["x", "z"]);
        assert_eq!(prises(&r), [("b", "b")]);
    }

    #[test]
    fn a_silent_agent_loses_its_paths() {
        let la = Instant::now();
        let min = |n: u64| Duration::from_secs(n * 60);
        let mut r = Reserves::default();
        r.prendre(A, &v(&["a"]), "", la).unwrap();
        r.prendre(B, &v(&["b"]), "", la).unwrap();
        assert!(!r.oublier(None, la + min(1000)));
        assert!(!r.oublier(Some(min(60)), la + min(59)));
        r.prolonger("a", la + min(30));
        assert!(r.oublier(Some(min(60)), la + min(60)));
        assert_eq!(prises(&r), [("a", "a")]);
    }

    #[test]
    fn writing_in_a_taken_file_warns_both_once() {
        let la = Instant::now();
        let mut r = Reserves::default();
        r.prendre(A, &v(&["src"]), "refonte", la).unwrap();
        assert_eq!(r.ecrit(A, "src/a.rs"), None);
        assert_eq!(r.ecrit(B, "b.txt"), None);
        assert_eq!(
            r.ecrit(B, "src/a.rs").unwrap(),
            "« Bob » a écrit dans src/a.rs, que « Ada » avait réservé. Les deux seront prévenus à leur prochain tour."
        );
        assert_eq!(r.ecrit(B, "src/a.rs"), None);
        assert_eq!(
            r.a_dire("a").unwrap(),
            "[Binome] Deux agents sur le même fichier : relisez-le et mettez-vous d'accord avant d'y revenir.\n- « Bob » a écrit dans src/a.rs, que tu as réservé."
        );
        assert_eq!(r.a_dire("a"), None);
        let b = r.a_dire("b").unwrap();
        assert!(b.contains("- Tu as écrit dans src/a.rs (src, réservé par « Ada » (refonte))."));
        assert_eq!(
            r.a_dire("b").unwrap(),
            "[Binome] Réservé par d'autres agents, n'y écris pas sans leur accord :\n- src, réservé par « Ada » (refonte)"
        );
        assert!(b.ends_with(&r.a_dire("b").unwrap()));
    }

    #[test]
    fn a_long_list_is_cut() {
        let la = Instant::now();
        let mut r = Reserves::default();
        let n = |n| (0..n).map(|i| format!("f{i}")).collect::<Vec<_>>();
        r.prendre(A, &n(30), "", la).unwrap();
        assert!(!r.a_dire("b").unwrap().contains('…'));
        r.prendre(A, &n(32), "", la).unwrap();
        let dit = r.a_dire("b").unwrap();
        assert!(dit.ends_with("- … et 2 autres"), "{dit}");
        assert_eq!(dit.lines().count(), 32);
    }

    #[test]
    fn paths_are_named_as_the_project_does() {
        assert_eq!(
            chemins(&["src/", "/projet/src", "a.rs"]).unwrap(),
            ["src", "a.rs"]
        );
        assert!(
            chemins(&["../dehors"])
                .unwrap_err()
                .starts_with("« ../dehors » : ")
        );
    }
}
