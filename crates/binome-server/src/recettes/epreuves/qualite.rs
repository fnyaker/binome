//! Ce que valent les tests complets (voir `docs/qualite.md`) : ceux qui ont
//! disparu, ceux qui ne vérifient rien, ceux qui changent d'avis sur le même
//! code, et les bugs qu'ils ont laissé passer.

use binome_core::essais::{self, Recul};
use binome_core::{Actor, new_id};
use binome_langue::{texte, tr};
use binome_store::apercus::{Detection, EtatTests, VersionMontree};
use binome_store::qualite::{Bug, Genre, Mesure, Qualite};
use serde_json::Value;

use super::{Table, est_bonne, message, releve};
use crate::chat::Instance;
use crate::chat::now_rfc3339;
use crate::mcp::{opt_text_arg, text_arg};
use crate::room::{ENGINE_CONN, Room};

/// Une liste plus longue ne se lit pas.
const LISTE_MAX: usize = 50;
const RESUME_MAX: usize = 300;

pub(super) const INSTABLES: &str = texte!(
    "Ces mêmes tests ont donné un autre résultat sur ce même code : l'un d'eux est instable. Trouve lequel et répare-le (attente, heure, ordre, hasard), sans le relancer jusqu'à ce qu'il passe ni le mettre de côté."
);

/// Ce que l'agent lit quand ses tests passent, mais que certains manquent.
pub(super) fn reculs(v: &VersionMontree) -> String {
    let lignes: Vec<String> = v.reculs.iter().map(en_mots).collect();
    tr!(
        "Les tests complets ont réussi, mais des tests ont été retirés ou changés depuis la dernière version que l'humain a trouvée bonne. Remets ceux qui n'auraient pas dû changer ; pour les autres, dis en une phrase pourquoi : l'humain l'accepte dans la carte Aperçu.\n{}",
        lignes.join("\n")
    )
}

fn en_mots(r: &Recul) -> String {
    let mut out = Vec::new();
    for (quoi, l) in [
        (tr!("retiré"), &r.tests),
        (tr!("mis de côté"), &r.ecartes),
        (tr!("vérification retirée ou changée"), &r.verifications),
    ] {
        out.extend(l.iter().map(|l| format!("- {} : {quoi} : {l}", r.fichier)));
    }
    out.truncate(LISTE_MAX);
    out.join("\n")
}

impl Table {
    /// Note le résultat des tests sur ce code ; `true` : l'autre fois, il était
    /// différent.
    pub(super) fn passer(&mut self, empreinte: u64, etat: EtatTests) -> bool {
        let reussi = match etat {
            EtatTests::Reussis => true,
            EtatTests::Echoues => false,
            _ => return false,
        };
        self.passages
            .insert(empreinte, reussi)
            .is_some_and(|avant| avant != reussi)
    }
}

/// Les tests relevés pour `releve` sont ceux que l'humain connaît : cette
/// version-là est bonne, et il a vu ce qui leur manque.
fn font_foi(v: &VersionMontree, releve: &str) -> bool {
    releve == v.id && est_bonne(v) && !v.reculs_a_voir()
}

/// Ce que les tests ont perdu. Déjà accepté tel quel, il n'est pas redemandé.
fn noter_reculs(v: &mut VersionMontree, reculs: Vec<Recul>) {
    v.reculs_vus &= v.reculs == reculs;
    v.reculs = reculs;
}

/// L'humain l'a trouvée bonne, et ses tests ont réussi.
fn prete(v: &VersionMontree) -> bool {
    est_bonne(v) && v.tests.etat == EtatTests::Reussis
}

