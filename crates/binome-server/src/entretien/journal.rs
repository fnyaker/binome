//! Le journal technique du moteur (voir `docs/entretien.md` § 3) : ce qu'il
//! écrit dans son terminal, gardé dans deux fichiers bornés. Il ne part jamais
//! seul : l'humain le lit ou l'exporte depuis Diagnostic.
//!
//! Il est masqué deux fois : à l'écriture, avec ce que Binome connaît déjà (son
//! jeton, le dossier personnel, les secrets lus), puis à la lecture, avec tous
//! les secrets du coffre.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use binome_langue::tr;
use binome_store::coffre::Masque;
use serde::Serialize;

use crate::diagnostic::sans_chemin;
use crate::{ApiError, AppState};

const FICHIER: &str = "moteur.log";
const ANCIEN: &str = "moteur.1.log";
const MO: u64 = 1_000_000;
/// L'écran montre les plus récentes ; l'export a tout.
const LIGNES_MONTREES: usize = 500;
/// Un trousseau qui attend un mot de passe ne bloque pas l'écran.
const DELAI_TROUSSEAU: Duration = Duration::from_secs(8);

/// Le journal, où les traces du moteur s'écrivent (`tracing_subscriber`).
pub struct Journal {
    dossier: PathBuf,
    maison: Option<PathBuf>,
    etat: Mutex<Ecriture>,
}

struct Ecriture {
    /// La place des deux fichiers réunis ; 0 : éteint.
    max: u64,
    /// Le fichier en cours, et sa taille.
    ouvert: Option<(File, u64)>,
    /// `(nom, valeur)` : ce qu'il ne faut jamais écrire.
    secrets: Vec<(String, String)>,
    masque: Masque,
}

impl Journal {
    /// Dans `<projets>/.journal`. `maison` : le dossier personnel, écrit `~`.
    pub fn new(projets: &Path, maison: Option<PathBuf>, max_mo: u32) -> Self {
        Self {
            dossier: projets.join(".journal"),
            maison,
            etat: Mutex::new(Ecriture {
                max: u64::from(max_mo) * MO,
                ouvert: None,
                secrets: Vec::new(),
                masque: Masque::default(),
            }),
        }
    }

    /// Ne jamais écrire ces valeurs, à partir de maintenant.
    pub fn cacher(&self, valeurs: &[(String, String)]) {
        let mut e = self.etat.lock().unwrap();
        let neuves = valeurs.iter().filter(|v| !e.secrets.contains(v));
        let neuves: Vec<_> = neuves.cloned().collect();
        if !neuves.is_empty() {
            e.secrets.extend(neuves);
            e.masque = Masque::new(e.secrets.clone());
        }
    }

    /// Change la place gardée ; 0 : n'écrit plus et efface ce qui est là.
    pub(crate) fn regler(&self, max_mo: u32) {
        let max = u64::from(max_mo) * MO;
        self.etat.lock().unwrap().max = max;
        if max == 0 {
            self.vider();
        }
    }

    pub(crate) fn vider(&self) {
        let mut e = self.etat.lock().unwrap();
        e.ouvert = None;
        for nom in [FICHIER, ANCIEN] {
            let _ = fs::remove_file(self.dossier.join(nom));
        }
    }

    /// Tout ce qui est gardé, du plus vieux au plus récent.
    pub(crate) fn lire(&self) -> String {
        // Pas pendant une rotation.
        let _e = self.etat.lock().unwrap();
        let lu = |nom| fs::read(self.dossier.join(nom)).unwrap_or_default();
        let octets = [lu(ANCIEN), lu(FICHIER)].concat();
        String::from_utf8_lossy(&octets).into_owned()
    }

    fn ouvrir(&self) -> io::Result<(File, u64)> {
        fs::create_dir_all(&self.dossier)?;
        let mut o = OpenOptions::new();
        o.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let f = o.open(self.dossier.join(FICHIER))?;
        let taille = f.metadata()?.len();
        Ok((f, taille))
    }

