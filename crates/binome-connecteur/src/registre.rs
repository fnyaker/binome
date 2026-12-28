//! Les machines inscrites, au serveur.
//!
//! Le fichier ne garde que des empreintes : le lire ne permet pas de se faire
//! passer pour une machine. Les codes restent en mémoire : redémarrer le
//! serveur les annule.

use std::io;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::time::Instant;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::invitation::Code;
use crate::{Empreinte, Erreur, Refus, Result, prive};

/// Longueur maximale du nom d'une machine, en caractères.
const NOM_MAX: usize = 40;
/// Le nom de la machine du serveur lui-même.
const RESERVE: &str = "serveur";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub id: String,
    /// Unique parmi les machines encore inscrites.
    pub nom: String,
    /// Inscrite sans personne devant elle : un serveur de plus, pas un PC.
    #[serde(default)]
    pub worker: bool,
    empreinte: Empreinte,
    pub inscrite_le: String,
    pub vue_le: String,
    #[serde(default)]
    pub revoquee_le: Option<String>,
    /// Ceux de sa dernière connexion.
    #[serde(default)]
    pub moyens: Moyens,
}

/// Ce que la machine offre à Binome : le plafond choisi par son humain, pas
/// forcément tout ce qu'elle a. Rien ne le prouve au serveur.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Moyens {
    pub coeurs: u32,
    pub memoire_mo: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Contenu {
    machines: Vec<Machine>,
    #[serde(skip)]
    codes: Vec<(Empreinte, Instant)>,
}

#[derive(Debug)]
pub struct Registre {
    chemin: PathBuf,
    contenu: Mutex<Contenu>,
}

fn maintenant() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("une date de notre ère")
}

/// Un nom comme les veut `binome_machines::verifier_nom` (minuscules, chiffres
/// et tirets), et pas déjà pris.
fn nom_libre(voulu: &str, machines: &[Machine]) -> String {
    let sans_accents = voulu.nfd().filter(|c| !is_combining_mark(*c));
    let mut net = String::new();
    for c in sans_accents.flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            net.push(c);
        } else if !net.ends_with('-') {
            net.push('-');
        }
    }
    let base = match net.trim_matches('-') {
        "" => "pc",
        nom => nom,
    };
    // Que de l'ASCII : un octet par caractère.
    let court = |max: usize| base[..base.len().min(max)].trim_end_matches('-');
    let pris = |n: &str| n == RESERVE || machines.iter().any(|m| m.active() && m.nom == n);
    let suites = (2..).map(|i| {
        let suite = format!("-{i}");
        court(NOM_MAX - suite.len()).to_owned() + &suite
    });
    std::iter::once(court(NOM_MAX).to_owned())
        .chain(suites)
        .find(|n| !pris(n))
        .expect("les numéros ne manquent pas")
}

impl Machine {
    pub fn active(&self) -> bool {
        self.revoquee_le.is_none()
    }
}

impl Registre {
    /// Un fichier abîmé est une erreur, jamais un registre vide.
    pub fn ouvrir(chemin: PathBuf) -> io::Result<Self> {
        let contenu = match std::fs::read(&chemin) {
            Ok(json) => serde_json::from_slice(&json)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Contenu::default(),
            Err(e) => return Err(e),
        };
        Ok(Self {
            chemin,
            contenu: Mutex::new(contenu),
        })
    }

    fn garder(&self, contenu: &Contenu) -> io::Result<()> {
        prive::ecrire(&self.chemin, &serde_json::to_vec_pretty(contenu)?)
    }

    pub fn machines(&self) -> Vec<Machine> {
        self.contenu.lock().unwrap().machines.clone()
    }

    pub fn active(&self, id: &str) -> bool {
        let c = self.contenu.lock().unwrap();
        c.machines.iter().any(|m| m.id == id && m.active())
    }

