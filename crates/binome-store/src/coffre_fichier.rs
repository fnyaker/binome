//! Le coffre d'un serveur, qui n'a pas de trousseau de bureau : toutes les
//! valeurs dans un seul fichier chiffré, et la clé ailleurs. Voir
//! `docs/coffre-serveur.md`.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use binome_langue::tr;
use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::coffre::Trousseau;

/// Le secret systemd qui porte la clé (`LoadCredential=coffre-cle:…`).
const SECRET_SYSTEMD: &str = "coffre-cle";
const FORMAT: u32 = 1;
/// Chiffré avec le contenu : un fichier d'un autre usage ne s'ouvre pas ici.
const USAGE: &[u8] = b"binome-coffre-1";

/// La clé du coffre, prête à servir. Ni affichable, ni copiable.
pub struct CleCoffre(XChaCha20Poly1305);

impl CleCoffre {
    /// La clé d'un fichier : 64 caractères hexadécimaux, lisibles du compte seul.
    pub fn lire(chemin: &Path) -> Result<Self, String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let infos = fs::metadata(chemin).map_err(|e| illisible(chemin, e))?;
            if infos.permissions().mode() & 0o077 != 0 {
                return Err(binome_langue::tr!(
                    "La clé du coffre est ouverte à d'autres comptes. Ferme-la : chmod 600 {}",
                    chemin.display()
                ));
            }
        }
        Self::sans_verifier_les_droits(chemin)
    }

    /// La clé que systemd remet au service, dans `$CREDENTIALS_DIRECTORY`. Il
    /// en règle lui-même les droits, par une ACL que le mode montre mal.
    pub fn du_service(dossier: &Path) -> Result<Self, String> {
        Self::sans_verifier_les_droits(&dossier.join(SECRET_SYSTEMD))
    }

    fn sans_verifier_les_droits(chemin: &Path) -> Result<Self, String> {
        let texte = fs::read_to_string(chemin).map_err(|e| illisible(chemin, e))?;
        de_hexa(texte.trim())
            .and_then(|octets| XChaCha20Poly1305::new_from_slice(&octets).ok())
            .map(Self)
            .ok_or_else(|| {
                tr!(
                    "La clé du coffre ({}) n'est pas une clé : il faut 64 caractères hexadécimaux. Remets-la depuis ta sauvegarde.",
                    chemin.display()
                )
            })
    }
}

fn illisible(chemin: &Path, e: std::io::Error) -> String {
    tr!(
        "La clé du coffre ({}) ne se lit pas : {e}",
        chemin.display()
    )
}

/// Le fichier tel qu'il est sur le disque : seul `contenu` compte, et il est
/// chiffré, noms des secrets compris.
#[derive(Serialize, Deserialize)]
struct Enveloppe {
    format: u32,
    nonce: String,
    contenu: String,
}

/// Un trousseau dans un fichier chiffré (XChaCha20-Poly1305). Relu à chaque
/// opération et remplacé d'un seul coup ; un fichier qui ne s'ouvre pas n'est
/// jamais écrasé.
pub struct TrousseauFichier {
    chemin: PathBuf,
    cle: CleCoffre,
}

type Valeurs = BTreeMap<String, String>;

impl TrousseauFichier {
    pub fn new(chemin: impl Into<PathBuf>, cle: CleCoffre) -> Self {
        let chemin = chemin.into();
        // Entier : son dossier se nomme toujours.
        let chemin = std::path::absolute(&chemin).unwrap_or(chemin);
        Self { chemin, cle }
    }

    fn erreur(&self, quoi: impl std::fmt::Display) -> String {
        tr!("Le coffre ({}) {quoi}", self.chemin.display())
    }

    fn abime(&self) -> String {
        self.erreur(tr!("est abîmé : remets-le depuis ta sauvegarde."))
    }