    fn ecrire(&self, octets: &[u8]) -> io::Result<()> {
        let mut e = self.etat.lock().unwrap();
        if e.max == 0 {
            return Ok(());
        }
        let texte = String::from_utf8_lossy(octets);
        let texte = e.masque.mask(&sans_chemin(&texte, self.maison.as_deref()));
        // Une trace énorme (un corps de réponse) ne chasse pas tout le reste.
        let moitie = e.max / 2;
        let texte = couper(&texte, usize::try_from(moitie / 10).unwrap_or(usize::MAX));
        let (mut f, mut taille) = match e.ouvert.take() {
            Some(o) => o,
            None => self.ouvrir()?,
        };
        // Jamais vide ici : une trace seule tient largement dans un fichier.
        if taille + texte.len() as u64 > moitie {
            drop(f);
            fs::rename(self.dossier.join(FICHIER), self.dossier.join(ANCIEN))?;
            (f, taille) = self.ouvrir()?;
        }
        f.write_all(texte.as_bytes())?;
        e.ouvert = Some((f, taille + texte.len() as u64));
        Ok(())
    }
}

/// Au plus `max` octets, sans couper une lettre ; la ligne finit toujours.
fn couper(texte: &str, max: usize) -> String {
    if texte.len() <= max {
        return texte.into();
    }
    let fin = texte.floor_char_boundary(max);
    tr!("{}… (coupé)\n", &texte[..fin])
}

