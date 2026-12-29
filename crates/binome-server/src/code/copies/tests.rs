use std::os::unix::fs::{PermissionsExt, symlink};

use serde_json::json;

use super::super::banc::{Banc, refus};
use super::*;

const A: &str = "a1";

fn exe(p: &Path) -> bool {
    p.metadata().unwrap().permissions().mode() & 0o111 != 0
}

impl Banc {
    /// Un chemin de la copie de l'agent.
    fn c(&self, relatif: &str) -> PathBuf {
        self.code.dossier_copie(A).unwrap().join(relatif)
    }

    /// Ce que l'agent écrit dans sa copie.
    fn ecrire_copie(&self, relatif: &str, texte: &str) {
        let p = self.c(relatif);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, texte).unwrap();
    }

    fn lire_copie(&self, relatif: &str) -> Option<String> {
        std::fs::read_to_string(self.c(relatif)).ok()
    }

    fn preparer(&self) -> Preparee {
        self.code.preparer_copie(A, "Ada").unwrap()
    }

    /// « genre chemin +plus -moins » de chaque fichier changé.
    fn changes(&self) -> Vec<String> {
        let c = self.code.copie(A).unwrap();
        assert_eq!(c.probleme, None);
        c.fichiers
            .iter()
            .map(|f| format!("{} {} +{} -{}", f.genre.mot(), f.chemin, f.plus, f.moins))
            .collect()
    }

    fn reprendre(&self, chemins: Option<&[&str]>) -> Result<Vec<String>, Echec> {
        let chemins: Option<Vec<String>> = chemins.map(|c| c.iter().map(|c| (*c).into()).collect());
        self.code.reprendre_copie(&Reprise {
            cle: A.into(),
            chemins,
            sceau: None,
            resume: "Fait le travail\net le reste".into(),
            message: Some("m1".into()),
            essai: false,
        })
    }

    fn restes(&self) -> Vec<String> {
        let mut noms: Vec<String> = std::fs::read_dir(self.d.path().join("copies"))
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        noms.sort();
        noms
    }
}

