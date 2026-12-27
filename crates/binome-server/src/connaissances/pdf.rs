//! Le texte des PDF. Un PDF vient de n'importe où, et lire son texte demande
//! une bibliothèque qui peut paniquer, boucler ou prendre toute la mémoire :
//! elle travaille dans un processus à part (`binome texte-pdf`), borné, que
//! le moteur arrête quand il veut.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Un PDF plus gros ne se lit pas.
pub(super) const MAX_PDF: u64 = 50 << 20;
/// La sous-commande de `binome`.
const COMMANDE: &str = "texte-pdf";
/// Le temps d'un PDF, et celui de calcul que le système lui laisse.
const DELAI: Duration = Duration::from_secs(60);
/// La mémoire du processus.
const MEMOIRE: u64 = 2 << 30;
/// Le texte rendu, au plus : au-delà, le PDF est tenu pour piégé.
const MAX_TEXTE: u64 = 32 << 20;
const PAS: Duration = Duration::from_millis(20);

/// Le processus à part : lit un PDF sur l'entrée, écrit ses pages en JSON sur
/// la dernière ligne de la sortie (la bibliothèque en écrit parfois d'autres).
pub fn texte_pdf() -> anyhow::Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    let borne = |max| Rlimit {
        current: Some(max),
        maximum: Some(max),
    };
    setrlimit(Resource::As, borne(MEMOIRE))?;
    setrlimit(Resource::Cpu, borne(DELAI.as_secs()))?;
    let octets = tout_lire(std::io::stdin(), MAX_PDF)?;
    let pages = pdf_extract::extract_text_from_mem_by_pages(&octets)?;
    let mut sortie = std::io::stdout().lock();
    writeln!(sortie, "\n{}", serde_json::to_string(&pages)?)?;
    Ok(())
}

/// Tout ce que donne `entree`, si cela tient en `max` octets.
fn tout_lire(entree: impl Read, max: u64) -> anyhow::Result<Vec<u8>> {
    let mut octets = Vec::new();
    let mut entree = entree.take(max);
    entree.read_to_end(&mut octets)?;
    let reste = entree.into_inner().read(&mut [0])?;
    anyhow::ensure!(reste == 0, "PDF trop gros");
    Ok(octets)
}

/// Arrête le processus quoi qu'il arrive.
struct Garde(Child);

