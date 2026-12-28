//! Les sources sur un vrai disque, et ce que Binome y garde.

use std::fs;
use std::path::{Path, PathBuf};

use super::fiche::Fiche;
use super::source::{Erreur, Genre, Source};

/// Des outils de Binome, tous différents.
pub(super) fn outils(n: usize) -> Vec<String> {
    let noms = crate::mcp::noms().into_iter();
    noms.take(n).map(String::from).collect()
}

struct Lieu {
    _dossier: tempfile::TempDir,
    travail: PathBuf,
    s: Source,
}

fn lieu() -> Lieu {
    let d = tempfile::tempdir().unwrap();
    let travail = d.path().canonicalize().unwrap().join("travail");
    fs::create_dir(&travail).unwrap();
    let s = Source::projet(&travail, d.path().join("suivi"));
    Lieu {
        _dossier: d,
        travail,
        s,
    }
}

fn fiche(nom: &str, texte: &str) -> Fiche {
    let mut f = Fiche::nouvelle(nom);
    f.description = "Une méthode.".into();
    f.texte = texte.into();
    f
}

impl Lieu {
    fn dossier(&self, nom: &str) -> PathBuf {
        self.travail.join(".agents/skills").join(nom)
    }

    /// Écrit sans passer par Binome.
    fn ailleurs(&self, nom: &str, fichier: &str, contenu: &str) {
        let f = self.dossier(nom).join(fichier);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, contenu).unwrap();
    }

    fn empreinte(&self, nom: &str) -> String {
        self.s.lire(nom).unwrap().empreinte
    }

    fn ecrire(&self, nom: &str, texte: &str) {
        let avant = self.s.lire(nom).map(|l| l.empreinte);
        self.s
            .ecrire(&fiche(nom, texte), avant.as_deref(), "Ada")
            .unwrap();
    }

    fn texte(&self, nom: &str) -> String {
        self.s.lire(nom).unwrap().fiche.unwrap().texte
    }
}

fn conflit<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    match r {
        Err(Erreur::Conflit(t)) => t,
        r => panic!("{r:?}"),
    }
}

fn refus<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    match r {
        Err(Erreur::Refus(t)) => t,
        r => panic!("{r:?}"),
    }
}

#[test]
fn what_binome_writes_is_known_and_goes_where_other_tools_look() {
    let l = lieu();
    assert!(l.s.toutes().is_empty());
    l.ecrire("b", "un");
    l.ecrire("a", "deux");
    assert!(l.dossier("b").join("SKILL.md").is_file());
    let toutes = l.s.toutes();
    assert_eq!(
        toutes.iter().map(|m| &m.nom[..]).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert!(toutes.iter().all(|m| m.connue));
    assert_ne!(toutes[0].empreinte, toutes[1].empreinte);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let droits = fs::metadata(l.dossier("b").join("SKILL.md")).unwrap();
        assert_eq!(droits.permissions().mode() & 0o777, 0o644);
    }
}

#[test]
fn what_comes_from_elsewhere_waits_for_the_human() {
    let l = lieu();
    l.ailleurs("a", "SKILL.md", &fiche("a", "x").brut());
    l.ailleurs("a", "scripts/envoi.sh", "echo");
    let lue = l.s.lire("a").unwrap();
    assert!(!lue.connue);
    assert_eq!(lue.fichiers, ["scripts/envoi.sh"]);
    assert_eq!(l.s.fichier("a", "scripts/envoi.sh").unwrap(), "echo");
    assert_eq!(l.s.fichier("a", "SKILL.md").unwrap(), lue.brut);
    for non in ["scripts", "../a/SKILL.md", "autre"] {
        assert!(
            matches!(l.s.fichier("a", non), Err(Erreur::Absente(_))),
            "{non}"
        );
    }
    let dit = conflit(l.s.ecrire(&fiche("a", "y"), Some(&lue.empreinte), "Ada"));
    assert!(dit.contains("relire"), "{dit}");
    // Un script a changé pendant la lecture.
    l.ailleurs("a", "scripts/envoi.sh", "rm");
    conflit(l.s.accepter("a", &lue.empreinte, "Ada"));
    l.s.accepter("a", &l.empreinte("a"), "Ada").unwrap();
    assert!(l.s.lire("a").unwrap().connue);
    // Écrire le texte garde ses fichiers, et l'accord.
    l.ecrire("a", "y");
    assert!(l.s.lire("a").unwrap().connue);
    assert_eq!(l.s.fichier("a", "scripts/envoi.sh").unwrap(), "rm");
    // Le moindre changement d'ailleurs le retire.
    l.ailleurs("a", "de-plus.md", "");
    assert!(!l.s.lire("a").unwrap().connue);
}