#[test]
fn a_copy_has_everything_that_is_worked_on() {
    let b = Banc::new();
    b.poser(".gitignore", "*.log\n");
    b.poser("src/a.rs", "un\n");
    b.poser("x.log", "journal");
    b.poser("node_modules/m.js", "m");
    b.poser("go.sh", "#!");
    std::fs::set_permissions(b.p("go.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir(b.p("vide")).unwrap();
    symlink("src/a.rs", b.p("lien")).unwrap();
    symlink(b.p("src"), b.p("absolu")).unwrap();
    for (f, t) in [
        ("HEAD", "ref"),
        ("index.lock", ""),
        ("objects/ab/c", "o"),
        ("refs/heads/main", "r"),
    ] {
        b.poser(&format!(".git/{f}"), t);
    }
    let p = b.preparer();
    assert_eq!(p.avis, None);
    assert!(!p.id.is_empty());
    assert_eq!(b.lire_copie("src/a.rs").unwrap(), "un\n");
    assert_eq!(b.lire_copie("lien").unwrap(), "un\n");
    assert!(b.c("lien").is_symlink());
    assert!(!b.c("absolu").is_symlink(), "il ramènerait au projet");
    assert!(exe(&b.c("go.sh")) && !exe(&b.c("src/a.rs")));
    assert!(b.c("vide").is_dir());
    assert_eq!(b.lire_copie("x.log"), None);
    assert!(!b.c("node_modules").exists());
    assert_eq!(b.lire_copie(".git/HEAD").unwrap(), "ref");
    assert_eq!(b.lire_copie(".git/objects/ab/c").unwrap(), "o");
    assert_eq!(b.lire_copie(".git/refs/heads/main").unwrap(), "r");
    assert!(!b.c(".git/index.lock").exists());
    assert!(b.changes().is_empty());
    assert_eq!(b.restes(), [A], "rien ne traîne");
    let dit = json!({ "type": "code", "fichiers": [], "versions": false, "git": false, "propositions": false, "copies": true });
    assert_eq!(b.annonces(), [dit]);
    // La même au tour suivant, sans rien annoncer.
    assert_eq!(b.preparer(), p);
    assert!(b.annonces().is_empty());
}

#[test]
fn a_git_file_leads_elsewhere_and_is_not_copied() {
    let b = Banc::new();
    b.poser(".git", "gitdir: ../ailleurs");
    b.preparer();
    assert!(!b.c(".git").exists());
}

#[test]
fn what_the_agent_does_stays_in_its_copy_until_it_is_taken() {
    let b = Banc::new();
    b.poser("a", "1\n2\n3\n");
    b.poser("vieux/b", "b\n");
    b.poser("go.sh", "#!");
    b.preparer();
    b.ecrire_copie("a", "1\ndeux\n3\n");
    b.ecrire_copie("neuf/c", "c\n");
    std::fs::remove_dir_all(b.c("vieux")).unwrap();
    std::fs::set_permissions(b.c("go.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let attendus = [
        "modifie a +1 -1",
        "modifie go.sh +0 -0",
        "cree neuf/c +1 -0",
        "supprime vieux/b +0 -1",
    ];
    assert_eq!(b.changes(), attendus);
    assert_eq!(b.lire("a").unwrap(), "1\n2\n3\n", "le projet n'a pas bougé");
    let paire = b.code.paire_copie(A, "a").unwrap();
    assert_eq!(
        json!(paire),
        json!({ "avant": "1\n2\n3\n", "apres": "1\ndeux\n3\n", "garde": true })
    );
    b.annonces();
    assert_eq!(
        b.reprendre(None).unwrap(),
        ["a", "go.sh", "neuf/c", "vieux/b"]
    );
    assert_eq!(b.lire("a").unwrap(), "1\ndeux\n3\n");
    assert_eq!(b.lire("neuf/c").unwrap(), "c\n");
    assert!(!b.p("vieux").exists(), "le dossier vidé part aussi");
    assert!(exe(&b.p("go.sh")));
    assert!(b.changes().is_empty());
    assert_eq!(b.code.copie(A).unwrap().retard, 0);
    // Une version, signée de l'agent, qui s'annule d'un geste.
    let v = &b.versions()[0];
    assert_eq!(v.auteur, Auteur::agent(A, "Ada"));
    assert_eq!(v.message.as_deref(), Some("m1"));
    assert_eq!(v.titre, "Fait le travail");
    assert_eq!(b.versions().len(), 1);
    assert_eq!(b.annonces().len(), 2, "les fichiers, puis les copies");
    b.code.annuler(v.id, None, "Zoé").unwrap();
    assert_eq!(b.lire("a").unwrap(), "1\n2\n3\n");
    assert_eq!(b.lire("vieux/b").unwrap(), "b\n");
    // Les autres agents n'apprennent que ce que l'humain a fait.
    let r = refus(b.reprendre(None));
    assert_eq!(
        r,
        (400, "Rien à reprendre : la copie n'a rien changé.".into())
    );
}

#[test]
fn taking_an_agents_work_is_not_a_change_by_the_human() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.preparer();
    b.ecrire_copie("a", "b\n");
    b.code.nouveautes("autre");
    b.reprendre(None).unwrap();
    assert!(b.code.nouveautes("autre").is_empty());
}

#[test]
fn some_files_only_can_be_taken() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.poser("b", "b\n");
    b.preparer();
    b.ecrire_copie("a", "A\n");
    b.ecrire_copie("b", "B\n");
    assert_eq!(b.reprendre(Some(&["b"])).unwrap(), ["b"]);
    assert_eq!(b.lire("a").unwrap(), "a\n");
    assert_eq!(b.changes(), ["modifie a +1 -1"]);
    let r = refus(b.reprendre(Some(&["a", "b"])));
    assert_eq!(r, (404, "La copie n'a pas changé « b ».".into()));
}

#[test]
fn an_unchanged_copy_follows_the_project() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.poser("b", "b\n");
    let id = b.preparer().id;
    b.poser("a", "A\n");
    b.poser("c/d", "d\n");
    std::fs::remove_file(b.p("b")).unwrap();
    assert_eq!(b.code.copie(A).unwrap().retard, 3);
    let p = b.preparer();
    assert_eq!(p.id, id);
    assert_eq!(
        p.avis.unwrap(),
        "[Binome] Ta copie est à jour avec le projet.\nRepris du projet, relis-les avant d'y toucher : a, b, c/d."
    );
    assert_eq!(b.lire_copie("a").unwrap(), "A\n");
    assert_eq!(b.lire_copie("c/d").unwrap(), "d\n");
    assert!(!b.c("b").exists());
    assert_eq!(b.code.copie(A).unwrap().retard, 0);
    assert!(b.changes().is_empty());
    // Avec du travail dedans, elle ne bouge pas toute seule.
    b.ecrire_copie("a", "moi\n");
    b.poser("c/d", "D\n");
    assert_eq!(b.preparer().avis, None);
    assert_eq!(b.lire_copie("c/d").unwrap(), "d\n");
}

