//! Les tests attrapent-ils les défauts (voir `docs/qualite.md` § 4) ? Une fois
//! les tests d'une version réussis, de petits défauts sont glissés un à un dans
//! ses lignes changées, sur la copie figée, et les tests repartent. Celui
//! qu'aucun test ne voit revient à l'agent.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use binome_core::Actor;
use binome_core::defauts::{self, Defaut};
use binome_core::essais;
use binome_core::recettes::{Recette, Recettes, TESTER};
use binome_langue::{dire, texte, tr};
use binome_store::apercus::{Detection, EtatDetection, EtatTests};
use binome_store::heritage::DEFECT_MINUTES;
use similar::{ChangeTag, TextDiff};

use super::{Room, Table, copie, dossier_copie, est_bonne, releve};
use crate::chat::Instance;
use crate::recettes::execution::{self, Etat, Execution};

/// Au plus tant de défauts essayés, et de fichiers changés regardés.
const DEFAUTS_MAX: usize = 50;
pub(super) const FICHIERS_MAX: usize = 50;
/// Quand aucune ligne changée ne se prête à un défaut.
const RIEN: &str = texte!("Rien à essayer dans les lignes changées depuis le dernier commit.");
/// Un défaut peut faire tourner les tests sans fin : au-delà de trois fois leur
/// durée et de ce délai, il est attrapé.
const MARGE: Duration = Duration::from_secs(5);

/// Les fichiers changés de la version, tels qu'ils étaient au dernier commit.
pub(super) type Avant = Result<Vec<(String, String)>, String>;

/// Des défauts en train d'être essayés.
pub(super) struct Eprouvee {
    pub(super) version: String,
    pub(super) arret: Arc<AtomicBool>,
    pub(super) execution: Option<Arc<Execution>>,
}

impl Table {
    /// Arrête l'essai des défauts, s'il y en a un.
    pub(super) fn couper_detection(&mut self) {
        let Some(e) = self.eprouvee.take() else {
            return;
        };
        e.arret.store(true, Ordering::Relaxed);
        if let Some(x) = &e.execution {
            x.arreter();
        }
        if let Some(d) = self.detection(&e.version) {
            d.etat = EtatDetection::Coupee;
        }
    }

    fn detection(&mut self, id: &str) -> Option<&mut Detection> {
        self.trouver(id)?.detection.as_mut()
    }

    /// Celle de `arret`, si elle n'a pas été coupée.
    fn la_mienne(&mut self, arret: &Arc<AtomicBool>) -> Option<&mut Eprouvee> {
        self.eprouvee
            .as_mut()
            .filter(|e| Arc::ptr_eq(&e.arret, arret))
    }
}

/// Les lignes de `apres` que `avant` n'avait pas ; la première est 1.
fn lignes_neuves(avant: &str, apres: &str) -> Vec<usize> {
    TextDiff::configure()
        .timeout(Duration::from_secs(1))
        .diff_lines(avant, apres)
        .iter_all_changes()
        .filter(|c| c.tag() == ChangeTag::Insert)
        .filter_map(|c| c.new_index())
        .map(|i| i + 1)
        .collect()
}

/// Un fichier de code dont les lignes changées se regardent.
pub(super) fn a_eprouver(chemin: &str) -> bool {
    let nom = chemin.rsplit('/').next().unwrap_or(chemin);
    essais::a_lire(nom)
}

/// Les défauts à glisser dans la copie.
fn preparer(cible: &Path, avant: &[(String, String)], max: usize) -> Result<Vec<Defaut>, String> {
    let tests = releve::relever(cible).map_err(|e| tr!("Copie illisible : {e}."))?;
    let mut par_ligne = Vec::new();
    for (fichier, avant) in avant {
        // Un fichier de tests n'est pas à éprouver ; en Rust, les tests sont
        // souvent au bas du code.
        let Ok(texte) = copie::lire(cible, fichier) else {
            continue;
        };
        if tests.contains_key(fichier) && !texte.contains("#[cfg(test)]") {
            continue;
        }
        let neuves = lignes_neuves(avant, &texte);
        par_ligne.extend(defauts::chercher(fichier, &texte, &neuves));
    }
    Ok(defauts::choisir(par_ligne, max))
}

