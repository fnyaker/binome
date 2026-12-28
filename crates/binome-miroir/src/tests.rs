use std::fs;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use binome_partage::Motif;

use super::*;

const ID: &str = "pc-1";

/// Un essai bloqué échoue au lieu d'attendre toujours. À part du moteur
/// asynchrone, qu'une boucle sans fin occuperait tout entier.
fn surveiller() {
    static UNE_FOIS: std::sync::Once = std::sync::Once::new();
    UNE_FOIS.call_once(|| {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(120));
            eprintln!("un essai est bloqué");
            std::process::exit(101);
        });
    });
}

struct Banc {
    dir: tempfile::TempDir,
    depot: Depot,
    poste: Poste,
}

/// Coupe la liaison après `reste` octets.
struct Coupe<T> {
    flux: T,
    reste: usize,
}

impl<T: Read> Read for Coupe<T> {
    fn read(&mut self, tampon: &mut [u8]) -> std::io::Result<usize> {
        let n = tampon.len().min(self.reste);
        let lu = self.flux.read(&mut tampon[..n])?;
        self.reste -= lu;
        Ok(lu)
    }
}

impl Banc {
    fn nouveau(fichiers: &[(&str, &str)]) -> Self {
        surveiller();
        let dir = tempfile::tempdir().unwrap();
        let depot = Depot::ouvrir(&dir.path().join("depot"), Limites::default()).unwrap();
        let poste = Poste::nouveau(dir.path().join("poste"));
        let b = Self { dir, depot, poste };
        fs::create_dir(b.projet()).unwrap();
        for (chemin, texte) in fichiers {
            ecrire(&b.projet(), chemin, texte);
        }
        b
    }

    fn projet(&self) -> PathBuf {
        self.dir.path().join("projet")
    }

    fn la(&self) -> PathBuf {
        self.poste.dossier("p").unwrap()
    }

    /// Un échange dont chaque sens est coupé après tant d'octets.
    fn coupe(&self, vers_pc: usize, vers_serveur: usize) -> Result<Echange, Erreur> {
        let (ici, la) = UnixStream::pair().unwrap();
        std::thread::scope(|s| {
            s.spawn(move || {
                let mut lire = Coupe {
                    flux: la.try_clone().unwrap(),
                    reste: vers_pc,
                };
                let _ = self.poste.servir("p", &mut lire, &mut &la);
                let _ = la.shutdown(std::net::Shutdown::Both);
            });
            let mut lire = Coupe {
                flux: ici.try_clone().unwrap(),
                reste: vers_serveur,
            };
            let fait = echanger(
                &self.depot,
                ID,
                &self.projet(),
                "Étape",
                &mut lire,
                &mut &ici,
            );
            let _ = ici.shutdown(std::net::Shutdown::Both);
            fait
        })
    }

    fn echange(&self) -> Echange {
        self.coupe(usize::MAX, usize::MAX).unwrap()
    }
}

fn ecrire(racine: &Path, chemin: &str, texte: &str) {
    let p = racine.join(chemin);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, texte).unwrap();
}

fn lu(racine: &Path, chemin: &str) -> String {
    fs::read_to_string(racine.join(chemin)).unwrap()
}

fn page(changee: usize, texte: &str) -> String {
    (0..10)
        .map(|i| match i == changee {
            true => format!("{texte}\n"),
            false => format!("ligne {i}\n"),
        })
        .collect()
}

fn faite(chemins: &[&str]) -> Reunion {
    Reunion::Faite(chemins.iter().map(|c| c.to_string()).collect())
}

#[test]
fn the_project_goes_to_the_pc_and_its_work_comes_back() {
    let b = Banc::nouveau(&[("a", "a"), ("src/p", &page(20, "")), (".env", "CLE=1")]);
    let e = b.echange();
    assert_eq!((e.reunion, e.portes.len()), (Reunion::Rien, 0));
    assert_eq!(lu(&b.la(), "a"), "a");
    assert!(!b.la().join(".env").exists(), "un secret reste au serveur");

    // Des deux côtés à la fois, jusque dans le même fichier.
    ecrire(&b.la(), "src/p", &page(1, "du pc"));
    ecrire(&b.la(), "neuf", "n");
    ecrire(&b.la(), "node_modules/x", "x");
    fs::remove_file(b.la().join("a")).unwrap();
    ecrire(&b.projet(), "src/p", &page(8, "du serveur"));
    ecrire(&b.projet(), "autre", "o");
    let e = b.echange();
    assert_eq!(e.reunion, faite(&["a", "neuf", "src/p"]));
    assert_eq!(e.portes, ["autre", "src/p"]);
    assert_eq!(e.remis, [""; 0]);
    let garde = Ecart {
        chemin: "node_modules".into(),
        motif: Motif::Ignore,
    };
    assert_eq!(e.ecarts, [garde]);
    assert_eq!(lu(&b.projet(), "src/p"), lu(&b.la(), "src/p"));
    assert!(lu(&b.la(), "src/p").contains("du pc\nligne 2"));
    assert!(lu(&b.la(), "src/p").contains("du serveur\n"));
    assert!(!b.projet().join("a").exists());
    assert_eq!(b.echange().reunion, Reunion::Rien);
}