#[test]
fn the_agent_learns_once_what_the_human_did_with_its_copy() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.preparer();
    b.code.prevenir_copie(A, "Un.".into()).unwrap();
    b.code.prevenir_copie(A, "Deux.".into()).unwrap();
    assert_eq!(b.preparer().avis.unwrap(), "[Binome] Un.\nDeux.");
    assert_eq!(b.preparer().avis, None);
    assert_eq!(refus(b.code.prevenir_copie("x", "x".into())).0, 404);
}

#[test]
fn an_update_keeps_the_work_of_the_agent() {
    let b = Banc::new();
    let depart = "1\n2\n3\n4\n5\n";
    for f in ["fusion", "heurt", "efface", "pareil", "repris"] {
        b.poser(f, depart);
    }
    b.poser("image", "\0a");
    b.preparer();
    b.ecrire_copie("fusion", "un\n2\n3\n4\n5\n");
    b.poser("fusion", "1\n2\n3\n4\ncinq\n");
    b.ecrire_copie("heurt", "moi\n2\n3\n4\n5\n");
    b.poser("heurt", "lui\n2\n3\n4\n5\n");
    std::fs::remove_file(b.c("efface")).unwrap();
    b.poser("efface", "autre\n");
    b.ecrire_copie("pareil", "x\n");
    b.poser("pareil", "x\n");
    b.poser("repris", "y\n");
    b.ecrire_copie("image", "\0b");
    b.poser("image", "\0c");
    let fait = b.code.mettre_a_jour_copie(A).unwrap();
    assert_eq!(fait.repris, ["fusion", "repris"]);
    assert_eq!(fait.conflits, ["heurt"]);
    assert_eq!(fait.gardes, ["efface", "image"]);
    let dit = fait.texte();
    assert!(dit.contains("Repris du projet, relis-les avant d'y toucher : fusion, repris."));
    assert!(dit.contains("règle toi-même les conflits marqués dans ces fichiers : heurt."));
    assert!(dit.contains("ta version est gardée et remplacera celle du projet : efface, image."));
    assert_eq!(b.lire_copie("fusion").unwrap(), "un\n2\n3\n4\ncinq\n");
    let heurt = b.lire_copie("heurt").unwrap();
    assert!(heurt.starts_with("<<<<<<< ta copie\nmoi\n=======\nlui\n>>>>>>> le projet\n2\n"));
    assert_eq!(b.lire_copie("image").unwrap(), "\0b");
    assert!(!b.c("efface").exists());
    assert_eq!(
        b.changes(),
        [
            "supprime efface +0 -1",
            "modifie fusion +1 -1",
            "modifie heurt +4 -0",
            "modifie image +0 -0",
        ]
    );
    let rien = b.code.mettre_a_jour_copie(A).unwrap();
    assert_eq!(rien.texte(), "Ta copie est déjà à jour avec le projet.");
    // Tant que des marques restent, rien ne revient.
    let r = refus(b.reprendre(None));
    let attendu = "Des conflits restent à régler dans la copie : heurt.";
    assert_eq!(r, (409, attendu.into()));
    assert_eq!(b.lire("fusion").unwrap(), "1\n2\n3\n4\ncinq\n");
    b.ecrire_copie("heurt", "nous\n2\n3\n4\n5\n");
    b.reprendre(None).unwrap();
    assert_eq!(b.lire("fusion").unwrap(), "un\n2\n3\n4\ncinq\n");
    assert_eq!(b.lire("image").unwrap(), "\0b");
    assert!(!b.p("efface").exists());
}