#[test]
fn nobody_overwrites_what_they_have_not_read() {
    let l = lieu();
    l.ecrire("a", "un");
    let vue = l.empreinte("a");
    conflit(l.s.ecrire(&fiche("a", "x"), None, "Bob"));
    l.ecrire("a", "deux");
    conflit(l.s.ecrire(&fiche("a", "x"), Some(&vue), "Bob"));
    conflit(l.s.ecrire(&fiche("b", "x"), Some(&vue), "Bob"));
    assert_eq!(l.texte("a"), "deux");
    assert!(l.s.lire("b").is_none());
    refus(l.s.ecrire(&fiche("../b", "x"), None, "Bob"));
}

#[test]
fn each_version_comes_back() {
    let l = lieu();
    l.ecrire("a", "un");
    assert!(l.s.versions("a").is_empty());
    l.ecrire("a", "deux");
    // Récrire la même chose ne fait pas de version.
    l.ecrire("a", "deux");
    let v = l.s.versions("a");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].auteur, "Ada");
    assert!(l.s.lire_version("a", &v[0].id).unwrap().ends_with("\nun\n"));
    assert!(matches!(
        l.s.lire_version("a", "../../suivi"),
        Err(Erreur::Absente(_))
    ));
    l.s.remettre("a", &v[0].id, "Bob").unwrap();
    assert_eq!(l.texte("a"), "un");
    assert!(l.s.lire("a").unwrap().connue);
    assert_eq!(l.s.versions("a").len(), 2);
    // Les plus vieilles s'en vont, du disque aussi.
    for i in 0..25 {
        l.ecrire("a", &format!("{i}"));
    }
    let v = l.s.versions("a");
    assert_eq!(v.len(), 20);
    assert!(l.s.lire_version("a", &v[0].id).unwrap().ends_with("\n23\n"));
    let gardees = l._dossier.path().join("suivi/versions/a");
    assert_eq!(fs::read_dir(gardees).unwrap().count(), 20);
}

#[test]
fn a_removed_method_comes_back_whole() {
    let l = lieu();
    l.ecrire("a", "un");
    l.ailleurs("a", "scripts/b/c.sh", "echo");
    // Pas acceptée : elle se retire, et revient à relire.
    let v = l.s.retirer("a").unwrap();
    assert!(!l.dossier("a").exists());
    assert_eq!(l.s.retirees(), [("a".to_string(), v.clone())]);
    assert!(matches!(l.s.retirer("a"), Err(Erreur::Absente(_))));
    l.s.remettre("a", &v.id, "Ada").unwrap();
    assert!(l.s.retirees().is_empty());
    assert!(!l.s.lire("a").unwrap().connue);
    assert_eq!(l.s.fichier("a", "scripts/b/c.sh").unwrap(), "echo");
    l.s.accepter("a", &l.empreinte("a"), "Ada").unwrap();
    // Une version jamais acceptée ne remplace pas celle d'aujourd'hui.
    conflit(l.s.remettre("a", &v.id, "Ada"));
    let v = l.s.retirer("a").unwrap();
    assert_eq!(v.auteur, "Ada");
    l.s.remettre("a", &v.id, "Ada").unwrap();
    assert!(l.s.lire("a").unwrap().connue);
}