impl Room {
    /// Lit les tests du projet pour la version `id`, et ce qu'ils ont perdu
    /// depuis la dernière que l'humain a trouvée bonne.
    pub(super) async fn relever_tests(&self, id: &str) {
        let garde = self
            .chat()
            .effective_project()
            .is_some_and(|p| p.tests_guard);
        let Ok(racines) = self.racines_recettes() else {
            return;
        };
        let source = racines.travail().to_path_buf();
        let lus = tokio::task::spawn_blocking(move || releve::relever(&source)).await;
        let Ok(Ok(releves)) = lus else { return };
        let connus = self.chat().store().tests_connus(&self.id);
        // La toute première version : rien à comparer.
        let premiere = connus.is_none();
        let mut reculs = connus
            .filter(|_| garde)
            .map(|c| essais::comparer(&c, &releves))
            .unwrap_or_default();
        for r in &mut reculs {
            r.tests.truncate(LISTE_MAX);
            r.ecartes.truncate(LISTE_MAX);
            r.verifications.truncate(LISTE_MAX);
        }
        reculs.truncate(LISTE_MAX);
        let creux = releves
            .iter()
            .flat_map(|(f, r)| r.creux.iter().map(move |t| format!("{f} : {t}")));
        let creux: Vec<String> = creux.take(LISTE_MAX).collect();
        let nombre = essais::compter(&releves);
        if premiere {
            self.garder_connus(&releves);
        }
        self.changer_epreuves(|t| {
            if let Some(v) = t.trouver(id) {
                noter_reculs(v, reculs);
                v.creux = creux;
                v.nombre = nombre;
            }
            t.releve = Some((id.into(), releves));
        });
    }

    fn garder_connus(&self, r: &essais::Releves) {
        if let Err(e) = self.chat().store().garder_tests_connus(&self.id, r) {
            tracing::warn!("tests du projet non gardés : {e}");
        }
    }

    /// Les tests de la dernière version deviennent ceux que l'humain connaît,
    /// s'il l'a trouvée bonne et a vu ce qui leur manque.
    pub(super) fn connaitre_tests(&self) {
        let connus = self.epreuves(|t| {
            let v = t.versions().first()?.clone();
            let (id, r) = t.releve.as_ref()?;
            font_foi(&v, id).then(|| r.clone())
        });
        if let Some(r) = connus {
            self.garder_connus(&r);
        }
    }

    /// L'humain accepte que ces tests aient changé ; `false` : plus rien à
    /// accepter dans cette version.
    pub(super) fn accepter_reculs(&self, id: &str) -> bool {
        let v = self.changer_epreuves(|t| {
            let v = t.trouver(id).filter(|v| v.reculs_a_voir())?;
            v.reculs_vus = true;
            Some(v.clone())
        });
        let Some(v) = v else { return false };
        self.connaitre_tests();
        if prete(&v) {
            let texte = tr!(
                "L'humain accepte ce qui a changé dans les tests : la version montrée est prête à commiter."
            );
            self.chat()
                .deliver_relais(&Actor::system(), texte, &[Instance::de_cle(&v.agent)]);
        }
        true
    }

    fn changer_qualite<T>(&self, f: impl FnOnce(&mut Qualite) -> T) -> T {
        // Une écriture à la fois.
        let _tour = self.atelier.epreuves.qualite.lock().unwrap();
        let store = self.chat().store();
        let mut q = store.qualite(&self.id);
        let rendu = f(&mut q);
        if let Err(e) = store.garder_qualite(&self.id, &q) {
            tracing::warn!("qualité des tests non gardée : {e}");
        }
        rendu
    }

    /// Un passage complet de plus dans l'histoire des tests.
    pub(super) fn mesurer(&self, v: &VersionMontree) {
        let (EtatTests::Reussis | EtatTests::Echoues, Some(duree)) = (v.tests.etat, v.tests.duree)
        else {
            return;
        };
        let mesure = Mesure {
            quand: now_rfc3339(),
            version: v.id.clone(),
            etat: v.tests.etat,
            duree,
            tests: v.nombre,
            creux: v.creux.len() as u32,
            instable: v.tests.instables,
            defauts: 0,
            survivants: 0,
        };
        self.changer_qualite(|q| q.mesures.push(mesure));
        self.annoncer_montrees();
    }

    /// Ce que ses tests ont attrapé s'ajoute à leur dernier passage.
    pub(super) fn mesurer_detection(&self, version: &str, d: &Detection) {
        self.changer_qualite(|q| {
            if let Some(m) = q.mesures.iter_mut().rfind(|m| m.version == version) {
                m.defauts = d.essayes;
                m.survivants = d.survivants.len() as u32;
            }
        });
        self.annoncer_montrees();
    }