/// Combien de défauts tiennent dans ce temps.
fn combien(budget: Duration, duree: f64) -> usize {
    let n = budget.as_secs_f64() / duree.max(0.05);
    (n as usize).min(DEFAUTS_MAX)
}

/// Ce que l'agent lit des défauts qu'aucun test n'a vus.
fn a_l_agent(d: &Detection) -> String {
    let liste: Vec<String> = d
        .survivants
        .iter()
        .map(|s| {
            tr!(
                "- {} ligne {} : `{}` devenu `{}`",
                s.fichier,
                s.ligne,
                s.avant,
                s.apres
            )
        })
        .collect();
    tr!(
        "Binome a glissé {} petits défauts, un à un, dans une copie du code changé ; aucun test n'a vu ceux-ci :\n{}\n\nÉcris ou renforce un test qui les attrape, d'après ce que l'humain a demandé, puis relance avec tester_version. Si l'un d'eux ne change vraiment rien, dis-le en une phrase.",
        d.essayes,
        liste.join("\n")
    )
}

impl Room {
    /// Éprouve les tests de `id` sans que personne ne l'ait demandé : une
    /// bonne version, en conteneur seulement. Un code abîmé peut faire
    /// n'importe quoi : sur le PC, l'humain décide.
    pub(super) fn eprouver_seul(&self, id: &str) {
        let minutes = self.chat().effective_project().map(|p| p.defect_minutes);
        let pret = self.epreuves(|t| {
            t.trouver(id)
                .filter(|v| est_bonne(v) && !v.tests.instables && v.detection.is_none())
                .map(|v| Instance::de_cle(&v.agent))
        });
        let (Some(minutes @ 1..), Some(agent)) = (minutes, pret) else {
            return;
        };
        let (me, id) = (self.me.clone(), id.to_string());
        tokio::spawn(async move {
            let Some(room) = me.upgrade() else { return };
            if let Ok(Some(_)) = room.chat().moteur_des_recettes(Some(&agent)).await
                && let Err(e) = room.lancer_detection(&id, minutes, true)
            {
                tracing::debug!("tests non éprouvés : {e}");
            }
        });
    }

    /// L'humain le demande.
    pub(super) fn eprouver(&self, id: &str) -> Result<(), String> {
        let regle = self.chat().effective_project().map(|p| p.defect_minutes);
        let minutes = regle.filter(|m| *m != 0).unwrap_or(DEFECT_MINUTES.defaut);
        self.lancer_detection(id, minutes, false)
    }

    fn lancer_detection(&self, id: &str, minutes: u32, seul: bool) -> Result<(), String> {
        if self.lecture_seule() {
            return Err(tr!("Le projet est ouvert en lecture seule.").into());
        }
        if self.is_closed() || self.chat().is_archived() {
            return Err(dire(crate::recettes::ARCHIVE).into());
        }
        let (recettes, recette) = self.recette_tester()?;
        let arret = Arc::new(AtomicBool::new(false));
        let essai = self.changer_epreuves(|t| {
            let avant = t.avant.clone().filter(|(v, _)| v == id);
            let (_, avant) = avant.ok_or(tr!(
                "Le code de cette version n'est plus là : relance ses tests."
            ))?;
            if seul && avant.is_err() {
                return Err(tr!("Sans dépôt Git, rien ne dit ce qui a changé."));
            }
            if t.eprouvee.is_some() {
                return Err(tr!("Ses tests sont déjà à l'épreuve."));
            }
            let v = t.trouver(id).filter(|v| v.tests.etat == EtatTests::Reussis);
            let v = v.ok_or(tr!("Ses tests doivent d'abord réussir."))?;
            if v.tests.commande != recette.commande {
                return Err(tr!(
                    "La recette « tester » a changé : relance d'abord les tests."
                ));
            }
            v.detection = Some(Detection {
                etat: EtatDetection::EnCours,
                prevus: 0,
                essayes: 0,
                survivants: Vec::new(),
                raison: String::new(),
            });
            let essai = Essai {
                version: id.into(),
                agent: Instance::de_cle(&v.agent),
                cible: dossier_copie(self.chat().store(), &self.id),
                recettes,
                recette,
                duree: v.tests.duree.unwrap_or_default(),
                budget: en_minutes(minutes),
                arret: Arc::clone(&arret),
                seul,
            };
            t.eprouvee = Some(Eprouvee {
                version: id.into(),
                arret,
                execution: None,
            });
            Ok((essai, avant))
        });
        let (essai, avant) = essai.map_err(String::from)?;
        let copie = Arc::clone(&self.atelier.epreuves.copie);
        let me = self.me.clone();
        tokio::spawn(async move {
            let _tour = copie.lock().await;
            let fini = match avant {
                Ok(avant) => essai.courir(&me, avant).await,
                Err(raison) => Err(raison),
            };
            if let Some(room) = me.upgrade() {
                room.detection_finie(&essai, fini);
            }
        });
        Ok(())
    }