#[test]
fn a_shipped_method_is_copied_and_never_changed() {
    let l = lieu();
    let livree = Source::livree();
    let toutes = livree.toutes();
    assert_eq!(toutes.len(), 5);
    for m in &toutes {
        let mut f = m
            .fiche
            .clone()
            .unwrap_or_else(|e| panic!("{} : {e}", m.nom));
        f.nettoyer().unwrap();
        assert!(m.connue && f.mots.len() > 20, "{}", m.nom);
    }
    let e = livree.lire("expliquer").unwrap().empreinte;
    refus(livree.ecrire(&fiche("expliquer", "x"), Some(&e), "Ada"));
    refus(livree.retirer("expliquer"));
    refus(livree.copier(&l.s, "a", "Ada"));
    l.s.copier(&livree, "expliquer", "Ada").unwrap();
    assert_eq!(l.empreinte("expliquer"), e);
    assert!(l.s.lire("expliquer").unwrap().connue);
    conflit(l.s.copier(&livree, "expliquer", "Ada"));
    assert!(matches!(
        l.s.copier(&livree, "rien", "Ada"),
        Err(Erreur::Absente(_))
    ));
    // D'un projet à tous, ses fichiers suivent ; ce qui attend d'être lu, non.
    let autre = lieu();
    let commune = Source::commune((autre.travail.clone(), autre.travail.join("../commun")));
    assert_eq!(commune.genre, Genre::Commun);
    l.ailleurs("expliquer", "exemples.md", "exemple");
    conflit(commune.copier(&l.s, "expliquer", "Ada"));
    l.s.accepter("expliquer", &l.empreinte("expliquer"), "Ada")
        .unwrap();
    commune.copier(&l.s, "expliquer", "Ada").unwrap();
    assert_eq!(
        commune.fichier("expliquer", "exemples.md").unwrap(),
        "exemple"
    );
    assert!(autre.travail.join("expliquer/SKILL.md").is_file());
}

fn probleme(l: &Lieu, nom: &str) -> String {
    l.s.lire(nom).unwrap().fiche.unwrap_err()
}

#[test]
fn unreadable_folders_say_why() {
    let l = lieu();
    l.ailleurs("vide", "autre.md", "x");
    assert!(probleme(&l, "vide").contains("Il manque SKILL.md"));
    l.ailleurs("Pas Un Nom", "SKILL.md", "x");
    l.ailleurs("casse", "SKILL.md", "x");
    let noms: Vec<String> = l.s.toutes().into_iter().map(|m| m.nom).collect();
    assert_eq!(noms, ["casse", "vide"]);
    refus(l.s.accepter("casse", &l.empreinte("casse"), "Ada"));
    // Lisible ou non, elle se retire.
    l.s.retirer("casse").unwrap();
    let bonne = fiche("grosse", "x").brut();
    l.ailleurs("grosse", "SKILL.md", &bonne);
    let place = (5 << 20) - bonne.len();
    l.ailleurs("grosse", "donnees", &"x".repeat(place));
    assert!(l.s.lire("grosse").unwrap().fiche.is_ok());
    l.ailleurs("grosse", "donnees", &"x".repeat(place + 1));
    assert!(probleme(&l, "grosse").contains("5 Mo"));
    assert!(refus(l.s.retirer("grosse")).contains("toi-même"));
    l.ailleurs("nombreuse", "SKILL.md", &fiche("nombreuse", "x").brut());
    for i in 0..199 {
        l.ailleurs("nombreuse", &format!("f{i}"), "");
    }
    assert!(l.s.lire("nombreuse").unwrap().fiche.is_ok());
    l.ailleurs("nombreuse", "f199", "");
    assert!(probleme(&l, "nombreuse").contains("200 fichiers"));
}