    fn valeurs(&self) -> Result<Valeurs, String> {
        let brut = match fs::read(&self.chemin) {
            Ok(brut) => brut,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Valeurs::new()),
            Err(e) => return Err(self.erreur(tr!("ne se lit pas : {e}"))),
        };
        let e: Enveloppe = serde_json::from_slice(&brut).map_err(|_| self.abime())?;
        if e.format > FORMAT {
            return Err(self.erreur(tr!("vient d'une version plus récente de Binome.")));
        }
        let nonce = de_hexa(&e.nonce)
            .and_then(|n| XNonce::try_from(n.as_slice()).ok())
            .ok_or_else(|| self.abime())?;
        // Plus court que son sceau (16 octets), il a été coupé.
        let msg = de_hexa(&e.contenu)
            .filter(|c| c.len() >= 16)
            .ok_or_else(|| self.abime())?;
        let clair = Payload {
            msg: &msg,
            aad: USAGE,
        };
        let clair = self.cle.0.decrypt(&nonce, clair).map_err(|_| {
            self.erreur(
                tr!("ne s'ouvre pas avec cette clé : ce n'est pas la sienne, ou le fichier a changé. Remets la clé ou le coffre depuis ta sauvegarde."),
            )
        })?;
        serde_json::from_slice(&clair).map_err(|_| self.abime())
    }

    /// Relit, change et réécrit sous un verrou : deux programmes n'effacent pas
    /// ce que l'autre vient d'écrire. Ne change rien
    /// si le coffre ne s'ouvre pas.
    fn modifier(&self, changer: impl FnOnce(&mut Valeurs)) -> Result<(), String> {
        let ecrire = || -> std::io::Result<Result<(), String>> {
            let dossier = self.chemin.parent().ok_or(ErrorKind::InvalidInput)?;
            let mut creer = fs::DirBuilder::new();
            creer.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut creer, 0o700);
            creer.create(dossier)?;
            // À part : le coffre lui-même est remplacé à chaque écriture.
            let mut verrou = self.chemin.clone().into_os_string();
            verrou.push(".verrou");
            let verrou = File::create(verrou)?;
            verrou.lock()?;
            let mut valeurs = match self.valeurs() {
                Ok(valeurs) => valeurs,
                Err(e) => return Ok(Err(e)),
            };
            changer(&mut valeurs);
            self.remplacer(dossier, &valeurs).map(Ok)
        };
        ecrire().unwrap_or_else(|e| Err(self.erreur(tr!("ne s'écrit pas : {e}"))))
    }

    fn remplacer(&self, dossier: &Path, valeurs: &Valeurs) -> std::io::Result<()> {
        let clair = serde_json::to_vec(valeurs)?;
        // 192 bits au hasard : jamais deux fois le même.
        let nonce = XNonce::try_generate().map_err(std::io::Error::other)?;
        let scelle = Payload {
            msg: &clair,
            aad: USAGE,
        };
        let contenu = self.cle.0.encrypt(&nonce, scelle);
        let contenu = contenu.map_err(std::io::Error::other)?;
        let enveloppe = Enveloppe {
            format: FORMAT,
            nonce: en_hexa(&nonce),
            contenu: en_hexa(&contenu),
        };
        // `tempfile` crée le fichier en 0600.
        let mut neuf = tempfile::NamedTempFile::new_in(dossier)?;
        neuf.write_all(&serde_json::to_vec(&enveloppe)?)?;
        // Sur le disque avant d'être en place : une coupure laisse l'ancien ou
        // le neuf, jamais un fichier vide.
        neuf.as_file().sync_all()?;
        neuf.persist(&self.chemin)?;
        File::open(dossier)?.sync_all()
    }
}

impl Trousseau for TrousseauFichier {
    fn read(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.valeurs()?.remove(key))
    }

    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        self.modifier(|v| {
            v.insert(key.into(), value.into());
        })
    }

    fn remove(&self, key: &str) -> Result<(), String> {
        // Rien à retirer : ne crée ni dossier ni fichier.
        if !self.valeurs()?.contains_key(key) {
            return Ok(());
        }
        self.modifier(|v| {
            v.remove(key);
        })
    }
}

fn en_hexa(octets: &[u8]) -> String {
    octets.iter().map(|o| format!("{o:02x}")).collect()
}