#[test]
fn taking_merges_or_changes_nothing() {
    let b = Banc::new();
    b.poser("a", "1\n2\n3\n4\n5\n");
    b.poser("b", "b\n");
    b.poser("c", "c\n");
    b.preparer();
    b.ecrire_copie("a", "un\n2\n3\n4\n5\n");
    b.ecrire_copie("b", "moi\n");
    b.ecrire_copie("c", "pareil\n");
    b.poser("a", "1\n2\n3\n4\ncinq\n");
    b.poser("b", "lui\n");
    b.poser("c", "pareil\n");
    let r = refus(b.reprendre(None));
    assert_eq!(r, (409, "Le projet a changé au même endroit depuis : b. Mets d'abord la copie à jour, puis règle les conflits.".into()));
    assert_eq!(
        b.lire("a").unwrap(),
        "1\n2\n3\n4\ncinq\n",
        "rien n'est écrit"
    );
    assert_eq!(b.reprendre(Some(&["a", "c"])).unwrap(), ["a", "c"]);
    assert_eq!(b.lire("a").unwrap(), "un\n2\n3\n4\ncinq\n");
    assert_eq!(b.lire_copie("a"), b.lire("a"), "la copie suit la fusion");
    assert_eq!(b.changes(), ["modifie b +1 -1"]);
    // Ce que l'agent supprime mais que le projet a changé est un conflit.
    b.poser("a", "autre\n");
    std::fs::remove_file(b.c("a")).unwrap();
    assert_eq!(refus(b.reprendre(Some(&["a"]))).0, 409);
    assert_eq!(b.lire("a").unwrap(), "autre\n");
}

