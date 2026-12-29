//! L'accès depuis un autre appareil : ses réglages, et les appareils que
//! l'humain a associés. Voir `docs/acces-distant.md`.
//!
//! `appareils.json` est à côté de `reglages.json`. Il ne garde qu'une
//! empreinte de chaque jeton : le lire ne donne pas accès au moteur.

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::reseau::normalize_host;
use crate::{Result, Store};

/// Au plus autant d'aperçus d'applications ouverts à distance à la fois.
pub const APERCUS_MAX: u8 = 8;
/// Longueur maximale du nom d'un appareil.
pub const NOM_MAX: usize = 60;

/// Comment l'appareil joint le PC en HTTPS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// Tailscale Serve fournit le nom et le certificat, dans le réseau privé
    /// de l'humain ; le moteur n'écoute toujours que sur le PC.
    Tailscale,
    /// Le moteur écoute sur une adresse du réseau local, avec un certificat
    /// fait ici, à installer sur l'appareil.
    #[default]
    Certificat,
}

/// Les réglages de l'accès distant ; fermé par défaut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccesDistant {
    pub actif: bool,
    pub mode: Mode,
    /// Le nom du PC : `pc.exemple.ts.net`, ou son adresse IP sur le réseau
    /// local en mode certificat.
    pub nom: String,
    /// Nombre d'aperçus montrés à distance en même temps, un port chacun.
    pub apercus: u8,
}

impl Default for AccesDistant {
    fn default() -> Self {
        Self {
            actif: false,
            mode: Mode::default(),
            nom: String::new(),
            apercus: 3,
        }
    }
}

impl AccesDistant {
    /// Vérifie les réglages et normalise le nom.
    pub fn valider(mut self) -> Result<Self, String> {
        if self.apercus > APERCUS_MAX {
            return Err(tr!("au plus {APERCUS_MAX} aperçus à distance"));
        }
        let saisi = self.nom.trim();
        if saisi.is_empty() {
            if self.actif {
                return Err(tr!("il faut le nom ou l'adresse du PC").into());
            }
            self.nom = String::new();
            return Ok(self);
        }
        let nom =
            normalize_host(saisi).ok_or_else(|| tr!("« {saisi} » n'est pas un nom de machine"))?;
        let ip = nom.parse::<std::net::IpAddr>().ok();
        if nom == "localhost" || nom.ends_with(".localhost") || ip.is_some_and(|i| i.is_loopback())
        {
            return Err(tr!("« {nom} » désigne ce PC pour lui-même"));
        }
        match (self.mode, ip) {
            (Mode::Certificat, None) => {
                return Err(tr!("en mode certificat, donne l'adresse IP du PC").into());
            }
            (Mode::Certificat, Some(ip)) if !est_privee(ip) => {
                return Err(tr!("« {nom} » n'est pas une adresse de réseau privé"));
            }
            (Mode::Tailscale, Some(_)) => {
                return Err(tr!("avec Tailscale, donne le nom du PC, pas son adresse").into());
            }
            _ => {}
        }
        self.nom = nom;
        Ok(self)
    }
}

/// Une adresse IPv4 d'un réseau privé, ou de Tailscale (100.64.0.0/10).
pub fn est_privee(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private() || (a == 100 && (64..128).contains(&b))
        }
        std::net::IpAddr::V6(_) => false,
    }
}

/// Un appareil associé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Appareil {
    pub id: String,
    pub nom: String,
    /// Qui s'en sert, d'après ce qu'il a dit en l'associant.
    #[serde(default)]
    pub personne: String,
    /// SHA-256 du jeton, en hexadécimal.
    empreinte: String,
    pub associe_le: String,
    #[serde(default)]
    pub vu_le: Option<String>,
    /// Peut changer les réglages, les secrets et supprimer ; non par défaut.
    #[serde(default)]
    pub reglages: bool,
    /// Peut ouvrir un terminal ; non par défaut (`docs/terminal.md`).
    #[serde(default)]
    pub terminal: bool,
    /// Celui du propriétaire : il peut tout ce que peut le PC, et associer
    /// d'autres appareils ; non par défaut.
    #[serde(default)]
    pub proprietaire: bool,
}

fn empreinte(jeton: &str) -> String {
    Sha256::digest(jeton.as_bytes())
        .iter()
        .map(|o| format!("{o:02x}"))
        .collect()
}

/// Un nom saisi, sur une ligne et pas trop long.
fn court(nom: &str) -> String {
    let net: String = nom
        .chars()
        .filter(|c| !c.is_control())
        .take(NOM_MAX)
        .collect();
    net.trim().into()
}

impl Appareil {
    /// Dit qui se sert de cet appareil.
    pub fn a(mut self, personne: &str) -> Self {
        self.personne = court(personne);
        self
    }

    pub fn nouveau(id: &str, nom: &str, jeton: &str, date: &str) -> Self {
        let nom = court(nom);
        Self {
            id: id.into(),
            nom: if nom.is_empty() {
                tr!("Appareil").into()
            } else {
                nom
            },
            personne: String::new(),
            empreinte: empreinte(jeton),
            associe_le: date.into(),
            vu_le: None,
            reglages: false,
            terminal: false,
            proprietaire: false,
        }
    }
}