    /// Un code neuf, bon pour une seule machine et pendant `duree`.
    pub(crate) fn code(&self, duree: Duration) -> Result<Code> {
        let mut hasard = [0; 16];
        rustls::crypto::aws_lc_rs::default_provider()
            .secure_random
            .fill(&mut hasard)
            .map_err(|_| Erreur::Chiffrement(tr!("pas de hasard disponible").into()))?;
        let mut c = self.contenu.lock().unwrap();
        let ici = Instant::now();
        c.codes.retain(|(_, fin)| *fin > ici);
        c.codes.push((Empreinte::de(&hasard), ici + duree));
        Ok(Code(hasard))
    }

    /// Une machine se présente. `empreinte` est prouvée par TLS.
    ///
    /// Déjà inscrite, elle entre même si elle montre encore son code : la
    /// réponse à son inscription a pu se perdre. `worker` : personne devant.
    pub(crate) fn presenter(
        &self,
        empreinte: Empreinte,
        (nom, worker): (&str, bool),
        code: Option<&Code>,
        moyens: Moyens,
    ) -> Result<Machine, Refus> {
        let mut c = self.contenu.lock().unwrap();
        if let Some(m) = c.machines.iter_mut().find(|m| m.empreinte == empreinte) {
            if !m.active() {
                return Err(Refus::Revoquee);
            }
            m.vue_le = maintenant();
            m.moyens = moyens;
            let m = m.clone();
            if let Err(e) = self.garder(&c) {
                tracing::warn!("date de passage de « {} » non gardée : {e}", m.nom);
            }
            return Ok(m);
        }
        let code = Empreinte::de(&code.ok_or(Refus::Inconnue)?.0);
        let ici = Instant::now();
        let place = c
            .codes
            .iter()
            .position(|(e, fin)| *e == code && *fin > ici)
            .ok_or(Refus::CodeInvalide)?;
        let machine = Machine {
            id: uuid::Uuid::new_v4().to_string(),
            nom: nom_libre(nom, &c.machines),
            worker,
            empreinte,
            inscrite_le: maintenant(),
            vue_le: maintenant(),
            revoquee_le: None,
            moyens,
        };
        c.machines.push(machine.clone());
        // Le code ne s'use que si l'inscription est gardée.
        if let Err(e) = self.garder(&c) {
            c.machines.pop();
            tracing::error!("inscription de « {} » non gardée : {e}", machine.nom);
            return Err(Refus::Indisponible);
        }
        c.codes.remove(place);
        Ok(machine)
    }

    /// La machine était encore là à l'instant.
    pub(crate) fn vue(&self, id: &str) -> io::Result<()> {
        let mut c = self.contenu.lock().unwrap();
        if let Some(m) = c.machines.iter_mut().find(|m| m.id == id) {
            m.vue_le = maintenant();
        }
        self.garder(&c)
    }