#[test]
fn a_merged_file_becomes_executable_if_either_side_made_it_so() {
    let b = Banc::new();
    let rendre = |p: PathBuf| {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    b.poser("a", "1\n2\n3\n4\n5\n");
    b.poser("b", "1\n2\n3\n4\n5\n");
    b.preparer();
    for f in ["a", "b"] {
        b.poser(f, "1\n2\n3\n4\ncinq\n");
        b.ecrire_copie(f, "un\n2\n3\n4\n5\n");
    }
    rendre(b.c("a"));
    rendre(b.p("b"));
    b.reprendre(Some(&["a"])).unwrap();
    assert_eq!(b.lire("a").unwrap(), "un\n2\n3\n4\ncinq\n");
    assert!(exe(&b.p("a")));
    b.code.mettre_a_jour_copie(A).unwrap();
    assert_eq!(b.lire_copie("b"), b.lire_copie("a"));
    assert!(exe(&b.c("b")));
    b.reprendre(None).unwrap();
    assert!(
        exe(&b.p("b")),
        "ce que le projet a rendu exécutable le reste"
    );
}

#[test]
fn a_folder_and_a_file_can_trade_places() {
    let b = Banc::new();
    b.poser("x/y/z", "z\n");
    b.poser("f", "f\n");
    b.preparer();
    std::fs::remove_dir_all(b.c("x")).unwrap();
    b.ecrire_copie("x", "fichier\n");
    std::fs::remove_file(b.c("f")).unwrap();
    b.ecrire_copie("f/g", "g\n");
    b.reprendre(None).unwrap();
    assert_eq!(b.lire("x").unwrap(), "fichier\n");
    assert_eq!(b.lire("f/g").unwrap(), "g\n");
    // Mais pas s'il fallait effacer ce que l'agent n'a pas vu.
    std::fs::remove_file(b.c("x")).unwrap();
    b.ecrire_copie("x/a/b", "b\n");
    b.poser("neuf/z", "z\n");
    b.ecrire_copie("neuf", "n\n");
    let texte = refus(b.reprendre(None)).1;
    assert!(texte.contains("depuis : neuf. Mets"), "{texte}");
    assert_eq!(b.lire("x").unwrap(), "fichier\n");
    let fait = b.code.mettre_a_jour_copie(A).unwrap();
    assert_eq!(fait.gardes, ["neuf/z"]);
    b.reprendre(None).unwrap();
    assert_eq!(b.lire("neuf").unwrap(), "n\n");
    std::fs::remove_dir_all(b.p("x")).unwrap();
    b.poser("x", "fichier\n");
    // Et dans l'autre sens, du projet vers la copie.
    b.preparer();
    std::fs::remove_file(b.p("x")).unwrap();
    b.poser("x/a", "a\n");
    std::fs::remove_dir_all(b.p("f")).unwrap();
    b.poser("f", "f2\n");
    assert!(b.preparer().avis.is_some());
    assert_eq!(b.lire_copie("x/a").unwrap(), "a\n");
    assert_eq!(b.lire_copie("f").unwrap(), "f2\n");
}

#[test]
fn only_what_was_seen_is_taken() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.preparer();
    b.ecrire_copie("a", "b\n");
    b.ecrire_copie("n", "n\n");
    let vu = b.code.copie(A).unwrap().sceau;
    assert_eq!(b.code.copie(A).unwrap().sceau, vu);
    let reprendre = |sceau: &str, essai: bool| {
        b.code.reprendre_copie(&Reprise {
            cle: A.into(),
            chemins: None,
            sceau: Some(sceau.into()),
            resume: "x".into(),
            message: None,
            essai,
        })
    };
    std::fs::remove_file(b.c("a")).unwrap();
    let r = refus(reprendre(&vu, false));
    let attendu = "La copie a changé entre-temps : regarde à nouveau avant d'accepter.";
    assert_eq!(r, (409, attendu.into()));
    assert_eq!(b.lire("a").unwrap(), "a\n");
    let vu = b.code.copie(A).unwrap().sceau;
    // Un essai dit ce qui passerait, sans rien changer.
    b.annonces();
    assert_eq!(reprendre(&vu, true).unwrap(), ["a", "n"]);
    assert_eq!(b.lire("a").unwrap(), "a\n");
    assert!(b.annonces().is_empty() && b.versions().is_empty());
    reprendre(&vu, false).unwrap();
    assert!(!b.p("a").exists());
}