/// L'appareil de ce jeton. Les empreintes se comparent sans risque : elles
/// ne disent rien du jeton qui manque.
pub fn trouver<'a>(appareils: &'a [Appareil], jeton: &str) -> Option<&'a Appareil> {
    let e = empreinte(jeton);
    appareils.iter().find(|a| a.empreinte == e)
}

impl Store {
    fn fichier_appareils(&self) -> std::path::PathBuf {
        self.root().join("appareils.json")
    }

    /// Les appareils associés ; aucun si le fichier manque.
    pub fn appareils(&self) -> Result<Vec<Appareil>> {
        match std::fs::read(self.fichier_appareils()) {
            Ok(octets) => Ok(serde_json::from_slice(&octets)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn garder_appareils(&self, appareils: &[Appareil]) -> Result<()> {
        crate::write_atomic(
            &self.fichier_appareils(),
            &serde_json::to_vec_pretty(appareils)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acces(mode: Mode, nom: &str) -> AccesDistant {
        AccesDistant {
            actif: true,
            mode,
            nom: nom.into(),
            ..Default::default()
        }
    }

    #[test]
    fn ferme_par_defaut() {
        let a: AccesDistant = serde_json::from_str("{}").unwrap();
        assert_eq!(a, AccesDistant::default());
        assert!(!a.actif);
        assert_eq!((a.mode, a.apercus), (Mode::Certificat, 3));
        assert!(a.valider().is_ok(), "sans nom tant qu'il est fermé");
    }

    #[test]
    fn le_nom_est_verifie_selon_le_mode() {
        let ok = |m, n: &str| acces(m, n).valider().unwrap().nom;
        assert_eq!(
            ok(Mode::Tailscale, " PC.Exemple.ts.net. "),
            "pc.exemple.ts.net"
        );
        for ip in [
            "192.168.1.20",
            "10.0.0.1",
            "172.16.4.4",
            "100.64.0.1",
            "100.127.9.9",
        ] {
            assert_eq!(ok(Mode::Certificat, ip), ip);
        }
        let non = |m, n: &str| acces(m, n).valider().unwrap_err();
        assert!(non(Mode::Tailscale, " ").contains("il faut le nom"));
        assert!(non(Mode::Tailscale, "a b").contains("n'est pas un nom"));
        assert!(non(Mode::Tailscale, "192.168.1.2").contains("pas son adresse"));
        for local in ["localhost", "x.localhost", "127.0.0.1", "::1"] {
            assert!(non(Mode::Certificat, local).contains("lui-même"), "{local}");
        }
        assert!(non(Mode::Certificat, "pc.local").contains("adresse IP"));
        for dehors in [
            "8.8.8.8",
            "100.63.0.1",
            "100.128.0.1",
            "101.64.0.1",
            "2001:db8::1",
        ] {
            let e = non(Mode::Certificat, dehors);
            assert!(e.contains("réseau privé"), "{dehors}");
        }
        let trop = AccesDistant {
            apercus: APERCUS_MAX + 1,
            ..Default::default()
        };
        assert!(trop.valider().is_err());
        let juste = AccesDistant {
            apercus: APERCUS_MAX,
            nom: "  ".into(),
            ..Default::default()
        };
        assert_eq!(juste.valider().unwrap().nom, "");
    }

    #[test]
    fn une_liste_d_appareils_illisible_n_est_pas_une_liste_vide() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert!(store.appareils().unwrap().is_empty());
        std::fs::create_dir(store.fichier_appareils()).unwrap();
        assert!(store.appareils().is_err());
    }

    #[test]
    fn un_appareil_se_retrouve_par_son_jeton_jamais_ecrit() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert!(store.appareils().unwrap().is_empty());
        let a = Appareil::nouveau("1", "  Téléphone\n ", "jeton-a", "2026-12-22T00:00:00Z");
        assert_eq!(a.nom, "Téléphone");
        assert!(!a.reglages && !a.terminal, "le plus sûr par défaut");
        let b = Appareil::nouveau("2", &"x".repeat(80), "jeton-b", "");
        assert_eq!(b.nom.len(), NOM_MAX);
        assert_eq!(Appareil::nouveau("3", " \t", "c", "").nom, "Appareil");
        // Associé avant qu'on demande qui s'en sert : le fichier se lit encore.
        assert_eq!(a.personne, "");
        assert_eq!(a.clone().a(" Léa\n ").personne, "Léa");
        let ancien =
            serde_json::json!({ "id": "1", "nom": "T", "empreinte": "e", "associeLe": "" });
        let lu: Appareil = serde_json::from_value(ancien).unwrap();
        assert_eq!((lu.personne.as_str(), lu.reglages), ("", false));
        assert!(!lu.terminal);
        store.garder_appareils(&[a, b]).unwrap();
        let brut = std::fs::read_to_string(dir.path().join("appareils.json")).unwrap();
        assert!(!brut.contains("jeton-a"), "{brut}");
        let lus = store.appareils().unwrap();
        assert_eq!(trouver(&lus, "jeton-b").unwrap().id, "2");
        assert_eq!(trouver(&lus, "jeton-A"), None);
        assert_eq!(
            trouver(&lus, &lus[0].empreinte),
            None,
            "l'empreinte n'ouvre rien"
        );
        assert_eq!(empreinte("abc").len(), 64);
        std::fs::write(dir.path().join("appareils.json"), "{").unwrap();
        assert!(
            store.appareils().is_err(),
            "abîmé : on ne l'écrase pas en silence"
        );
    }
}