/// Le disque plein ou interdit ne doit jamais gêner le moteur : le terminal,
/// lui, reçoit toujours les traces.
impl Write for &Journal {
    fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
        let _ = self.ecrire(octets);
        Ok(octets.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct Vu {
    /// Les dernières lignes, la plus récente à la fin.
    lignes: Vec<String>,
    octets: usize,
    /// Il y en a d'autres avant, dans l'export.
    coupe: bool,
}

impl AppState {
    /// Donne au moteur le journal où ses traces s'écrivent déjà.
    pub fn suivre_journal(&self, journal: Arc<Journal>) {
        journal.cacher(&[(tr!("jeton de Binome").into(), self.token().into())]);
        self.coffre().noter_dans(journal);
    }

    /// Le journal prêt à montrer : tous les secrets du coffre masqués, ou rien.
    async fn journal_masque(&self) -> Result<String, ApiError> {
        let Some(journal) = self.coffre().journal() else {
            return Ok(String::new());
        };
        // Lire les valeurs les ajoute à ce que le journal cache (`Coffre`).
        let masques = async {
            let mut l = vec![self.masque_de(None).await?];
            for p in self.store().list_projects().unwrap_or_default() {
                l.push(self.masque_de(Some(&p.id)).await?);
            }
            Ok::<_, crate::cartes::api::Refus>(l)
        };
        let masques = match tokio::time::timeout(DELAI_TROUSSEAU, masques).await {
            Ok(Ok(l)) => l,
            _ => {
                return Err(ApiError::Unavailable(
                    tr!("Le trousseau ne répond pas : sans lui, Binome ne sait pas quels secrets masquer, et garde son journal fermé.").into(),
                ));
            }
        };
        let maison = self.agents().home();
        let lire = move || {
            let texte = sans_chemin(&journal.lire(), maison.as_deref());
            masques.iter().fold(texte, |t, m| m.mask(&t))
        };
        tokio::task::spawn_blocking(lire)
            .await
            .map_err(|e| ApiError::Internal(e.into()))
    }
}

/// `GET /api/journal-technique` : la fin du journal.
pub(crate) async fn lire(State(s): State<AppState>) -> Result<Json<Vu>, ApiError> {
    let texte = s.journal_masque().await?;
    let toutes = texte.lines().count();
    let lignes = texte.lines().skip(toutes.saturating_sub(LIGNES_MONTREES));
    Ok(Json(Vu {
        lignes: lignes.map(String::from).collect(),
        octets: texte.len(),
        coupe: toutes > LIGNES_MONTREES,
    }))
}

/// `GET /api/journal-technique/export` : tout, en texte simple.
pub(crate) async fn exporter(State(s): State<AppState>) -> Result<String, ApiError> {
    let texte = s.journal_masque().await?;
    Ok(tr!(
        "Journal technique de Binome {}, {}\n\n{texte}",
        env!("CARGO_PKG_VERSION"),
        crate::diagnostic::systeme()
    ))
}

/// `DELETE /api/journal-technique` : l'efface ; il recommence aussitôt.
pub(crate) async fn vider(State(s): State<AppState>) -> StatusCode {
    if let Some(j) = s.coffre().journal() {
        j.vider();
    }
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal(dossier: &Path, max: u64) -> Journal {
        let j = Journal::new(dossier, Some("/home/lea".into()), 1);
        j.etat.lock().unwrap().max = max;
        j
    }

    #[test]
    fn its_size_is_given_in_megabytes() {
        let j = Journal::new(Path::new("/rien"), None, 3);
        assert_eq!(j.etat.lock().unwrap().max, 3_000_000);
    }

    fn dire(j: &Journal, texte: &str) {
        let mut j = j;
        assert_eq!(j.write(texte.as_bytes()).unwrap(), texte.len());
        j.flush().unwrap();
    }

    #[test]
    fn the_log_keeps_the_latest_within_its_size() {
        let d = tempfile::tempdir().unwrap();
        let j = journal(d.path(), 200);
        for n in 0..100 {
            dire(&j, &format!("ligne {n:02}\n"));
        }
        let texte = j.lire();
        assert!(texte.len() <= 200 && texte.len() > 100, "{}", texte.len());
        assert!(texte.ends_with("ligne 98\nligne 99\n"), "{texte}");
        let lignes: Vec<_> = texte.lines().collect();
        assert!(lignes.windows(2).all(|l| l[0] < l[1]), "dans l'ordre");
        // Relancé, il continue le même fichier sans dépasser.
        let j = journal(d.path(), 200);
        for n in 0..100 {
            dire(&j, &format!("suite {n:02}\n"));
        }
        assert!(j.lire().len() <= 200);
        let noms = fs::read_dir(d.path().join(".journal")).unwrap().count();
        assert_eq!(noms, 2);
    }

    #[test]
    fn a_file_is_filled_before_it_turns() {
        let d = tempfile::tempdir().unwrap();
        let j = journal(d.path(), 200);
        for _ in 0..10 {
            dire(&j, "dix lettre");
        }
        let ancien = d.path().join(".journal").join(ANCIEN);
        assert!(!ancien.exists(), "cent octets y tiennent");
        dire(&j, "x");
        assert_eq!(fs::read(ancien).unwrap().len(), 100);
        assert_eq!(j.lire().len(), 101);
    }

    #[cfg(unix)]
    #[test]
    fn only_its_owner_reads_the_log() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        dire(&journal(d.path(), 200), "x\n");
        let m = fs::metadata(d.path().join(".journal").join(FICHIER)).unwrap();
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn secrets_and_the_home_folder_are_never_written() {
        let d = tempfile::tempdir().unwrap();
        let j = journal(d.path(), 10_000);
        let valeur = |n: &str, v: &str| (n.to_string(), v.to_string());
        j.cacher(&[valeur("A", "premier-secret")]);
        j.cacher(&[valeur("B", "second-secret"), valeur("A", "premier-secret")]);
        assert_eq!(j.etat.lock().unwrap().secrets.len(), 2);
        dire(&j, "/home/lea/x premier-secret second-secret\n");
        let ecrit = fs::read_to_string(d.path().join(".journal").join(FICHIER)).unwrap();
        assert_eq!(ecrit, "~/x [secret A] [secret B]\n");
    }

    #[test]
    fn switched_off_it_leaves_nothing() {
        let d = tempfile::tempdir().unwrap();
        let j = journal(d.path(), 200);
        dire(&j, "avant\n");
        j.regler(0);
        dire(&j, "éteint\n");
        assert_eq!(j.lire(), "");
        j.regler(1);
        dire(&j, "rallumé\n");
        assert_eq!(j.lire(), "rallumé\n");
        assert_eq!(j.etat.lock().unwrap().max, 1_000_000);
        j.vider();
        assert_eq!(j.lire(), "");
        dire(&j, "suite\n");
        assert_eq!(j.lire(), "suite\n");
    }

    #[test]
    fn a_huge_line_does_not_push_the_others_out() {
        assert_eq!(couper("abc", 3), "abc");
        assert_eq!(couper("abcd", 3), "abc… (coupé)\n");
        assert_eq!(couper("éé", 3), "é… (coupé)\n");
        let d = tempfile::tempdir().unwrap();
        let j = journal(d.path(), 2000);
        dire(&j, "avant\n");
        dire(&j, &"x".repeat(5000));
        let texte = j.lire();
        assert!(texte.starts_with("avant\n"));
        assert_eq!(texte.len(), 6 + 100 + "… (coupé)\n".len());
    }

    #[test]
    fn a_forbidden_folder_does_not_stop_the_engine() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(".journal"), "un fichier, pas un dossier").unwrap();
        let j = journal(d.path(), 200);
        dire(&j, "x\n");
        assert_eq!(j.lire(), "");
    }
}