    /// Faux si aucune machine inscrite n'a cet identifiant. Pour revenir, la
    /// machine devra s'inscrire avec une autre clé.
    pub(crate) fn revoquer(&self, id: &str) -> io::Result<bool> {
        let mut c = self.contenu.lock().unwrap();
        let Some(i) = c.machines.iter().position(|m| m.id == id && m.active()) else {
            return Ok(false);
        };
        c.machines[i].revoquee_le = Some(maintenant());
        // Même si l'écriture échoue, elle reste retirée jusqu'au redémarrage.
        self.garder(&c)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registre() -> (tempfile::TempDir, Registre) {
        crate::surveiller::surveiller(Duration::from_secs(60));
        let d = tempfile::tempdir().unwrap();
        let r = Registre::ouvrir(d.path().join("machines.json")).unwrap();
        (d, r)
    }

    const DUREE: Duration = Duration::from_secs(600);
    const RIEN: Moyens = Moyens {
        coeurs: 0,
        memoire_mo: 0,
    };

    #[test]
    fn les_derniers_moyens_annonces_se_gardent() {
        let (d, r) = registre();
        let a = Empreinte::de(b"a");
        let moyens = |coeurs| Moyens {
            coeurs,
            memoire_mo: 2048,
        };
        let code = r.code(DUREE).unwrap();
        let m = r
            .presenter(a, ("PC", false), Some(&code), moyens(8))
            .unwrap();
        assert_eq!(m.moyens, moyens(8));
        // L'humain a baissé le plafond du PC, qui revient.
        let m = r.presenter(a, ("PC", false), None, moyens(4)).unwrap();
        assert_eq!(m.moyens, moyens(4));
        let relu = Registre::ouvrir(d.path().join("machines.json")).unwrap();
        assert_eq!(relu.machines(), [m]);
    }

    /// Elle l'a dit en s'inscrivant : la suite n'y change rien.
    #[test]
    fn un_worker_se_retient() {
        let (d, r) = registre();
        for (n, worker) in [("a", true), ("b", false)] {
            let (e, code) = (Empreinte::de(n.as_bytes()), r.code(DUREE).unwrap());
            let m = r.presenter(e, (n, worker), Some(&code), RIEN).unwrap();
            assert_eq!(m.worker, worker);
            let m = r.presenter(e, (n, !worker), None, RIEN).unwrap();
            assert_eq!(m.worker, worker);
        }
        let relu = Registre::ouvrir(d.path().join("machines.json")).unwrap();
        assert_eq!(relu.machines(), r.machines());
    }

    #[test]
    fn un_code_ne_sert_qu_une_fois() {
        let (d, r) = registre();
        let (a, b) = (Empreinte::de(b"a"), Empreinte::de(b"b"));
        assert_eq!(
            r.presenter(a, ("PC", false), None, RIEN),
            Err(Refus::Inconnue)
        );
        let faux = Code([0; 16]);
        assert_eq!(
            r.presenter(a, ("PC", false), Some(&faux), RIEN),
            Err(Refus::CodeInvalide)
        );

        let code = r.code(DUREE).unwrap();
        let m = r
            .presenter(a, (" Mon\n PC ", false), Some(&code), RIEN)
            .unwrap();
        assert_eq!(m.nom, "mon-pc");
        assert!(r.active(&m.id));
        assert_eq!(
            r.presenter(b, ("PC", false), Some(&code), RIEN),
            Err(Refus::CodeInvalide)
        );
        // La réponse s'est perdue : elle revient avec le même code.
        assert_eq!(
            r.presenter(a, ("PC", false), Some(&code), RIEN).unwrap().id,
            m.id
        );

        let relu = Registre::ouvrir(d.path().join("machines.json")).unwrap();
        assert_eq!(relu.machines(), r.machines());
        assert_eq!(
            relu.presenter(a, ("PC", false), None, RIEN).unwrap().id,
            m.id
        );
    }

    #[tokio::test(start_paused = true)]
    async fn un_code_se_perime() {
        let (_d, r) = registre();
        let (vieux, presque) = (r.code(DUREE).unwrap(), r.code(DUREE * 2).unwrap());
        tokio::time::advance(DUREE).await;
        let a = Empreinte::de(b"a");
        assert_eq!(
            r.presenter(a, ("", false), Some(&vieux), RIEN),
            Err(Refus::CodeInvalide)
        );
        // Un nouveau code oublie les périmés, pas les autres.
        r.code(DUREE).unwrap();
        assert_eq!(r.contenu.lock().unwrap().codes.len(), 2);
        assert_eq!(
            r.presenter(a, ("", false), Some(&presque), RIEN)
                .unwrap()
                .nom,
            "pc"
        );
    }

    #[test]
    fn revoquee_elle_ne_revient_pas() {
        let (d, r) = registre();
        let a = Empreinte::de(b"a");
        let m = r
            .presenter(a, ("PC", false), Some(&r.code(DUREE).unwrap()), RIEN)
            .unwrap();
        assert!(!r.revoquer("autre").unwrap());
        assert!(r.active(&m.id));
        assert!(r.revoquer(&m.id).unwrap());
        assert!(!r.revoquer(&m.id).unwrap());
        assert!(!r.active(&m.id));
        // Même avec un code neuf.
        let code = r.code(DUREE).unwrap();
        assert_eq!(
            r.presenter(a, ("PC", false), Some(&code), RIEN),
            Err(Refus::Revoquee)
        );
        let relu = Registre::ouvrir(d.path().join("machines.json")).unwrap();
        assert_eq!(
            relu.presenter(a, ("PC", false), None, RIEN),
            Err(Refus::Revoquee)
        );
        // Son nom est libre pour une autre.
        let b = r
            .presenter(Empreinte::de(b"b"), ("PC", false), Some(&code), RIEN)
            .unwrap();
        assert_eq!(b.nom, "pc");
        assert!(!r.active("inconnue"));
    }

    #[test]
    fn une_inscription_non_gardee_n_use_pas_le_code() {
        let (d, r) = registre();
        let code = r.code(DUREE).unwrap();
        // Un dossier à la place du fichier : l'écriture échoue.
        let chemin = d.path().join("machines.json");
        std::fs::create_dir(&chemin).unwrap();
        std::fs::write(chemin.join("x"), "").unwrap();
        let a = Empreinte::de(b"a");
        assert_eq!(
            r.presenter(a, ("PC", false), Some(&code), RIEN),
            Err(Refus::Indisponible)
        );
        assert!(r.machines().is_empty());
        std::fs::remove_dir_all(&chemin).unwrap();
        let m = r.presenter(a, ("PC", false), Some(&code), RIEN).unwrap();
        // Déjà inscrite, elle entre même si la date ne se garde pas.
        std::fs::remove_file(&chemin).unwrap();
        std::fs::create_dir(&chemin).unwrap();
        assert_eq!(r.presenter(a, ("PC", false), None, RIEN).unwrap().id, m.id);
        assert!(r.vue(&m.id).is_err());
        assert!(r.revoquer(&m.id).is_err());
        assert!(!r.active(&m.id));
    }

    #[test]
    fn un_fichier_abime_ne_devient_pas_un_registre_vide() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("machines.json");
        std::fs::write(&chemin, "{").unwrap();
        assert!(Registre::ouvrir(chemin).is_err());
        assert!(Registre::ouvrir(d.path().into()).is_err());
    }