    fn detection_finie(&self, essai: &Essai, fini: Result<(), String>) {
        let d = self.changer_epreuves(|t| {
            t.la_mienne(&essai.arret)?;
            t.eprouvee = None;
            if essai.seul && fini.as_ref().is_err_and(|r| r == dire(RIEN)) {
                t.trouver(&essai.version)?.detection = None;
                return None;
            }
            let d = t.detection(&essai.version)?;
            d.etat = EtatDetection::Finie;
            if let Err(raison) = fini {
                d.etat = EtatDetection::Absente;
                d.raison = raison;
            }
            Some(d.clone())
        });
        let Some(d) = d.filter(|d| d.essayes != 0) else {
            return;
        };
        self.mesurer_detection(&essai.version, &d);
        if !d.survivants.is_empty() {
            self.chat().deliver_relais(
                &Actor::system(),
                &a_l_agent(&d),
                std::slice::from_ref(&essai.agent),
            );
        }
    }
}

fn en_minutes(m: u32) -> Duration {
    Duration::from_secs(60 * u64::from(m))
}

struct Essai {
    version: String,
    agent: Instance,
    cible: PathBuf,
    recettes: Recettes,
    recette: Recette,
    /// Ce qu'ont duré ses tests, en secondes.
    duree: f64,
    budget: Duration,
    arret: Arc<AtomicBool>,
    /// Personne ne l'a demandé : n'avoir rien à essayer ne se dit pas.
    seul: bool,
}

impl Essai {
    /// Essaie chaque défaut, tant qu'il reste du temps.
    async fn courir(&self, me: &Weak<Room>, avant: Vec<(String, String)>) -> Result<(), String> {
        let debut = Instant::now();
        let max = combien(self.budget, self.duree);
        if max == 0 {
            return Err(tr!("Les tests durent plus longtemps que le temps donné à cet essai (Réglages, Versions montrées).").into());
        }
        let cible = self.cible.clone();
        let prets = tokio::task::spawn_blocking(move || preparer(&cible, &avant, max));
        let prets = prets.await.map_err(|e| e.to_string())??;
        if prets.is_empty() {
            return Err(dire(RIEN).into());
        }
        self.noter(me, |d| d.prevus = prets.len() as u32);
        for d in prets {
            if debut.elapsed() >= self.budget {
                break;
            }
            let ecrire = |t: &str| {
                copie::reecrire(&self.cible, &d.fichier, t)
                    .map_err(|e| tr!("La copie ne s'écrit pas : {e}."))
            };
            let Ok(texte) = copie::lire(&self.cible, &d.fichier) else {
                continue;
            };
            let Some(abime) = d.glisser(&texte) else {
                continue;
            };
            ecrire(&abime)?;
            let vu = self.vu(me, &d.fichier).await;
            ecrire(&texte)?;
            let vu = vu?;
            self.noter(me, |x| {
                x.essayes += 1;
                if !vu {
                    x.survivants.push(d);
                }
            });
        }
        Ok(())
    }

    fn noter(&self, me: &Weak<Room>, f: impl FnOnce(&mut Detection)) {
        let Some(room) = me.upgrade() else { return };
        room.changer_epreuves(|t| {
            if t.la_mienne(&self.arret).is_some()
                && let Some(d) = t.detection(&self.version)
            {
                f(d);
            }
        });
    }