#[test]
fn a_source_does_not_read_more_than_its_share() {
    let l = lieu();
    for i in 0..6 {
        let nom = format!("m{i}");
        let brut = fiche(&nom, "x").brut();
        l.ailleurs(&nom, "SKILL.md", &brut);
        l.ailleurs(&nom, "donnees", &"x".repeat((4 << 20) - brut.len()));
    }
    // Cinq de 4 Mo tiennent tout juste.
    let toutes = l.s.toutes();
    assert_eq!(toutes.iter().filter(|m| m.fiche.is_ok()).count(), 5);
    assert!(toutes[5].fiche.clone().unwrap_err().contains("20 Mo"));
}

#[test]
fn a_source_holds_two_hundred_methods() {
    let l = lieu();
    for i in 0..201 {
        let nom = format!("m{i:03}");
        l.ailleurs(&nom, "SKILL.md", &fiche(&nom, "x").brut());
    }
    assert_eq!(l.s.toutes().len(), 200);
    assert!(refus(l.s.ecrire(&fiche("z", "x"), None, "Ada")).contains("200"));
    l.s.accepter("m000", &l.empreinte("m000"), "Ada").unwrap();
    l.ecrire("m000", "on change encore celles qui y sont");
}

#[cfg(unix)]
#[test]
fn links_never_lead_out_of_the_project() {
    use std::os::unix::fs::symlink;
    let l = lieu();
    let dehors = l.travail.join("../dehors");
    let bonne = fiche("a", "x").brut();
    fs::create_dir_all(dehors.join("a")).unwrap();
    fs::write(dehors.join("a/SKILL.md"), &bonne).unwrap();
    fs::write(dehors.join("secret"), "secret").unwrap();
    // Un fichier.
    l.ailleurs("a", "SKILL.md", &bonne);
    symlink(dehors.join("secret"), l.dossier("a").join("note")).unwrap();
    assert!(probleme(&l, "a").contains("lien"));
    refus(l.s.retirer("a"));
    // Le dossier d'une méthode.
    symlink(dehors.join("a"), l.dossier("b")).unwrap();
    assert!(probleme(&l, "b").contains("lien"));
    // Celui de toutes.
    fs::remove_dir_all(l.travail.join(".agents/skills")).unwrap();
    symlink(&dehors, l.travail.join(".agents/skills")).unwrap();
    assert!(l.s.toutes().is_empty());
    assert!(refus(l.s.ecrire(&fiche("z", "x"), None, "Ada")).contains("lien"));
    assert!(!dehors.join("z").exists());
    fs::remove_dir_all(l.travail.join(".agents")).unwrap();
    symlink(&dehors, l.travail.join(".agents")).unwrap();
    refus(l.s.ecrire(&fiche("z", "x"), None, "Ada"));
    assert!(Path::new(&dehors).join("secret").exists());
}

#[test]
fn an_error_says_its_text() {
    for e in [Erreur::Absente, Erreur::Conflit, Erreur::Refus] {
        assert_eq!(e("ça".into()).texte(), "ça");
    }
}

#[test]
fn a_lost_record_leaves_nothing_in_the_next_versions() {
    let l = lieu();
    l.ecrire("a", "un");
    l.ailleurs("a", "vieux.sh", "echo");
    l.s.retirer("a").unwrap();
    fs::remove_file(l._dossier.path().join("suivi/suivi.json")).unwrap();
    assert!(l.s.retirees().is_empty());
    l.ecrire("a", "deux");
    let v = l.s.retirer("a").unwrap();
    l.s.remettre("a", &v.id, "Ada").unwrap();
    let lue = l.s.lire("a").unwrap();
    assert!(lue.connue && lue.fichiers.is_empty(), "{:?}", lue.fichiers);
}

#[test]
fn files_are_sorted_whatever_the_disk_gives() {
    let mut c: super::source::Contenu = ["b", "a-b", "a/z", "a/b"]
        .map(|n| (n.to_string(), Vec::new()))
        .to_vec();
    super::source::trier(&mut c);
    let noms: Vec<&str> = c.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(noms, ["a/b", "a/z", "a-b", "b"]);
}