#[test]
fn nothing_leaves_the_project_through_a_copy() {
    let b = Banc::new();
    b.poser("d/a", "a\n");
    b.poser("e", "e\n");
    b.preparer();
    // L'agent remplace un fichier par un lien vers dehors.
    std::fs::write(b.d.path().join("dehors/secret"), "secret").unwrap();
    std::fs::remove_file(b.c("e")).unwrap();
    symlink(b.d.path().join("dehors/secret"), b.c("e")).unwrap();
    let paire = b.code.paire_copie(A, "e").unwrap();
    assert_eq!(
        json!(paire),
        json!({ "avant": "e\n", "apres": null, "garde": false })
    );
    let (statut, texte) = refus(b.reprendre(None));
    assert_eq!(statut, 400);
    assert!(texte.starts_with("« e » n'est plus un fichier dans la copie"));
    std::fs::remove_file(b.c("e")).unwrap();
    b.ecrire_copie("e", "e\n");
    // Un dossier du projet devenu un lien ne s'écrit pas à travers.
    b.ecrire_copie("d/a", "b\n");
    std::fs::remove_dir_all(b.p("d")).unwrap();
    std::fs::create_dir(b.p("vrai")).unwrap();
    symlink("vrai", b.p("d")).unwrap();
    assert_eq!(refus(b.reprendre(None)).0, 409);
    assert!(!b.p("vrai/a").exists());
    for (chemin, statut) in [
        ("../x", 400),
        (".git/config", 403),
        ("/dossiers/Docs/x", 400),
    ] {
        let r = refus(b.code.paire_copie(A, chemin));
        assert_eq!(r.0, statut, "{chemin}");
    }
    for cle in ["", "..", "a/b", ".en-cours-1", "absent"] {
        assert_eq!(refus(b.code.copie(cle)).0, 404, "{cle}");
        assert_eq!(refus(b.code.effacer_copie(cle)).0, 404, "{cle}");
        assert_eq!(refus(b.code.paire_copie(cle, "e")).0, 404, "{cle}");
        assert_eq!(refus(b.code.mettre_a_jour_copie(cle)).0, 404, "{cle}");
    }
}

#[test]
fn a_big_file_travels_too() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.preparer();
    let gros = std::fs::File::create(b.c("gros")).unwrap();
    gros.set_len(MAX_OBJET + 1).unwrap();
    assert_eq!(b.changes(), ["cree gros +0 -0"]);
    assert!(!b.code.copie(A).unwrap().fichiers[0].garde);
    b.reprendre(None).unwrap();
    assert_eq!(b.p("gros").metadata().unwrap().len(), MAX_OBJET + 1);
    assert_eq!(b.dites(), ["Ada : Fait le travail [cree gros +0 -0]"]);
    gros.set_len(MAX_OBJET + 2).unwrap();
    b.reprendre(None).unwrap();
    assert_eq!(b.dites()[0], "Ada : Fait le travail [modifie gros +0 -0]");
}

#[test]
fn a_read_only_project_takes_nothing_but_shows_its_copies() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.preparer();
    b.ecrire_copie("a", "b\n");
    b.regler(|e| e.refus = Some("archivé".into()));
    assert_eq!(refus(b.reprendre(None)), (403, "archivé".into()));
    assert_eq!(b.changes(), ["modifie a +1 -1"]);
}

#[test]
fn copies_are_listed_renamed_and_erased() {
    let b = Banc::new();
    b.poser("a", "a\n");
    assert!(b.code.copies().unwrap().is_empty());
    let premier = b.preparer().id;
    b.code.preparer_copie("b2", "Zoé").unwrap();
    b.code.preparer_copie("c3", "Bob").unwrap();
    b.code.preparer_copie(A, "Yan").unwrap();
    let noms = || -> Vec<(String, String)> {
        let c = b.code.copies().unwrap();
        c.into_iter().map(|c| (c.id, c.nom)).collect()
    };
    let attendu = [("c3", "Bob"), (A, "Yan"), ("b2", "Zoé")].map(|(i, n)| (i.into(), n.into()));
    assert_eq!(noms(), attendu);
    let vue = json!(b.code.copie(A).unwrap());
    assert_eq!(vue["retard"], 0);
    assert!(vue.get("probleme").is_none());
    assert!(vue["quand"].as_str().unwrap().starts_with("20"));
    b.annonces();
    b.code.effacer_copie("c3").unwrap();
    b.code.effacer_copie(A).unwrap();
    assert_eq!(b.annonces().len(), 2);
    assert_eq!(b.restes(), ["b2"]);
    // Refaite, elle a un autre id : la session de l'agent repart.
    assert_ne!(b.preparer().id, premier);
    // Une fiche illisible ne fait pas perdre le travail.
    std::fs::write(b.c("../copie.json"), "{").unwrap();
    assert_eq!(b.code.copie(A).unwrap().nom, A);
    // Une copie vidée à la main se refait.
    std::fs::remove_dir_all(b.c("")).unwrap();
    b.preparer();
    assert_eq!(b.lire_copie("a").unwrap(), "a\n");
}