fn de_hexa(texte: &str) -> Option<Vec<u8>> {
    let chiffre = |c: &u8| char::from(*c).to_digit(16);
    let (paires, reste) = texte.as_bytes().as_chunks::<2>();
    let octets = paires
        .iter()
        .map(|[a, b]| Some((chiffre(a)? * 16 + chiffre(b)?) as u8));
    reste.is_empty().then(|| octets.collect())?
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    const CLE: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    fn fichier(dossier: &Path, nom: &str, contenu: &str, mode: u32) -> PathBuf {
        let chemin = dossier.join(nom);
        // Celui d'avant est peut-être en lecture seule, même pour nous.
        let _ = fs::remove_file(&chemin);
        fs::write(&chemin, contenu).unwrap();
        fs::set_permissions(&chemin, fs::Permissions::from_mode(mode)).unwrap();
        chemin
    }

    fn coffre(dossier: &Path, cle: &str) -> TrousseauFichier {
        let cle = fichier(dossier, "cle", &format!("{cle}\n"), 0o600);
        let cle = CleCoffre::lire(&cle).unwrap_or_else(|e| panic!("{e}"));
        TrousseauFichier::new(dossier.join("coffre/secrets.json"), cle)
    }

    fn mode(chemin: &Path) -> u32 {
        fs::metadata(chemin).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_secret_survives_a_restart_and_is_never_in_clear() {
        let d = tempfile::tempdir().unwrap();
        let c = coffre(d.path(), CLE);
        assert_eq!(c.read("application/A"), Ok(None));
        assert_eq!(c.remove("application/A"), Ok(()));
        // Lire ou retirer ne crée rien.
        assert!(!d.path().join("coffre").exists());

        c.write("application/A", "valeur-é-1").unwrap();
        c.write("projet/p/B", "valeur-2").unwrap();
        c.write("application/A", "valeur-3").unwrap();
        let c = coffre(d.path(), CLE);
        assert_eq!(c.read("application/A"), Ok(Some("valeur-3".into())));
        assert_eq!(c.read("projet/p/B"), Ok(Some("valeur-2".into())));

        let chemin = d.path().join("coffre/secrets.json");
        let brut = fs::read_to_string(&chemin).unwrap();
        for clair in ["valeur", "application", "projet"] {
            assert!(!brut.contains(clair), "{clair}");
        }
        assert_eq!(mode(&chemin), 0o600);
        assert_eq!(mode(chemin.parent().unwrap()), 0o700);

        c.remove("application/A").unwrap();
        assert_eq!(c.read("application/A"), Ok(None));
        assert_eq!(c.read("projet/p/B"), Ok(Some("valeur-2".into())));
        // Ni brouillon, ni reste.
        let noms = fs::read_dir(chemin.parent().unwrap()).unwrap();
        let mut noms: Vec<_> = noms.map(|n| n.unwrap().file_name()).collect();
        noms.sort();
        assert_eq!(noms, ["secrets.json", "secrets.json.verrou"]);
    }

    #[test]
    fn the_same_content_is_never_encrypted_twice_alike() {
        let d = tempfile::tempdir().unwrap();
        let c = coffre(d.path(), CLE);
        let mut vus = std::collections::HashSet::new();
        for _ in 0..3 {
            c.write("A", "la même valeur").unwrap();
            assert!(vus.insert(fs::read(d.path().join("coffre/secrets.json")).unwrap()));
        }
    }

    #[test]
    fn a_wrong_key_or_a_changed_file_is_refused_and_nothing_is_overwritten() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("coffre/secrets.json");
        coffre(d.path(), CLE).write("A", "valeur").unwrap();
        let bon = fs::read_to_string(&chemin).unwrap();
        let refuse = |c: TrousseauFichier, contenu: &str, attendu: &str| {
            fs::write(&chemin, contenu).unwrap();
            for erreur in [
                c.read("A").unwrap_err(),
                c.write("B", "autre").unwrap_err(),
                c.remove("A").unwrap_err(),
            ] {
                assert!(erreur.contains(attendu), "{erreur}");
                assert!(
                    erreur.contains(&chemin.display().to_string()),
                    "le fichier se trouve : {erreur}"
                );
            }
            assert_eq!(fs::read_to_string(&chemin).unwrap(), contenu);
        };
        let ouvre = "ne s'ouvre pas avec cette clé";
        refuse(coffre(d.path(), &CLE.replace("1f", "2f")), &bon, ouvre);

        let mut json: serde_json::Value = serde_json::from_str(&bon).unwrap();
        for champ in ["nonce", "contenu"] {
            let avant = json[champ].as_str().unwrap().to_string();
            let autre = if avant.starts_with('0') { "1" } else { "0" };
            json[champ] = format!("{autre}{}", &avant[1..]).into();
            refuse(coffre(d.path(), CLE), &json.to_string(), ouvre);
            for abime in ["", "00", "zz", "é"] {
                json[champ] = abime.into();
                refuse(coffre(d.path(), CLE), &json.to_string(), "abîmé");
            }
            json[champ] = avant.into();
        }
        refuse(coffre(d.path(), CLE), "", "abîmé");
        refuse(coffre(d.path(), CLE), "{}", "abîmé");
        json["format"] = 2.into();
        refuse(coffre(d.path(), CLE), &json.to_string(), "plus récente");

        // Le bon fichier s'ouvre toujours.
        fs::write(&chemin, &bon).unwrap();
        assert_eq!(coffre(d.path(), CLE).read("A"), Ok(Some("valeur".into())));
    }

    #[test]
    fn a_key_is_64_hexadecimal_characters_for_its_owner_only() {
        let d = tempfile::tempdir().unwrap();
        let lire = |contenu: &str, mode: u32| {
            CleCoffre::lire(&fichier(d.path(), "cle", contenu, mode)).err()
        };
        assert_eq!(lire(CLE, 0o600), None);
        assert_eq!(lire(&format!("{CLE}\n"), 0o400), None);
        for ouvert in [0o640, 0o604, 0o610, 0o602] {
            let erreur = lire(CLE, ouvert).unwrap();
            assert!(erreur.contains("chmod 600"), "{erreur}");
        }
        for mauvaise in ["", &CLE[2..], &format!("{CLE}00"), &CLE.replace('a', "g")] {
            let erreur = lire(mauvaise, 0o600).unwrap();
            assert!(erreur.contains("64 caractères"), "{erreur}");
            // Une clé ne s'affiche jamais, même mal écrite.
            assert!(mauvaise.is_empty() || !erreur.contains(mauvaise));
        }
        let absente = CleCoffre::lire(&d.path().join("absente")).err().unwrap();
        assert!(absente.contains("absente"), "{absente}");
    }

    #[test]
    fn systemd_gives_the_key_with_its_own_rights() {
        let d = tempfile::tempdir().unwrap();
        assert!(CleCoffre::du_service(d.path()).is_err());
        // systemd l'ouvre au compte par une ACL, que le mode montre ainsi.
        fichier(d.path(), "coffre-cle", CLE, 0o440);
        assert!(CleCoffre::du_service(d.path()).is_ok());
    }

    #[test]
    fn two_writers_lose_nothing() {
        let d = tempfile::tempdir().unwrap();
        std::thread::scope(|s| {
            for i in 0..4 {
                // Chacun son trousseau : comme deux programmes.
                let c = coffre(d.path(), CLE);
                s.spawn(move || {
                    for j in 0..10 {
                        c.write(&format!("{i}-{j}"), "valeur").unwrap();
                    }
                });
            }
        });
        let c = coffre(d.path(), CLE);
        for i in 0..4 {
            for j in 0..10 {
                assert_eq!(c.read(&format!("{i}-{j}")), Ok(Some("valeur".into())));
            }
        }
    }

    #[test]
    fn an_unreadable_vault_is_not_an_empty_one() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("coffre/secrets.json")).unwrap();
        let c = coffre(d.path(), CLE);
        for erreur in [c.read("A").unwrap_err(), c.write("A", "x").unwrap_err()] {
            assert!(erreur.contains("ne se lit pas"), "{erreur}");
        }
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_said() {
        let d = tempfile::tempdir().unwrap();
        let c = coffre(d.path(), CLE);
        fs::write(d.path().join("coffre"), "un fichier à la place").unwrap();
        let erreur = c.write("A", "valeur").unwrap_err();
        assert!(erreur.contains("secrets.json"), "{erreur}");
        assert!(!erreur.contains("valeur"));
    }
}