    #[test]
    fn vue_change_la_date_de_celle_la() {
        let (_d, r) = registre();
        for n in ["a", "b"] {
            let code = r.code(DUREE).unwrap();
            r.presenter(Empreinte::de(n.as_bytes()), (n, false), Some(&code), RIEN)
                .unwrap();
        }
        let avant = r.machines();
        std::thread::sleep(Duration::from_millis(2));
        r.vue(&avant[1].id).unwrap();
        let apres = r.machines();
        assert_eq!(apres[0], avant[0]);
        assert!(apres[1].vue_le > avant[1].vue_le);
        r.presenter(Empreinte::de(b"a"), ("a", false), None, RIEN)
            .unwrap();
        assert!(r.machines()[0].vue_le > avant[0].vue_le);
    }

    #[test]
    fn les_noms_sont_ceux_des_machines_et_ne_se_confondent_pas() {
        let (_d, r) = registre();
        let long = "a".repeat(37) + "é b" + &"c".repeat(80);
        for (i, (voulu, eu)) in [
            ("PC", "pc"),
            (" pc ", "pc-2"),
            ("…", "pc-3"),
            ("Tour d'Éléonore_2", "tour-d-eleonore-2"),
            ("serveur", "serveur-2"),
            (&long, &("a".repeat(37) + "e-b")),
            (&long, &("a".repeat(37) + "e-2")),
            (&"x-".repeat(20), &("x-".repeat(19) + "x")),
        ]
        .into_iter()
        .enumerate()
        {
            let code = r.code(DUREE).unwrap();
            let m = r.presenter(Empreinte::de(&[i as u8]), (voulu, false), Some(&code), RIEN);
            let nom = m.unwrap().nom;
            assert_eq!(nom, eu);
            assert!(nom.len() <= 40);
        }
    }
}