    /// Lance les tests sur la copie abîmée : voient-ils le défaut ?
    async fn vu(&self, me: &Weak<Room>, fichier: &str) -> Result<bool, String> {
        let e = Execution::nouvelle(
            TESTER,
            self.recette.sur(&[fichier.to_string()]),
            Some(&self.agent),
            Some(self.cible.clone()),
        );
        {
            let room = me.upgrade().ok_or(tr!("Le projet est fermé."))?;
            let mien = room.epreuves(|t| {
                let x = t.la_mienne(&self.arret);
                x.map(|x| x.execution = Some(Arc::clone(&e))).is_some()
            });
            // Arrêté entre deux défauts : l'essai finit là.
            if !mien {
                return Err(tr!("Arrêté.").into());
            }
            execution::demarrer(me.clone(), Arc::clone(&e), self.recettes.clone(), None);
        }
        let delai = patience(self.duree);
        borner(&e, delai).await;
        ont_vu(e.etat(), e.code().is_some())
            .ok_or_else(|| tr!("Les tests ne partent plus : {}", e.resume()))
    }
}

/// Un défaut peut faire tourner les tests sans fin : on n'attend pas plus.
fn patience(duree: f64) -> Duration {
    Duration::from_secs_f64(duree * 3.0) + MARGE
}

/// Attend la fin, et l'impose passé ce délai.
pub(super) async fn borner(e: &Execution, delai: Duration) {
    if !e.attendre(delai).await {
        e.arreter();
        e.finie().await;
    }
}

/// Les tests ont-ils vu le défaut ? `None` : rien n'a tourné, ce n'est pas lui.
fn ont_vu(etat: Etat, code: bool) -> Option<bool> {
    match etat {
        Etat::Reussie => Some(false),
        Etat::Echouee if !code => None,
        _ => Some(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_given_is_in_minutes() {
        assert_eq!(en_minutes(0), Duration::ZERO);
        assert_eq!(en_minutes(5), Duration::from_secs(300));
        assert_eq!(patience(10.0), Duration::from_secs(30) + MARGE);
    }

    #[test]
    fn tests_that_did_not_run_saw_nothing() {
        assert_eq!(ont_vu(Etat::Reussie, true), Some(false));
        assert_eq!(ont_vu(Etat::Echouee, true), Some(true));
        assert_eq!(ont_vu(Etat::Echouee, false), None);
        assert_eq!(ont_vu(Etat::TropLongue, false), Some(true));
    }

    #[test]
    fn new_lines_are_numbered_from_one() {
        assert_eq!(lignes_neuves("", "a\nb\n"), [1, 2]);
        assert_eq!(lignes_neuves("a\nb\nc\n", "a\nX\nc\nd\n"), [2, 4]);
        assert_eq!(lignes_neuves("a\n", "a\n"), [0; 0]);
        assert_eq!(lignes_neuves("a\nb\n", "a\n"), [0; 0]);
    }

    #[test]
    fn as_many_as_the_time_allows() {
        let min = Duration::from_secs(60);
        assert_eq!(combien(min, 20.0), 3);
        assert_eq!(combien(min, 61.0), 0);
        assert_eq!(combien(min, 1.0), DEFAUTS_MAX);
        assert_eq!(combien(Duration::from_secs(1), 0.0), 20);
    }

    #[test]
    fn only_the_code_receives_defects() {
        let d = tempfile::tempdir().unwrap();
        let poser = |nom: &str, t: &str| std::fs::write(d.path().join(nom), t).unwrap();
        poser("a.py", "x = a == b\ny = c < d\n");
        poser("test_a.py", "def test_a():\n    x = a == b\n");
        poser(
            "b.rs",
            "a == b\n#[cfg(test)]\nmod t {\n#[test]\nfn t() { a == b }\n}\n",
        );
        let avant = |l: &[(&str, &str)]| -> Vec<(String, String)> {
            l.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        let tout = avant(&[
            ("a.py", "x = a == b\n"),
            ("test_a.py", ""),
            ("b.rs", ""),
            ("absent.py", ""),
        ]);
        let l = preparer(d.path(), &tout, 9).unwrap();
        let vus: Vec<_> = l
            .iter()
            .map(|d| (d.fichier.as_str(), d.ligne, d.apres.as_str()))
            .collect();
        assert_eq!(vus, [("a.py", 2, "y = c <= d"), ("b.rs", 1, "a != b")]);
        assert_eq!(preparer(d.path(), &tout, 1).unwrap().len(), 1);
    }
}