    /// Qui affiche la qualité la relit.
    fn annoncer_montrees(&self) {
        let versions = self.epreuves(|t| t.versions().clone());
        self.broadcast_json(ENGINE_CONN, &message(&versions));
    }

    /// L'humain signale un bug : ce que l'agent doit en faire.
    pub(super) fn noter_echappe(&self, texte: &str) -> &'static str {
        let resume = texte.trim().chars().take(RESUME_MAX).collect();
        let bug = Bug {
            id: new_id(),
            quand: now_rfc3339(),
            resume,
            genre: Genre::Inconnu,
            test: String::new(),
        };
        self.changer_qualite(|q| q.bugs.push(bug));
        self.annoncer_montrees();
        tr!(
            " C'est un bug : écris d'abord un test qui échoue à cause de lui, corrige ensuite, puis dis avec noter_bug quel test l'attrape."
        )
    }

    /// Outil `noter_bug` : le test qui attrape maintenant un bug. Il complète
    /// le dernier que l'humain a signalé, ou en ajoute un.
    pub(crate) fn noter_bug(&self, args: &Value) -> Result<String, String> {
        let test = text_arg(args, "test")?.trim();
        let resume = opt_text_arg(args, "resume")?.unwrap_or_default().trim();
        let genre: Genre = serde_json::from_value(args["genre"].clone())
            .ok()
            .filter(|g| *g != Genre::Inconnu)
            .ok_or(tr!(
                "« genre » vaut exemple, limites, parcours, image, moment ou autre."
            ))?;
        if test.is_empty() {
            return Err(tr!("« test » nomme le test qui échouait avant ta correction.").into());
        }
        let court = |t: &str| t.chars().take(RESUME_MAX).collect::<String>();
        let fini = self.changer_qualite(|q| {
            if let Some(b) = q.bugs.iter_mut().rev().find(|b| b.test.is_empty()) {
                b.test = court(test);
                b.genre = genre;
                if b.resume.is_empty() {
                    b.resume = court(resume);
                }
                return true;
            }
            if resume.is_empty() {
                return false;
            }
            q.bugs.push(Bug {
                id: new_id(),
                quand: now_rfc3339(),
                resume: court(resume),
                genre,
                test: court(test),
            });
            true
        });
        if !fini {
            return Err(
                tr!("L'humain n'a pas signalé de bug : dis lequel avec « resume ».").into(),
            );
        }
        self.annoncer_montrees();
        Ok(tr!("Noté dans la carte Qualité.").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn version(choix: &str, vus: bool) -> VersionMontree {
        serde_json::from_value(json!({
            "id": "v", "quand": "", "recette": "montrer", "agent": "a1", "nom": "A",
            "question": "", "avis": { "choix": choix, "texte": "", "quand": "" },
            "reculs": [{ "fichier": "a", "tests": ["t"], "ecartes": [], "verifications": [] }], "reculsVus": vus,
        }))
        .unwrap()
    }

    #[test]
    fn only_a_good_version_whose_changes_were_seen_is_trusted() {
        assert!(font_foi(&version("bon", true), "v"));
        assert!(!font_foi(&version("bon", false), "v"));
        assert!(!font_foi(&version("changer", true), "v"));
        assert!(!font_foi(&version("bon", true), "autre"));
        // Prête, seulement avec des tests réussis.
        for (choix, etat, voulu) in [
            ("bon", EtatTests::Reussis, true),
            ("bon", EtatTests::Echoues, false),
            ("changer", EtatTests::Reussis, false),
        ] {
            let mut v = version(choix, true);
            v.tests.etat = etat;
            assert_eq!(prete(&v), voulu);
        }
    }

    #[test]
    fn what_was_accepted_is_asked_again_only_if_it_changes() {
        let mut v = version("bon", true);
        let memes = v.reculs.clone();
        noter_reculs(&mut v, memes);
        assert!(!v.reculs_a_voir());
        noter_reculs(&mut v, vec![Recul::default()]);
        assert!(v.reculs_a_voir());
        assert_eq!(v.reculs, [Recul::default()]);
    }
}