#[test]
fn a_conflict_is_settled_on_the_pc() {
    let b = Banc::nouveau(&[("p", &page(20, ""))]);
    b.echange();
    ecrire(&b.la(), "p", &page(1, "du pc"));
    ecrire(&b.projet(), "p", &page(1, "du serveur"));
    let e = b.echange();
    assert!(matches!(&e.reunion, Reunion::Conflits(c) if c.marques == ["p"]));
    assert_eq!(lu(&b.projet(), "p"), page(1, "du serveur"));
    assert!(lu(&b.la(), "p").contains("<<<<<<< "));
    assert_eq!(b.echange().reunion, Reunion::Marques(vec!["p".into()]));
    ecrire(&b.la(), "p", &page(1, "des deux"));
    assert_eq!(b.echange().reunion, faite(&["p"]));
    assert_eq!(lu(&b.projet(), "p"), page(1, "des deux"));
}

/// Coupé à n'importe quel octet, dans un sens ou dans l'autre, l'échange
/// suivant donne le même résultat que s'il n'y avait pas eu de coupure, même
/// si l'agent a continué entre-temps.
#[test]
fn a_cut_anywhere_loses_nothing() {
    let essai = |vers_pc: usize, vers_serveur: usize| {
        let b = Banc::nouveau(&[("p", &page(20, "")), ("efface", "e")]);
        b.echange();
        ecrire(&b.la(), "p", &page(1, "du pc"));
        fs::remove_file(b.la().join("efface")).unwrap();
        ecrire(&b.projet(), "ici", "i");
        let coupe = b.coupe(vers_pc, vers_serveur).is_err();
        // Il reprend la ligne qu'il venait de changer.
        ecrire(&b.la(), "p", &page(1, "du pc, encore"));
        let e = b.echange();
        let ou = format!("coupé à {vers_pc}, {vers_serveur} : {e:?}");
        assert!(matches!(e.reunion, Reunion::Faite(_)), "{ou}");
        for d in [b.projet(), b.la()] {
            assert_eq!(lu(&d, "p"), page(1, "du pc, encore"), "{ou}");
            assert_eq!(lu(&d, "ici"), "i", "{ou}");
            assert!(!d.join("efface").exists(), "{ou}");
        }
        coupe
    };
    std::thread::scope(|s| {
        for part in 0..4 {
            s.spawn(move || {
                for n in (0..2400).step_by(193).skip(part).step_by(4) {
                    essai(n, usize::MAX);
                    essai(usize::MAX, n);
                }
            });
        }
    });
    assert!(essai(0, usize::MAX) && essai(usize::MAX, 0));
    assert!(!essai(1 << 20, 1 << 20));
}

/// La première copie coupée ne laisse pas un dossier à moitié fait, qui
/// passerait pour un dossier où l'on a tout effacé.
#[test]
fn a_first_copy_cut_starts_again() {
    for n in (0..1200).step_by(150) {
        let b = Banc::nouveau(&[("a", "a"), ("b", "b")]);
        let _ = b.coupe(n, usize::MAX);
        let _ = b.coupe(usize::MAX, n);
        b.echange();
        for d in [b.projet(), b.la()] {
            assert_eq!((lu(&d, "a"), lu(&d, "b")), ("a".into(), "b".into()), "{n}");
        }
    }
    let b = Banc::nouveau(&[("a", "a")]);
    ecrire(&b.la().with_file_name("neuf"), "a", "à moitié");
    b.echange();
    assert_eq!(lu(&b.la(), "a"), "a");
}

