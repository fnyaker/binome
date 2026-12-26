//! Un projet d'essai : un dossier de travail, un dossier partagé en écriture
//! et un autre en lecture seule.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use binome_store::versions::Version;
use serde_json::{Value, json};

use super::*;
use crate::code::actions::Base;

/// Ce que le test change des réglages en cours de route.
#[derive(Clone)]
pub(super) struct Etat {
    pub(super) limite: u64,
    pub(super) refus: Option<String>,
    pub(super) travail: PathBuf,
}

pub(super) struct Banc {
    pub(super) d: tempfile::TempDir,
    pub(super) code: Arc<Code>,
    pub(super) etat: Arc<Mutex<Etat>>,
    annonces: Arc<Mutex<Vec<Value>>>,
}

impl Banc {
    pub(super) fn new() -> Banc {
        let d = tempfile::tempdir().unwrap();
        for n in ["travail", "docs", "lus", "dehors"] {
            std::fs::create_dir(d.path().join(n)).unwrap();
        }
        let etat = Arc::new(Mutex::new(Etat {
            limite: 10_000_000,
            refus: None,
            travail: d.path().join("travail"),
        }));
        let annonces = Arc::new(Mutex::new(Vec::new()));
        let dossiers = [
            ("Docs".to_string(), d.path().join("docs"), true),
            ("Lus".to_string(), d.path().join("lus"), false),
        ];
        let (lu, dit) = (Arc::clone(&etat), Arc::clone(&annonces));
        let code = Code::new(
            d.path().join("versions"),
            Box::new(move || {
                let e = lu.lock().unwrap().clone();
                Ok(Reglages {
                    racines: Racines::nouvelles(&e.travail, &dossiers)?,
                    limite: e.limite,
                    refus: e.refus,
                    reserve: 60,
                })
            }),
            Box::new(move |m| dit.lock().unwrap().push(json!(m))),
        );
        Banc {
            code: Arc::new(code),
            d,
            etat,
            annonces,
        }
    }

    pub(super) fn p(&self, chemin: &str) -> PathBuf {
        let (racine, relatif) = match chemin.strip_prefix("/dossiers/") {
            Some(r) => {
                let (nom, r) = r.split_once('/').unwrap();
                (nom.to_lowercase(), r)
            }
            None => ("travail".into(), chemin),
        };
        self.d.path().join(racine).join(relatif)
    }

    /// Écrit sur le disque sans passer par Binome.
    pub(super) fn poser(&self, chemin: &str, octets: impl AsRef<[u8]>) {
        let p = self.p(chemin);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, octets).unwrap();
    }

    pub(super) fn lire(&self, chemin: &str) -> Option<String> {
        std::fs::read_to_string(self.p(chemin)).ok()
    }

    /// Enregistre comme l'interface : parti de ce que le disque montre.
    pub(super) fn enregistrer(&self, chemin: &str, texte: &str, nom: &str) {
        let base = self.base(chemin);
        self.code
            .enregistrer(chemin, texte, base.as_ref(), nom)
            .unwrap();
    }

    pub(super) fn base(&self, chemin: &str) -> Option<Base> {
        let f = self.code.fichier(chemin).ok()?;
        Some(Base {
            texte: f.texte.unwrap(),
            empreinte: f.empreinte,
        })
    }

    /// Mesure comme au début d'un tour, sans agent au travail.
    pub(super) fn mesurer(&self) {
        let r = self.code.reglages().unwrap();
        self.code
            .en_lot(|h| self.code.mesurer(h, &r, &[], None))
            .unwrap();
    }

    pub(super) fn versions(&self) -> Vec<Version> {
        self.code.versions(None, None, 50).unwrap()
    }

    /// Les versions, la plus récente d'abord : « auteur : titre [fichiers] ».
    pub(super) fn dites(&self) -> Vec<String> {
        self.versions()
            .iter()
            .map(|v| {
                let f: Vec<String> = v
                    .fichiers
                    .iter()
                    .map(|c| format!("{} {} +{} -{}", c.genre.mot(), c.chemin, c.plus, c.moins))
                    .collect();
                format!("{} : {} [{}]", v.auteur.nom, v.titre, f.join(", "))
            })
            .collect()
    }

    /// Ce qui a été annoncé depuis la dernière fois.
    pub(super) fn annonces(&self) -> Vec<Value> {
        std::mem::take(&mut self.annonces.lock().unwrap())
    }

    pub(super) fn regler(&self, f: impl FnOnce(&mut Etat)) {
        f(&mut self.etat.lock().unwrap());
    }
}

/// Une annonce de fichiers, avec leurs versions.
pub(super) fn dit(fichiers: &[&str]) -> Value {
    json!({ "type": "code", "fichiers": fichiers, "versions": true, "git": false, "propositions": false })
}

/// Une erreur en une phrase, et son statut.
pub(super) fn refus<T: std::fmt::Debug>(r: Result<T, Echec>) -> (u16, String) {
    match r.unwrap_err() {
        Echec::Refus(s, t) => (s.as_u16(), t),
        Echec::Conflit(c) => panic!("conflit : {c:?}"),
    }
}