#[test]
fn only_an_untouched_copy_nobody_uses_is_erased() {
    let b = Banc::new();
    b.poser("a", "a\n");
    for cle in [A, "libre", "utile"] {
        b.code.preparer_copie(cle, cle).unwrap();
    }
    b.ecrire_copie("a", "travail\n");
    std::fs::create_dir(b.d.path().join("copies/.en-cours-x")).unwrap();
    b.annonces();
    b.code.trier_copies(|c| c == "utile");
    assert_eq!(b.restes(), [A, "utile"]);
    assert_eq!(b.annonces().len(), 1);
}

#[test]
fn an_incomplete_copy_is_never_made() {
    let b = Banc::new();
    let fond = vec!["d"; 70].join("/");
    b.poser(&format!("{fond}/f"), "x");
    let (statut, texte) = refus(b.code.preparer_copie(A, "Ada"));
    assert_eq!(statut, 400);
    assert!(texte.starts_with("Le projet a trop de fichiers"));
    assert!(b.restes().is_empty());
}

#[test]
fn a_copy_that_cannot_be_read_says_why() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.preparer();
    b.ecrire_copie(&format!("{}/f", vec!["d"; 70].join("/")), "x");
    let c = b.code.copie(A).unwrap();
    assert!(c.probleme.unwrap().starts_with("Le projet a trop"));
    assert!(c.fichiers.is_empty());
}

#[test]
fn a_closed_project_makes_no_copy() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.preparer();
    b.code.fermer();
    let ferme = (403, "Le projet est fermé.".to_string());
    assert_eq!(refus(b.code.preparer_copie("b2", "Bob")), ferme);
    assert_eq!(refus(b.code.effacer_copie(A)), ferme);
    assert_eq!(refus(b.code.ecarts(&b.p(""), &b.c(""))), ferme);
    b.code.trier_copies(|_| false);
    assert_eq!(b.restes(), [A]);
}

#[test]
fn a_long_list_of_files_is_cut() {
    let liste = |n: usize| -> Vec<String> { (1..=n).map(|i| i.to_string()).collect() };
    assert_eq!(noms(&liste(2)), "1, 2");
    assert_eq!(noms(&liste(10)), "1, 2, 3, 4, 5, 6, 7, 8, 9, 10");
    assert_eq!(
        noms(&liste(12)),
        "1, 2, 3, 4, 5, 6, 7, 8, 9, 10… et 2 de plus"
    );
}

#[test]
fn a_copy_never_leaves_its_folder() {
    let b = Banc::new();
    for cle in ["", "..", "a/b", "../a", "a b"] {
        assert!(b.code.place(cle).is_err(), "{cle:?}");
    }
    assert!(b.code.place("a_1-B").is_ok());
}

#[test]
fn a_file_is_not_put_under_a_file_of_the_human() {
    let b = Banc::new();
    b.preparer();
    b.ecrire_copie("a", "a\n");
    b.ecrire_copie("neuf/b", "b\n");
    b.poser("neuf", "à moi\n");
    let (statut, texte) = refus(b.reprendre(None));
    assert_eq!(statut, 409, "{texte}");
    assert!(texte.contains("depuis : neuf/b. Mets"), "{texte}");
    assert_eq!(b.lire("neuf").unwrap(), "à moi\n");
    assert_eq!(b.lire("a"), None, "rien n'est écrit");
}