#[test]
fn a_lost_mirror_is_made_again_and_never_empties_the_project() {
    let b = Banc::nouveau(&[("a", "a")]);
    b.echange();
    ecrire(&b.la(), "b", "b");
    b.echange();
    fs::remove_dir_all(b.la()).unwrap();
    ecrire(&b.projet(), "c", "c");
    b.echange();
    for d in [b.projet(), b.la()] {
        assert_eq!(lu(&d, "a") + &lu(&d, "b") + &lu(&d, "c"), "abc");
    }
    // Tout le PC est neuf.
    b.poste.oublier("p").unwrap();
    b.poste.oublier("p").unwrap();
    assert!(!b.la().exists());
    b.echange();
    assert_eq!(lu(&b.la(), "c"), "c");
}

#[test]
fn a_server_that_forgot_the_mirror_keeps_what_was_there() {
    let mut b = Banc::nouveau(&[("a", "a")]);
    b.echange();
    for (n, texte) in ["un", "deux"].into_iter().enumerate() {
        ecrire(&b.la(), "pas-parti", texte);
        let neuf = b.dir.path().join(format!("depot-{n}"));
        b.depot = Depot::ouvrir(&neuf, Limites::default()).unwrap();
        b.echange();
        assert!(!b.la().join("pas-parti").exists());
        assert_eq!(lu(&b.la(), "a"), "a");
        let ancien = b.la().with_file_name(format!("ancien-{}", n + 1));
        assert_eq!(lu(&ancien, "pas-parti"), texte);
    }
}

#[test]
fn only_a_plain_project_id_names_a_folder() {
    let b = Banc::nouveau(&[]);
    for mauvais in ["", "..", "a/b", "/etc", "é", &"a".repeat(101)] {
        assert!(b.poste.dossier(mauvais).is_err(), "{mauvais}");
        assert!(b.poste.oublier(mauvais).is_err(), "{mauvais}");
        let r = b.poste.servir(mauvais, &mut &b""[..], &mut Vec::new());
        assert!(r.is_err(), "{mauvais}");
    }
    for bon in ["a-b_C1", &"a".repeat(100)] {
        assert!(b.poste.dossier(bon).is_ok(), "{bon}");
    }
}

#[test]
fn a_mirror_is_not_removed_during_an_exchange() {
    let b = Banc::nouveau(&[("a", "a")]);
    b.echange();
    let (ici, la) = UnixStream::pair().unwrap();
    std::thread::scope(|s| {
        s.spawn(|| b.poste.servir("p", &mut &la, &mut &la).unwrap());
        let montrer = Ordre::Montrer {
            connu: true,
            en_suspens: None,
            connus: Vec::new(),
        };
        trame::dire(&mut &ici, &montrer).unwrap();
        ecouter(&mut &ici).unwrap();
        // Lu en entier : couper pendant qu'il écrit serait une autre erreur.
        assert!(trame::recevoir(&mut &ici, &mut std::io::sink(), u64::MAX).unwrap());
        let (fini, fin) = std::sync::mpsc::channel();
        let poste = &b.poste;
        s.spawn(move || fini.send(poste.oublier("p")).unwrap());
        let court = std::time::Duration::from_millis(100);
        assert!(fin.recv_timeout(court).is_err(), "il attend");
        assert!(b.la().exists());
        b.poste.oublier("autre").unwrap();
        ici.shutdown(std::net::Shutdown::Both).unwrap();
        fin.recv().unwrap().unwrap();
    });
    assert!(!b.la().exists());
    // Un vrai refus du disque se dit.
    let fichier = b.dir.path().join("fichier");
    fs::write(&fichier, "").unwrap();
    assert!(Poste::nouveau(fichier).oublier("p").is_err());
}

#[test]
fn a_refusal_or_a_stranger_is_told_apart() {
    let b = Banc::nouveau(&[("a", "a")]);
    let repond = |reponse: &Reponse| {
        let mut flux = Vec::new();
        trame::dire(&mut flux, reponse).unwrap();
        let (de, vers) = (&mut &flux[..], &mut Vec::new());
        echanger(&b.depot, ID, &b.projet(), "É", de, vers).unwrap_err()
    };
    let texte = "x".repeat(1000);
    let e = repond(&Reponse::Erreur { texte });
    assert!(matches!(e, Erreur::Distante(t) if t.len() == 500));
    let e = repond(&Reponse::Pose { recus: Vec::new() });
    assert!(matches!(e, Erreur::Protocole));
    // Et le PC, à qui l'on parle mal.
    for mauvais in [&b"\0\0\0\x01x\0\0\0\0"[..], b"\0\0\0\x07\"poser\"\0\0\0\0"] {
        let mut dit = Vec::new();
        let r = b.poste.servir("p", &mut &mauvais[..], &mut dit);
        assert!(matches!(r, Err(Erreur::Protocole)));
        let e = trame::entendre::<Reponse>(&mut &dit[..]).unwrap();
        assert!(matches!(e, Some(Reponse::Erreur { .. })));
    }
}

