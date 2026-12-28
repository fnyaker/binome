use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

/// Un projet, son dépôt, et la place des dossiers de fils.
struct Banc {
    dir: tempfile::TempDir,
    depot: Depot,
}

const PETIT: Limites = Limites {
    fichier: 1000,
    total: 5000,
};

impl Banc {
    fn nouveau(fichiers: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let depot = Depot::ouvrir(&dir.path().join("depot"), PETIT).unwrap();
        let b = Self { dir, depot };
        fs::create_dir(b.projet()).unwrap();
        for (chemin, texte) in fichiers {
            ecrire(&b.projet(), chemin, texte);
        }
        b
    }

    fn projet(&self) -> PathBuf {
        self.dir.path().join("projet")
    }

    fn fil(&self, id: &str) -> PathBuf {
        self.dir.path().join(id)
    }

    fn ouvrir(&self, id: &str) -> PathBuf {
        let d = self.fil(id);
        self.depot.ouvrir_fil(id, &self.projet(), &d).unwrap();
        d
    }

    fn partager(&self, id: &str) -> Partage {
        self.depot
            .partager(id, &self.fil(id), &self.projet(), "Étape")
            .unwrap()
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

fn faite(chemins: &[&str]) -> Reunion {
    Reunion::Faite(textes(chemins))
}

fn textes(l: &[&str]) -> Vec<String> {
    l.iter().map(|c| c.to_string()).collect()
}

fn motifs(ecarts: &[Ecart]) -> Vec<(&str, Motif)> {
    ecarts
        .iter()
        .map(|e| (e.chemin.as_str(), e.motif))
        .collect()
}

/// Dix lignes, dont certaines changées.
fn page(changees: &[(usize, &str)]) -> String {
    (0..10)
        .map(|i| {
            let autre = changees.iter().find(|(l, _)| *l == i);
            autre.map_or(format!("ligne {i}\n"), |(_, t)| format!("{t}\n"))
        })
        .collect()
}

#[test]
fn a_thread_starts_from_the_project_as_it_is() {
    let b = Banc::nouveau(&[
        ("a.txt", "a"),
        ("src/é \"x\" y.rs", "x"),
        (".gitignore", "*.log\nsortie/\n!garde.log\n"),
        ("x.log", "non"),
        ("garde.log", "oui"),
        ("sortie/gros", "non"),
        ("node_modules/p/i.js", "non"),
        (".env", "CLE=1"),
        (".env.example", "CLE="),
        (".git/config", "[core]"),
    ]);
    let script = b.projet().join("s.sh");
    ecrire(&b.projet(), "s.sh", "#!");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    symlink("a.txt", b.projet().join("lien")).unwrap();
    symlink("/etc/passwd", b.projet().join("dehors")).unwrap();
    let ecarts = b.depot.ouvrir_fil("f", &b.projet(), &b.fil("f")).unwrap();
    assert_eq!(
        motifs(&ecarts),
        [
            (".env", Motif::Secret),
            ("dehors", Motif::Lien),
            ("node_modules", Motif::Ignore),
            ("sortie", Motif::Ignore),
            ("x.log", Motif::Ignore),
        ]
    );
    let f = b.fil("f");
    let mut noms: Vec<String> = fs::read_dir(&f)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    noms.sort();
    assert_eq!(
        noms,
        [
            ".env.example",
            ".gitignore",
            "a.txt",
            "garde.log",
            "lien",
            "s.sh",
            "src"
        ]
    );
    assert_eq!(lu(&f, "src/é \"x\" y.rs"), "x");
    let mode = |n: &str| f.join(n).metadata().unwrap().permissions().mode() & 0o111;
    assert_ne!(mode("s.sh"), 0);
    assert_eq!(mode("a.txt"), 0);
    assert_eq!(fs::read_link(f.join("lien")).unwrap(), Path::new("a.txt"));
    // Une seconde fois, ou dans un dossier occupé : non.
    let encore = |id: &str, d: &Path| b.depot.ouvrir_fil(id, &b.projet(), d).unwrap_err();
    assert!(matches!(encore("f", &b.fil("g")), Echec::DejaLa));
    assert!(matches!(encore("g", &f), Echec::DejaLa));
}

#[test]
fn a_finished_step_reaches_the_project_then_the_other_threads() {
    let b = Banc::nouveau(&[("p.txt", &page(&[])), ("vieux", "v"), ("d/f/seul", "s")]);
    let (x, y) = (b.ouvrir("x"), b.ouvrir("y"));
    assert_eq!(b.partager("x").reunion, Reunion::Rien);
    ecrire(&x, "p.txt", &page(&[(1, "de x")]));
    ecrire(&x, "neuf/n", "n");
    fs::remove_file(x.join("vieux")).unwrap();
    fs::remove_dir_all(x.join("d")).unwrap();
    ecrire(&y, "p.txt", &page(&[(8, "de y")]));
    // L'humain écrit aussi dans le projet.
    ecrire(&b.projet(), "h", "humain");
    let p = b.partager("x");
    assert_eq!(p.reunion, faite(&["d/f/seul", "neuf/n", "p.txt", "vieux"]));
    assert_eq!(p.recus, ["h"]);
    assert_eq!(lu(&b.projet(), "neuf/n"), "n");
    assert!(!b.projet().join("vieux").exists());
    assert!(!b.projet().join("d").exists(), "un dossier vidé part");
    let p = b.partager("y");
    assert_eq!(p.reunion, faite(&["p.txt"]));
    assert_eq!(p.recus, ["d/f/seul", "h", "neuf/n", "p.txt", "vieux"]);
    let deux = page(&[(1, "de x"), (8, "de y")]);
    assert_eq!(lu(&b.projet(), "p.txt"), deux);
    assert_eq!(lu(&y, "p.txt"), deux);
    // Rien de neuf à donner, mais à recevoir.
    let p = b.partager("x");
    assert_eq!((p.reunion, p.recus), (faite(&[]), textes(&["p.txt"])));
    assert_eq!(lu(&x, "p.txt"), deux);
    for f in ["x", "y"] {
        assert_eq!(b.partager(f).reunion, Reunion::Rien);
    }
}

#[test]
fn the_second_to_share_settles_the_conflict() {
    let b = Banc::nouveau(&[("p", &page(&[])), ("o", "\0a"), ("q", "q")]);
    let (x, y) = (b.ouvrir("x"), b.ouvrir("y"));
    ecrire(&x, "p", &page(&[(4, "de x")]));
    ecrire(&x, "o", "\0x");
    ecrire(&y, "p", &page(&[(4, "de y")]));
    ecrire(&y, "o", "\0y");
    ecrire(&y, "r", "r");
    b.partager("x");
    let conflits = Conflits {
        marques: textes(&["p"]),
        gardes: textes(&["o"]),
    };
    assert_eq!(b.partager("y").reunion, Reunion::Conflits(conflits));
    // Le projet n'a rien reçu de y ; son dossier a les deux versions.
    assert_eq!(lu(&b.projet(), "p"), page(&[(4, "de x")]));
    assert!(!b.projet().join("r").exists());
    let marque = lu(&y, "p");
    assert!(
        marque.contains("<<<<<<< ce-fil\nde y\n=======\nde x\n>>>>>>> projet\n"),
        "{marque}"
    );
    assert_eq!(lu(&y, "o"), "\0y");
    // Des marques n'entrent jamais, même deux fois de suite.
    for _ in 0..2 {
        assert_eq!(b.partager("y").reunion, Reunion::Marques(textes(&["p"])));
    }
    ecrire(&y, "p", &page(&[(4, "de x et y")]));
    assert_eq!(b.partager("y").reunion, faite(&["o", "p", "r"]));
    assert_eq!(lu(&b.projet(), "p"), page(&[(4, "de x et y")]));
    assert_eq!(lu(&b.projet(), "o"), "\0y");
    // Un fichier qui montre des marques sans conflit passe.
    ecrire(&y, "doc", "<<<<<<< exemple\n");
    assert_eq!(b.partager("y").reunion, faite(&["doc"]));
}

#[test]
fn what_does_not_travel_is_never_taken_for_deleted() {
    let b = Banc::nouveau(&[("grand", "g"), ("cle", "c"), ("d/x", "x"), ("l", "l")]);
    let x = b.ouvrir("x");
    ecrire(&x, "grand", &"g".repeat(1001));
    ecrire(&x, "cle", "avant motdepasse après");
    ecrire(&x, ".gitignore", "d/\n");
    fs::remove_file(x.join("l")).unwrap();
    symlink("/etc/passwd", x.join("l")).unwrap();
    b.depot.taire(textes(&["court", "motdepasse"]));
    let p = b.partager("x");
    assert_eq!(
        motifs(&p.ecarts),
        [
            ("cle", Motif::Secret),
            ("d", Motif::Ignore),
            ("grand", Motif::TropGros),
            ("l", Motif::Lien),
        ]
    );
    assert_eq!(p.reunion, faite(&[".gitignore"]));
    for (chemin, texte) in [("grand", "g"), ("cle", "c"), ("d/x", "x"), ("l", "l")] {
        assert_eq!(lu(&b.projet(), chemin), texte);
    }
    // Tout juste de la bonne taille, et un mot court ne compte pas.
    ecrire(&x, "grand", &"g".repeat(1000));
    ecrire(&x, "cle", "court");
    assert_eq!(b.partager("x").reunion, faite(&["cle", "grand"]));
}

#[test]
fn a_new_secret_applies_to_files_already_read() {
    let b = Banc::nouveau(&[("a", "a")]);
    let x = b.ouvrir("x");
    ecrire(&x, "note", "motdepasse");
    std::thread::sleep(std::time::Duration::from_millis(3100));
    assert_eq!(b.depot.sauver("x", &x).unwrap().ecarts, []);
    b.depot.taire(textes(&["motdepasse"]));
    let s = b.depot.sauver("x", &x).unwrap();
    assert_eq!(motifs(&s.ecarts), [("note", Motif::Secret)]);
}

#[test]
fn a_file_that_does_not_travel_is_never_overwritten() {
    let b = Banc::nouveau(&[(".gitignore", "local\n"), ("local", "à l'humain")]);
    let x = b.ouvrir("x");
    ecrire(&x, ".gitignore", "");
    ecrire(&x, "local", "de l'agent");
    ecrire(&x, "autre", "o");
    ecrire(&x, "neuf/n", "n");
    let refus = b.depot.partager("x", &x, &b.projet(), "É").unwrap_err();
    assert!(
        matches!(&refus, Echec::Occupe(c) if *c == ["local"]),
        "{refus}"
    );
    assert_eq!(lu(&b.projet(), "local"), "à l'humain");
    assert!(!b.projet().join("autre").exists(), "rien n'entre à moitié");
    assert!(!b.projet().join("neuf").exists());
    assert!(!b.projet().join("neuf").exists());
    // Rien n'est perdu : une fois retiré, le reste entre.
    fs::remove_file(x.join("local")).unwrap();
    assert_eq!(
        b.partager("x").reunion,
        faite(&[".gitignore", "autre", "neuf/n"])
    );
    // Dans l'autre sens aussi : ce que le fil garde pour lui y reste.
    let b = Banc::nouveau(&[("a", "a")]);
    let x = b.ouvrir("x");
    ecrire(&x, "gros", &"g".repeat(1001));
    ecrire(&b.projet(), "gros", "petit");
    let refus = b.depot.partager("x", &x, &b.projet(), "É").unwrap_err();
    assert!(matches!(refus, Echec::Occupe(_)));
    assert_eq!(lu(&x, "gros").len(), 1001);
}

#[test]
fn a_file_and_a_folder_can_trade_places() {
    let b = Banc::nouveau(&[("a", "a"), ("d/e/x", "x"), ("d/y", "y")]);
    let x = b.ouvrir("x");
    fs::remove_file(x.join("a")).unwrap();
    ecrire(&x, "a/b/c", "c");
    fs::remove_dir_all(x.join("d")).unwrap();
    ecrire(&x, "d", "d");
    b.partager("x");
    assert_eq!(lu(&b.projet(), "a/b/c"), "c");
    assert_eq!(lu(&b.projet(), "d"), "d");
    // Un dossier où reste autre chose n'est pas remplacé.
    let b = Banc::nouveau(&[("d/x", "x"), (".gitignore", "*.log\n"), ("d/n.log", "n")]);
    let x = b.ouvrir("x");
    fs::remove_dir_all(x.join("d")).unwrap();
    ecrire(&x, "d", "d");
    let refus = b.depot.partager("x", &x, &b.projet(), "É").unwrap_err();
    assert!(matches!(refus, Echec::Occupe(c) if c == ["d"]));
    assert_eq!(lu(&b.projet(), "d/x"), "x");
}

#[test]
fn links_and_rights_travel_without_ever_leaving() {
    let b = Banc::nouveau(&[("a", "a"), ("l", "un fichier"), ("s", "s"), ("t", "t")]);
    symlink("a", b.projet().join("k")).unwrap();
    fs::set_permissions(b.projet().join("s"), fs::Permissions::from_mode(0o600)).unwrap();
    let x = b.ouvrir("x");
    fs::remove_file(x.join("l")).unwrap();
    symlink("a", x.join("l")).unwrap();
    fs::remove_file(x.join("k")).unwrap();
    ecrire(&x, "k", "plus un lien");
    fs::set_permissions(x.join("s"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(b.partager("x").reunion, faite(&["k", "l", "s"]));
    let p = b.projet();
    assert_eq!(fs::read_link(p.join("l")).unwrap(), Path::new("a"));
    assert!(!p.join("k").is_symlink());
    assert_eq!(
        (lu(&p, "k"), lu(&p, "a")),
        ("plus un lien".into(), "a".into())
    );
    let mode = p.join("s").metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700, "lisible par lui seul, comme avant");
    // Le projet barre un chemin par un lien : rien ne passe dehors.
    let dehors = b.dir.path().join("dehors");
    fs::create_dir(&dehors).unwrap();
    symlink(&dehors, p.join("trou")).unwrap();
    ecrire(&x, "trou/f", "f");
    let refus = b.depot.partager("x", &x, &p, "É").unwrap_err();
    assert!(matches!(refus, Echec::Occupe(c) if c == ["trou/f"]));
    assert_eq!(fs::read_dir(&dehors).unwrap().count(), 0);
}

#[test]
fn a_tool_running_in_a_shared_folder_never_runs() {
    let b = Banc::nouveau(&[
        ("a", "a"),
        (".gitattributes", "* filter=x merge=x diff=x\n"),
    ]);
    let x = b.ouvrir("x");
    let temoin = b.dir.path().join("temoin");
    let config = format!(
        "[filter \"x\"]\n\tclean = touch {0}\n\tsmudge = touch {0}\n[merge \"x\"]\n\tdriver = touch {0}\n[core]\n\tfsmonitor = touch {0}\n",
        temoin.display()
    );
    ecrire(&x, ".git/config", &config);
    ecrire(&x, "a", "de x");
    ecrire(&b.projet(), "a", "de l'humain");
    assert!(matches!(b.partager("x").reunion, Reunion::Conflits(_)));
    assert!(!temoin.exists());
}

#[test]
fn a_backup_without_anything_new_is_the_last_one() {
    let b = Banc::nouveau(&[("a", "a")]);
    let x = b.ouvrir("x");
    ecrire(&x, "neuf", "n");
    let s = b.depot.sauver("x", &x).unwrap();
    // Dans la même seconde, une autre photo aurait le même nom.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert_eq!(b.depot.sauver("x", &x).unwrap().commit, s.commit);
}

#[test]
fn a_backup_is_taken_mid_turn_and_rebuilt_elsewhere() {
    let b = Banc::nouveau(&[("a", "a"), ("p", &page(&[]))]);
    let x = b.ouvrir("x");
    let vide = b.depot.sauver("x", &x).unwrap();
    ecrire(&x, "p", "à moitié écr");
    ecrire(&x, "neuf", "jamais suivi");
    ecrire(&x, "x.log", "l");
    ecrire(&x, ".gitignore", "*.log\n");
    let s = b.depot.sauver("x", &x).unwrap();
    assert_ne!(s.commit, vide.commit);
    assert_eq!(motifs(&s.ecarts), [("x.log", Motif::Ignore)]);
    assert_eq!(lu(&b.projet(), "p"), page(&[]), "le projet n'a rien reçu");

    let autre = Banc::nouveau(&[]);
    let passer = |de: &Banc, a: &Banc, arrivee| {
        let mut flux = Vec::new();
        let connus = a.depot.connus().unwrap();
        de.depot.envoyer("x", &connus, &mut flux).unwrap();
        let etat = a.depot.recevoir("x", arrivee, &flux[..], 1 << 20).unwrap();
        (etat, flux.len())
    };
    let (etat, entier) = passer(&b, &autre, Arrivee::Suite);
    assert_eq!(etat, s.commit, "tout est arrivé");
    autre.depot.refaire("x", &autre.fil("x")).unwrap();
    let la = autre.fil("x");
    assert_eq!(lu(&la, "p"), "à moitié écr");
    assert_eq!(lu(&la, "neuf"), "jamais suivi");
    assert!(!la.join("x.log").exists());
    // Il continue là-bas ; le projet, lui, est resté ici.
    ecrire(&la, "suite", "s");
    autre.depot.sauver("x", &la).unwrap();
    let (_, suite) = passer(&autre, &b, Arrivee::Suite);
    assert!(
        suite < entier,
        "seulement ce qui manque : {suite} < {entier}"
    );
    ecrire(&b.projet(), "h", "h");
    let r = b.depot.reunir("x", &b.projet(), "Étape").unwrap();
    assert_eq!(r, faite(&[".gitignore", "neuf", "p", "suite"]));
    passer(&b, &autre, Arrivee::Suite);
    assert_eq!(autre.depot.avancer("x", &la).unwrap(), ["h"]);
    assert_eq!(autre.depot.avancer("x", &la).unwrap(), textes(&[]));
    assert_eq!(lu(&la, "h"), "h");
}

#[test]
fn work_done_while_sharing_is_kept_for_the_next_step() {
    let b = Banc::nouveau(&[("a", "a"), ("p", &page(&[]))]);
    let x = b.ouvrir("x");
    ecrire(&x, "p", &page(&[(1, "un")]));
    b.depot.sauver("x", &x).unwrap();
    ecrire(&b.projet(), "a", "de l'humain");
    ecrire(&b.projet(), "p", &page(&[(8, "h")]));
    b.depot.reunir("x", &b.projet(), "É").unwrap();
    // L'agent a continué sur le même fichier avant de recevoir la suite.
    ecrire(&x, "p", &page(&[(1, "deux")]));
    let refus = b.depot.avancer("x", &x).unwrap_err();
    assert!(matches!(refus, Echec::Occupe(c) if c == ["p"]));
    assert_eq!(lu(&x, "a"), "a", "rien n'est touché");
    let p = b.partager("x");
    assert_eq!(p.reunion, faite(&["p"]));
    assert_eq!(p.recus, ["a", "p"]);
    let tout = page(&[(1, "deux"), (8, "h")]);
    assert_eq!((lu(&x, "p"), lu(&b.projet(), "p")), (tout.clone(), tout));
}

#[test]
fn a_thread_opens_for_another_machine() {
    let serveur = Banc::nouveau(&[("a", "a"), ("x.log", "x"), (".gitignore", "*.log")]);
    let depot = &serveur.depot;
    assert_eq!(depot.etat("x").unwrap(), None);
    let ecarts = depot.ouvrir_ailleurs("x", &serveur.projet()).unwrap();
    assert_eq!(motifs(&ecarts), [("x.log", Motif::Ignore)]);
    let encore = depot.ouvrir_ailleurs("x", &serveur.projet());
    assert!(matches!(encore, Err(Echec::DejaLa)));
    let depart = depot.etat("x").unwrap().unwrap();
    assert!(!depart.a_poser);

    let pc = Banc::nouveau(&[]);
    let mut flux = Vec::new();
    depot.envoyer("x", &[], &mut flux).unwrap();
    let recu = pc.depot.recevoir("x", Arrivee::Suite, &flux[..], 1 << 20);
    assert_eq!(recu.unwrap(), depart.dernier);
    pc.depot.refaire("x", &pc.fil("x")).unwrap();
    assert_eq!(lu(&pc.fil("x"), "a"), "a");
    ecrire(&pc.fil("x"), "b", "b");
    let s = pc.depot.sauver("x", &pc.fil("x")).unwrap();
    let mut flux = Vec::new();
    pc.depot.envoyer("x", &[], &mut flux).unwrap();
    depot
        .recevoir("x", Arrivee::Suite, &flux[..], 1 << 20)
        .unwrap();
    depot.reunir("x", &serveur.projet(), "É").unwrap();
    assert_eq!(lu(&serveur.projet(), "b"), "b");
    let a_poser = Etat {
        dernier: s.commit,
        a_poser: true,
    };
    assert_eq!(depot.etat("x").unwrap(), Some(a_poser));
    assert!(depot.etat("../x").is_err());
}

#[test]
fn what_stayed_on_a_killed_machine_is_offered_back() {
    let serveur = Banc::nouveau(&[("p", &page(&[])), ("q", &page(&[])), ("r", "r"), ("m", "m")]);
    let x = serveur.ouvrir("x");
    ecrire(&x, "p", &page(&[(1, "sauvé")]));
    serveur.depot.sauver("x", &x).unwrap();
    let pc = Banc::nouveau(&[]);
    let mut flux = Vec::new();
    serveur.depot.envoyer("x", &[], &mut flux).unwrap();
    let recu = pc.depot.recevoir("x", Arrivee::Suite, &flux[..], 1 << 20);
    recu.unwrap();
    let la = pc.fil("x");
    pc.depot.refaire("x", &la).unwrap();
    // Le PC travaille, puis s'arrête sans rien envoyer.
    ecrire(&la, "p", &page(&[(1, "sauvé"), (8, "du pc")]));
    ecrire(&la, "q", &page(&[(5, "du pc")]));
    ecrire(&la, "r", "pareil");
    ecrire(&la, "seul", "s");
    // Le serveur reprend de ce qu'il avait, et avance.
    let ici = serveur.fil("x2");
    serveur.depot.refaire("x", &ici).unwrap();
    assert_eq!(serveur.depot.restes("x").unwrap(), []);
    ecrire(&ici, "p", &page(&[(1, "sauvé et repris")]));
    ecrire(&ici, "q", &page(&[(5, "du serveur")]));
    ecrire(&ici, "r", "pareil");
    serveur
        .depot
        .partager("x", &ici, &serveur.projet(), "É")
        .unwrap();
    pc.depot.sauver("x", &la).unwrap();
    let mut flux = Vec::new();
    let connus = serveur.depot.connus().unwrap();
    pc.depot.envoyer("x", &connus, &mut flux).unwrap();
    let recu = serveur
        .depot
        .recevoir("x", Arrivee::Reste, &flux[..], 1 << 20);
    recu.unwrap();
    let reste = |chemin: &str, aussi_change| Reste {
        chemin: chemin.into(),
        aussi_change,
    };
    assert_eq!(
        serveur.depot.restes("x").unwrap(),
        [reste("p", true), reste("q", true), reste("seul", false)]
    );
    let r = serveur.depot.recuperer("x", &ici).unwrap();
    assert_eq!(r.repris, ["p", "q", "seul"]);
    assert_eq!(r.conflits.marques, ["q"]);
    assert_eq!(lu(&ici, "p"), page(&[(1, "sauvé et repris"), (8, "du pc")]));
    let q = lu(&ici, "q");
    assert!(q.contains("du serveur") && q.contains("du pc"), "{q}");
    assert_eq!(serveur.depot.restes("x").unwrap(), []);
    let partager = || {
        let p = serveur.depot.partager("x", &ici, &serveur.projet(), "É");
        p.unwrap().reunion
    };
    assert_eq!(partager(), Reunion::Marques(textes(&["q"])));
    ecrire(&ici, "q", &page(&[(5, "des deux")]));
    assert_eq!(partager(), faite(&["p", "q", "seul"]));
    assert!(matches!(
        serveur.depot.recuperer("x", &ici),
        Err(Echec::Inconnu)
    ));
}

#[test]
fn a_damaged_or_foreign_stream_changes_nothing() {
    let b = Banc::nouveau(&[("a", "a")]);
    let x = b.ouvrir("x");
    ecrire(&x, "b", "b");
    let s = b.depot.sauver("x", &x).unwrap();
    let mut flux = Vec::new();
    b.depot.envoyer("x", &[], &mut flux).unwrap();
    let autre = Banc::nouveau(&[]);
    let recevoir = |o: &[u8], max| autre.depot.recevoir("x", Arrivee::Suite, o, max);
    assert!(recevoir(&flux[..flux.len() - 5], 1 << 20).is_err());
    assert!(recevoir(&flux, 20).is_err(), "trop gros");
    assert!(recevoir(b"", 1 << 20).is_err());
    let coupe = flux.windows(2).position(|w| w == b"\n\n").unwrap() + 2;
    let (tete, paquet) = flux.split_at(coupe);
    let tete = String::from_utf8(tete.to_vec()).unwrap();
    let avec = |t: String| [t.as_bytes(), paquet].concat();
    for (mauvaise, pourquoi) in [
        (tete.replace("partage 1", "partage 2"), "version"),
        (tete.replace("fil ", "reprise "), "rôle"),
        (tete.replace(&s.commit, &"0".repeat(64)), "absent"),
        (tete.replace(&s.commit, "--all"), "option"),
        ("binome-partage 1\n\n".into(), "vide"),
        (
            tete.replace(
                "\n\n",
                &format!("\nfil {0}\nfil {0}\nfil {0}\nfil {0}\n\n", s.commit),
            ),
            "long",
        ),
    ] {
        assert!(recevoir(&avec(mauvaise), 1 << 20).is_err(), "{pourquoi}");
    }
    assert_eq!(autre.depot.connus().unwrap(), textes(&[]));
    // Il manque ce que l'autre est censé avoir.
    let mut maigre = Vec::new();
    let connus = b.depot.connus().unwrap();
    b.depot.envoyer("x", &connus, &mut maigre).unwrap();
    let neuf = Banc::nouveau(&[]);
    let r = neuf
        .depot
        .recevoir("x", Arrivee::Suite, &maigre[..], 1 << 20);
    assert!(r.is_err());
    assert_eq!(recevoir(&flux, 1 << 20).unwrap(), s.commit);
    assert_eq!(recevoir(&maigre, 1 << 20).unwrap(), s.commit);
}

#[test]
fn a_hostile_tree_is_refused() {
    let b = Banc::nouveau(&[("a", "a")]);
    b.ouvrir("x");
    let git = &b.depot.git;
    let id = git.faire(&["hash-object", "-w", "--stdin"], b"x").unwrap();
    let id = String::from_utf8(id).unwrap().trim().to_string();
    for ligne in [
        format!("100644 blob {id}\t..\0"),
        format!("100644 blob {id}\t.git\0"),
        format!("160000 commit {}\tsous\0", "1".repeat(64)),
        format!("100644 blob {id}\ta\\b\0"),
    ] {
        let arbre = git
            .faire(&["mktree", "-z", "--missing"], ligne.as_bytes())
            .unwrap();
        let arbre = String::from_utf8(arbre).unwrap();
        let lu = b.depot.tenir().arbre(arbre.trim());
        assert!(matches!(lu, Err(Echec::Refuse(_))), "{ligne:?}");
    }
    // Un lien fabriqué ailleurs ne se pose pas.
    let cible = git
        .faire(&["hash-object", "-w", "--stdin"], b"/etc/passwd")
        .unwrap();
    let e = Entree {
        sorte: Sorte::Lien,
        id: String::from_utf8(cible).unwrap().trim().to_string(),
    };
    let vers = b.fil("vers");
    fs::create_dir(&vers).unwrap();
    let apres = Arbre::from([("l".to_string(), e)]);
    let pose = b.depot.tenir().poser(&vers, &Arbre::new(), &apres);
    assert!(matches!(pose, Err(Echec::Refuse(_))));
    assert_eq!(fs::read_dir(&vers).unwrap().count(), 0);
}

#[test]
fn an_unknown_or_strange_thread_is_refused() {
    let b = Banc::nouveau(&[("a", "a")]);
    let d = b.fil("d");
    fs::create_dir(&d).unwrap();
    for id in ["", "../x", "a b", "inconnu"] {
        assert!(matches!(b.depot.sauver(id, &d), Err(Echec::Inconnu)));
        assert!(matches!(b.depot.refaire(id, &d), Err(Echec::Inconnu)));
        let r = b.depot.reunir(id, &b.projet(), "É");
        assert!(matches!(r, Err(Echec::Inconnu)));
        let e = b.depot.envoyer(id, &[], &mut Vec::new());
        assert!(matches!(e, Err(Echec::Inconnu)));
    }
    b.ouvrir("a-b_c");
    let r = b.depot.ouvrir_fil("a/b", &b.projet(), &d);
    assert!(matches!(r, Err(Echec::Inconnu)));
}

#[test]
fn a_forgotten_thread_leaves_what_it_shared() {
    let b = Banc::nouveau(&[("a", "a")]);
    let x = b.ouvrir("x");
    ecrire(&x, "b", "b");
    b.partager("x");
    ecrire(&x, "c", "c");
    b.depot.sauver("x", &x).unwrap();
    b.depot.retirer("x").unwrap();
    let y = b.ouvrir("x2");
    let paquets = || {
        let liste = fs::read_dir(b.dir.path().join("depot/objects/pack")).unwrap();
        liste.count()
    };
    assert_eq!(paquets(), 0);
    // Sauver sans rien de neuf ne laisse rien traîner.
    for _ in 0..20 {
        b.depot.sauver("x2", &y).unwrap();
    }
    assert_eq!(paquets(), 0);
    b.depot.menage().unwrap();
    assert_ne!(paquets(), 0);
    assert!(matches!(b.depot.sauver("x", &x), Err(Echec::Inconnu)));
    assert_eq!(b.depot.connus().unwrap().len(), 1, "le projet seul");
    assert_eq!(lu(&b.projet(), "b"), "b");
    assert_eq!(lu(&y, "b"), "b");
}

#[test]
fn a_folder_too_big_is_refused_whole() {
    let b = Banc::nouveau(&[]);
    for i in 0..5 {
        ecrire(&b.projet(), &format!("f{i}"), &"x".repeat(1000));
    }
    let x = b.ouvrir("x");
    ecrire(&x, "de trop", "y");
    let refus = b.depot.sauver("x", &x).unwrap_err();
    assert!(matches!(refus, Echec::TropGros(5001)), "{refus}");
}

#[test]
fn an_unchanged_file_is_not_read_again() {
    let b = Banc::nouveau(&[("a", "a"), ("b", "b")]);
    let x = b.ouvrir("x");
    ecrire(&x, "b", "changé");
    let premier = b.depot.sauver("x", &x).unwrap().commit;
    let vus = |b: &Banc| b.depot.tenir().memoire.combien(&b.fil("x"));
    assert_eq!(vus(&b), 0, "trop récents pour s'y fier");
    std::thread::sleep(std::time::Duration::from_millis(3100));
    b.depot.sauver("x", &x).unwrap();
    assert_eq!(vus(&b), 2);
    // Fausser ce qu'on en retient montre qu'il ne se relit pas.
    let faux = b.depot.tenir().memoire.fausser(&x, "a", "b");
    assert!(faux);
    let s = b.depot.sauver("x", &x).unwrap().commit;
    let arbre = b.depot.tenir().arbre(&s).unwrap();
    assert_eq!(arbre["a"], arbre["b"]);
    // Une écriture suffit à le relire.
    ecrire(&x, "a", "a");
    let s = b.depot.sauver("x", &x).unwrap().commit;
    let t = b.depot.tenir();
    assert_eq!(t.arbre(&s).unwrap(), t.arbre(&premier).unwrap());
    drop(t);
    // Rien de neuf : le même état ressert.
    assert_eq!(b.depot.sauver("x", &x).unwrap().commit, s);
}

#[test]
fn names_and_things_that_cannot_travel_are_listed() {
    use std::os::unix::ffi::OsStrExt;
    let b = Banc::nouveau(&[("bon", "b"), ("a\\b", "non"), (".binome-en-cours-1", "non")]);
    let p = b.projet();
    fs::write(p.join(std::ffi::OsStr::from_bytes(b"\xffx")), "non").unwrap();
    let _prise = std::os::unix::net::UnixListener::bind(p.join("prise")).unwrap();
    let ecarts = b.depot.ouvrir_fil("x", &p, &b.fil("x")).unwrap();
    assert_eq!(
        motifs(&ecarts),
        [
            ("a\\b", Motif::Nom),
            ("prise", Motif::Special),
            ("\u{fffd}x", Motif::Nom),
        ]
    );
    assert_eq!(fs::read_dir(b.fil("x")).unwrap().count(), 1);
}

#[test]
fn someone_else_writing_is_waited_for_but_not_forever() {
    let essais = |rates: usize| {
        let mut n = 0;
        let fin = insister(|| {
            n += 1;
            if n <= rates {
                return Err(Echec::Occupe(vec![]));
            }
            Ok(())
        });
        (n, fin.is_ok())
    };
    assert_eq!(essais(0), (1, true));
    assert_eq!(essais(2), (3, true));
    assert_eq!(essais(9), (3, false));
    let mut n = 0;
    let autre: Result<(), Echec> = insister(|| {
        n += 1;
        Err(Echec::Inconnu)
    });
    assert!(autre.is_err());
    assert_eq!(n, 1);
}

#[test]
fn a_result_made_for_an_older_state_is_never_laid_down() {
    let b = Banc::nouveau(&[("a", "a")]);
    let x = b.ouvrir("x");
    ecrire(&x, "b", "b");
    b.depot.sauver("x", &x).unwrap();
    b.depot.reunir("x", &b.projet(), "É").unwrap();
    ecrire(&x, "c", "c");
    b.depot.sauver("x", &x).unwrap();
    assert_eq!(b.depot.avancer("x", &x).unwrap(), textes(&[]));
    assert_eq!(lu(&x, "c"), "c");
    assert_eq!(b.partager("x").reunion, faite(&["c"]));
}

#[test]
fn a_folder_too_deep_is_refused() {
    let b = Banc::nouveau(&[]);
    ecrire(&b.projet(), &format!("{}f", "d/".repeat(63)), "f");
    b.ouvrir("x");
    ecrire(&b.projet(), &format!("{}f", "d/".repeat(64)), "f");
    let refus = b.depot.ouvrir_fil("y", &b.projet(), &b.fil("y"));
    assert!(matches!(refus, Err(Echec::TropDeFichiers)));
}

#[test]
fn leftovers_can_be_forgotten() {
    let b = Banc::nouveau(&[("a", "a")]);
    let x = b.ouvrir("x");
    let ici = b.fil("ici");
    b.depot.refaire("x", &ici).unwrap();
    ecrire(&x, "b", "b");
    let autre = Banc::nouveau(&[]);
    let passer = |de: &Banc, a: &Banc, arrivee| {
        let mut flux = Vec::new();
        de.depot.envoyer("x", &[], &mut flux).unwrap();
        a.depot.recevoir("x", arrivee, &flux[..], 1 << 20).unwrap();
    };
    passer(&b, &autre, Arrivee::Suite);
    autre.depot.sauver("x", &x).unwrap();
    passer(&autre, &b, Arrivee::Reste);
    assert_eq!(b.depot.restes("x").unwrap().len(), 1);
    b.depot.oublier_restes("x").unwrap();
    assert_eq!(b.depot.restes("x").unwrap(), []);
}

#[test]
fn a_disk_error_is_told_as_such() {
    let b = Banc::nouveau(&[("a", "a")]);
    b.ouvrir("x");
    let t = b.depot.tenir();
    let a = t.arbre(COMMUN).unwrap()["a"].clone();
    let apres = Arbre::from([("n".repeat(300), a)]);
    let pose = t.poser(&b.projet(), &Arbre::new(), &apres);
    assert!(matches!(pose, Err(Echec::Disque(_))));
}

#[test]
fn an_operation_cut_halfway_can_be_done_again() {
    let b = Banc::nouveau(&[("a", "a"), ("vieux", "v")]);
    let x = b.ouvrir("x");
    ecrire(&x, "a", "changé");
    ecrire(&x, "neuf", "n");
    fs::remove_file(x.join("vieux")).unwrap();
    let apres = b.depot.sauver("x", &x).unwrap().commit;
    let t = b.depot.tenir();
    let (avant, apres) = (t.arbre(COMMUN).unwrap(), t.arbre(&apres).unwrap());
    for _ in 0..2 {
        let pose = t.poser(&b.projet(), &avant, &apres).unwrap();
        assert_eq!(pose, ["a", "neuf", "vieux"]);
    }
    assert_eq!(lu(&b.projet(), "a"), "changé");
}

#[test]
fn un_fichier_depose_est_prive_et_reste_dans_son_dossier() {
    let d = tempfile::tempdir().unwrap();
    let (foyer, dehors) = (d.path().join("foyer"), d.path().join("dehors"));
    for x in [&foyer, &dehors] {
        std::fs::create_dir(x).unwrap();
    }
    for texte in ["un", "deux"] {
        deposer(&foyer, ".claude/jeton", texte.as_bytes()).unwrap();
        let f = foyer.join(".claude/jeton");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), texte);
        assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    symlink(&dehors, foyer.join("lien")).unwrap();
    for faux in ["../dehors/x", "/x", "lien/x", ""] {
        assert!(deposer(&foyer, faux, b"x").is_err(), "{faux}");
    }
    assert_eq!(std::fs::read_dir(&dehors).unwrap().count(), 0);
}