impl Drop for Garde {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Les pages de ce PDF ouvert ; `None` : illisible, trop long, ou `arret`.
pub(super) fn pages(programme: &Path, pdf: File, arret: &dyn Fn() -> bool) -> Option<Vec<String>> {
    lire(
        Command::new(programme).arg(COMMANDE),
        pdf,
        DELAI,
        MAX_TEXTE,
        arret,
    )
}

fn lire(
    commande: &mut Command,
    pdf: File,
    delai: Duration,
    max: u64,
    arret: &dyn Fn() -> bool,
) -> Option<Vec<String>> {
    let enfant = commande
        .stdin(pdf)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .inspect_err(|e| tracing::warn!("lecture d'un PDF : {e}"))
        .ok()?;
    let mut enfant = Garde(enfant);
    let sortie = enfant.0.stdout.take()?;
    let lecteur = std::thread::spawn(move || {
        let mut texte = String::new();
        // Trop long : la fin manque, et le JSON ne se lit pas.
        sortie.take(max).read_to_string(&mut texte).ok()?;
        serde_json::from_str(texte.trim_end().lines().last()?).ok()
    });
    let debut = Instant::now();
    // Le lecteur finit quand la sortie se ferme : l'enfant a fini, ou presque.
    while !lecteur.is_finished() {
        if debut.elapsed() >= delai || arret() {
            return None;
        }
        std::thread::sleep(PAS);
    }
    lecteur.join().ok()?
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un PDF d'une ligne par page.
    pub(crate) fn pdf(pages: &[&str]) -> Vec<u8> {
        let n = pages.len();
        let enfants: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
        let mut objets = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {n} >>",
                enfants.join(" ")
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_string(),
        ];
        for (i, texte) in pages.iter().enumerate() {
            objets.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
                5 + 2 * i
            ));
            let flux = format!("BT /F1 12 Tf 72 720 Td ({texte}) Tj ET");
            objets.push(format!(
                "<< /Length {} >>\nstream\n{flux}\nendstream",
                flux.len()
            ));
        }
        let mut out = String::from("%PDF-1.4\n");
        let mut places = Vec::new();
        for (i, o) in objets.iter().enumerate() {
            places.push(out.len());
            out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let table = out.len();
        out += &format!("xref\n0 {}\n0000000000 65535 f \n", objets.len() + 1);
        for p in places {
            out += &format!("{p:010} 00000 n \n");
        }
        out += &format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
            objets.len() + 1
        );
        out.into_bytes()
    }

    fn ouvert(octets: &[u8]) -> File {
        use std::io::Seek;
        let mut f = tempfile::tempfile().unwrap();
        f.write_all(octets).unwrap();
        f.rewind().unwrap();
        f
    }

    fn essayer(script: &str, delai: u64, max: u64, arret: bool) -> Option<Vec<String>> {
        lire(
            Command::new("sh").args(["-c", script]),
            ouvert(b"entree"),
            Duration::from_millis(delai),
            max,
            &|| arret,
        )
    }

    #[test]
    fn the_pages_are_read_apart() {
        let lu = pdf_extract::extract_text_from_mem_by_pages(&pdf(&["Bonjour", "Le budget"]));
        let lu: Vec<String> = lu.unwrap().iter().map(|p| p.trim().to_string()).collect();
        assert_eq!(lu, ["Bonjour", "Le budget"]);
    }

    #[test]
    fn only_the_last_line_counts() {
        let bavard = r#"cat >/dev/null; echo "Unicode mismatch"; echo '["a","b"]'"#;
        assert_eq!(
            essayer(bavard, 10_000, 1000, false),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(essayer(bavard, 10_000, 20, false), None, "trop de texte");
        assert_eq!(essayer("echo rien", 10_000, 1000, false), None);
        assert_eq!(essayer("kill -SEGV $$", 10_000, 1000, false), None);
        assert_eq!(essayer("true", 10_000, 1000, false), None);
        let rien = Command::new("/absent/binome")
            .arg(COMMANDE)
            .stdin(Stdio::null())
            .spawn();
        assert!(rien.is_err());
        assert_eq!(
            pages(Path::new("/absent/binome"), ouvert(b""), &|| false),
            None
        );
    }

    #[test]
    fn a_pdf_too_big_is_refused_not_cut() {
        assert_eq!(tout_lire(&b"abc"[..], 3).unwrap(), b"abc");
        assert_eq!(tout_lire(&b"ab"[..], 3).unwrap(), b"ab");
        assert!(tout_lire(&b"abcd"[..], 3).is_err());
    }

    #[test]
    fn a_stopped_reading_leaves_no_process() {
        let dossier = tempfile::tempdir().unwrap();
        let note = dossier.path().join("pid");
        // Le processus dit son numéro, puis tarde ; on l'arrête à ce moment.
        let script = format!(
            "echo $$ > '{0}.t'; mv '{0}.t' '{0}'; exec sleep 60",
            note.display()
        );
        let lu = lire(
            Command::new("sh").args(["-c", &script]),
            ouvert(b""),
            Duration::from_secs(30),
            1000,
            &|| note.exists(),
        );
        assert_eq!(lu, None);
        let pid = std::fs::read_to_string(note).unwrap();
        assert!(!Path::new("/proc").join(pid.trim()).exists());
    }

    #[test]
    fn a_trap_is_stopped() {
        let debut = Instant::now();
        assert_eq!(essayer("exec sleep 30", 100, 1000, false), None);
        assert!(debut.elapsed() >= Duration::from_millis(100));
        assert_eq!(essayer("exec sleep 30", 30_000, 1000, true), None);
        assert!(debut.elapsed() < Duration::from_secs(20));
    }
}