#[tokio::test]
async fn an_exchange_runs_on_an_async_stream() {
    let b = Banc::nouveau(&[("a", &"a".repeat(300_000))]);
    let (ici, la) = tokio::io::duplex(100);
    let poste = std::sync::Arc::new(b.poste);
    let p = poste.clone();
    let servi = tokio::spawn(sur_un_flux(la, move |de, vers| p.servir("p", de, vers)));
    let (depot, projet) = (b.depot, b.dir.path().join("projet"));
    let mene = sur_un_flux(ici, move |de, vers| {
        echanger(&depot, ID, &projet, "É", de, vers)
    });
    assert_eq!(mene.await.unwrap().reunion, Reunion::Rien);
    servi.await.unwrap().unwrap();
    assert_eq!(lu(&poste.dossier("p").unwrap(), "a").len(), 300_000);

    // Personne au bout : l'abandon arrête aussi le travail.
    let (ici, _la) = tokio::io::duplex(100);
    let (fini, fin) = tokio::sync::oneshot::channel();
    let attente = sur_un_flux(ici, move |de, _| {
        let r = trame::entendre::<Reponse>(de);
        let _ = fini.send(r.is_ok_and(|r| r.is_none()));
        Ok(())
    });
    let court = std::time::Duration::from_millis(50);
    assert!(tokio::time::timeout(court, attente).await.is_err());
    assert!(fin.await.unwrap(), "le travail voit la fin du flux");
}

/// Un agent change le fichier chaque fois que le PC va poser un résultat.
struct Agite<'a> {
    flux: &'a UnixStream,
    fichier: PathBuf,
    fois: usize,
}

impl Read for Agite<'_> {
    fn read(&mut self, tampon: &mut [u8]) -> std::io::Result<usize> {
        let lu = self.flux.read(tampon)?;
        // Entre la sauvegarde du miroir et la pose du résultat.
        if self.fois > 0 && &tampon[..lu] == br#""poser""# {
            self.fois -= 1;
            fs::write(&self.fichier, page(1, &format!("reste {}", self.fois)))?;
        }
        Ok(lu)
    }
}

/// Garde ce qui est lu.
struct Note<'a>(&'a UnixStream, Vec<u8>);

impl Read for Note<'_> {
    fn read(&mut self, tampon: &mut [u8]) -> std::io::Result<usize> {
        let lu = self.0.read(tampon)?;
        self.1.extend(&tampon[..lu]);
        Ok(lu)
    }
}

#[test]
fn a_file_that_keeps_changing_waits_for_the_next_exchange() {
    let mene = |fois: usize| {
        let b = Banc::nouveau(&[("p", &page(20, ""))]);
        b.echange();
        ecrire(&b.la(), "p", &page(1, "du pc"));
        ecrire(&b.projet(), "p", &page(8, "du serveur"));
        let (ici, la) = UnixStream::pair().unwrap();
        let (e, dit) = std::thread::scope(|s| {
            let b = &b;
            s.spawn(move || {
                let mut lire = Agite {
                    flux: &la,
                    fichier: b.la().join("p"),
                    fois,
                };
                b.poste.servir("p", &mut lire, &mut &la).unwrap();
            });
            let mut lire = Note(&ici, Vec::new());
            let e = echanger(&b.depot, ID, &b.projet(), "É", &mut lire, &mut &ici);
            ici.shutdown(std::net::Shutdown::Both).unwrap();
            (e.unwrap(), lire.1)
        });
        let refus = dit.windows(8).filter(|w| w == br#""occupe""#).count();
        (b, e, refus)
    };
    let (b, e, refus) = mene(2);
    assert_eq!(refus, 2);
    assert_eq!((e.remis.len(), &e.portes[..]), (0, &["p".to_string()][..]));
    for d in [b.projet(), b.la()] {
        let p = lu(&d, "p");
        assert!(p.contains("reste 0\n") && p.contains("du serveur\n"), "{p}");
    }
    let (b, e, refus) = mene(100);
    assert_eq!((refus, &e.remis[..]), (4, &["p".to_string()][..]));
    assert!(lu(&b.la(), "p").contains("reste 96\n"), "rien n'est écrasé");
    b.echange();
    assert!(lu(&b.la(), "p").contains("du serveur\n"));
}
