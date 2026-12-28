//! Sauvegardes : copie complète, liens vers la précédente, vérification,
//! rotation et surtout restauration. Voir `docs/sauvegardes.md`.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use binome_core::schema::ROOT_CANVAS;
use binome_core::{Actor, ops};
use binome_store::sauvegardes::{Depot, Options, Raison, Sauvegarde};
use binome_store::{Store, StoreError};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

const T0: OffsetDateTime = datetime!(2026-12-22 06:30:05 UTC);

struct Banc {
    _dir: tempfile::TempDir,
    projets: PathBuf,
    store: Store,
    depot: Depot,
    id: String,
}

impl Banc {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let projets = dir.path().join("projets");
        let store = Store::open(&projets).unwrap();
        let id = store.create_project("Pont").unwrap().id;
        Self {
            store,
            depot: Depot::new(dir.path().join("sauvegardes")),
            projets,
            id,
            _dir: dir,
        }
    }

    fn projet(&self, f: &str) -> PathBuf {
        self.projets.join(&self.id).join(f)
    }

    fn ecrire(&self, f: &str, texte: &str) {
        let p = self.projet(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, texte).unwrap();
    }

    fn note(&self, texte: &str) {
        let doc = self.store.load_doc(&self.id).unwrap();
        ops::create_note(&doc, ROOT_CANVAS, 0.0, 0.0, texte).unwrap();
        doc.commit();
        self.store.save_snapshot(&self.id, &doc).unwrap();
    }

    fn contenu(&self) -> String {
        let doc = self.store.load_doc(&self.id).unwrap();
        serde_json::to_string(&doc.get_deep_value()).unwrap()
    }

    fn faire(&self, raison: Raison, heures: i64) -> Option<Sauvegarde> {
        self.store
            .sauvegarder(
                &self.depot,
                &self.id,
                raison,
                &Options::default(),
                T0 + Duration::hours(heures),
            )
            .unwrap()
    }

    fn sauve(&self, s: &Sauvegarde, f: &str) -> PathBuf {
        self.depot.dossier().join(&self.id).join(&s.nom).join(f)
    }
}

#[test]
fn a_backup_restores_the_whole_project() {
    let b = Banc::new();
    b.note("Première idée");
    b.ecrire("espace-agents/src/main.rs", "fn main() {}");
    std::os::unix::fs::symlink("src/main.rs", b.projet("espace-agents/lien")).unwrap();
    std::os::unix::fs::symlink("/etc", b.projet("espace-agents/dehors")).unwrap();
    b.store
        .journal(&b.id)
        .unwrap()
        .append(&Actor::system(), "une étape", b"u")
        .unwrap();
    b.store
        .update_project(&b.id, |p| p.accent = Some("#112233".into()))
        .unwrap();
    let s = b.faire(Raison::Manuelle, 0).unwrap();
    assert_eq!(s.nom, "2026-12-22T06-30-05Z-manuelle");
    assert_eq!((s.projet.as_str(), s.raison), ("Pont", Raison::Manuelle));
    assert_eq!(s.at, "2026-12-22T06:30:05Z");
    assert!(s.illisibles.is_empty());
    assert_eq!(b.depot.lister(&b.id), std::slice::from_ref(&s));

    // Tout change, puis tout est perdu.
    b.note("Une erreur");
    b.ecrire("espace-agents/src/main.rs", "cassé");
    b.ecrire("espace-agents/en-trop.txt", "x");
    let restaure = b.store.restaurer(&b.depot, &b.id, &s.nom).unwrap();
    assert_eq!(restaure.accent.as_deref(), Some("#112233"));
    let contenu = b.contenu();
    assert!(contenu.contains("Première idée") && !contenu.contains("Une erreur"));
    let lu = |f: &str| fs::read_to_string(b.projet(f)).unwrap();
    assert_eq!(lu("espace-agents/src/main.rs"), "fn main() {}");
    assert_eq!(lu("espace-agents/lien"), "fn main() {}");
    assert_eq!(
        fs::read_link(b.projet("espace-agents/dehors")).unwrap(),
        PathBuf::from("/etc"),
        "un lien est copié, pas ce qu'il désigne"
    );
    assert!(!b.projet("espace-agents/en-trop.txt").exists());
    assert!(!b.projet("sauvegarde.json").exists());
    let journal = b.store.journal(&b.id).unwrap().recent(10).unwrap();
    assert_eq!(journal[0].summary, "une étape");
    // Le projet restauré est indépendant : l'écrire ne touche pas la sauvegarde.
    b.ecrire("espace-agents/src/main.rs", "autre");
    assert_eq!(
        fs::read_to_string(b.sauve(&s, "espace-agents/src/main.rs")).unwrap(),
        "fn main() {}"
    );

    // Le projet remplacé attend dans la corbeille, avec sa date.
    let corbeille: Vec<_> = fs::read_dir(b.projets.join(".corbeille"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(corbeille.len(), 1);
    assert!(corbeille[0].join("espace-agents/en-trop.txt").exists());
    assert!(corbeille[0].join("supprime-le.txt").exists());
    assert_eq!(b.store.list_projects().unwrap().len(), 1);
    assert_eq!(b.store.purge_trash(Duration::ZERO, |_| Ok(())).unwrap(), 1);
}

#[test]
fn the_images_of_the_messages_are_always_backed_up() {
    use binome_core::images::Sorte;
    let b = Banc::new();
    let sans = b.faire(Raison::Automatique, 0).unwrap();
    let image = b
        .store
        .ajouter_image(&b.id, "écran.png", Sorte::Png, b"octets")
        .unwrap();
    // Même quand les fichiers du projet sont laissés de côté.
    let s = b
        .store
        .sauvegarder(
            &b.depot,
            &b.id,
            Raison::Automatique,
            &Options {
                fichiers: false,
                ..Options::default()
            },
            T0 + Duration::hours(1),
        )
        .unwrap()
        .expect("une image de plus est un changement");
    assert_eq!(s.fichiers, sans.fichiers + 1);
    let copie = b.sauve(&s, "images").join(&image.id);
    assert_eq!(fs::read(copie).unwrap(), b"octets");
    fs::remove_dir_all(b.projet("images")).unwrap();
    b.store.restaurer(&b.depot, &b.id, &s.nom).unwrap();
    assert_eq!(
        b.store.lire_image(&b.id, &image.id).unwrap().0,
        b"octets".to_vec()
    );
}

#[test]
fn a_deleted_project_comes_back() {
    let b = Banc::new();
    b.note("À garder");
    let s = b.faire(Raison::Automatique, 0).unwrap();
    assert_eq!(s.nom, "2026-12-22T06-30-05Z-automatique");
    fs::remove_dir_all(b.projet("")).unwrap();
    assert_eq!(b.depot.projets(), std::slice::from_ref(&b.id));
    b.store.restaurer(&b.depot, &b.id, &s.nom).unwrap();
    assert!(b.contenu().contains("À garder"));
}

#[test]
fn unchanged_files_are_links_to_the_previous_backup() {
    let b = Banc::new();
    b.ecrire("espace-agents/gros.bin", "inchangé");
    b.ecrire("espace-agents/petit.txt", "un");
    let un = b.faire(Raison::Automatique, 0).unwrap();
    assert!(
        b.faire(Raison::Automatique, 24).is_none(),
        "rien de nouveau"
    );
    assert_eq!(b.depot.lister(&b.id).len(), 1);

    b.ecrire("espace-agents/petit.txt", "deux!");
    let deux = b.faire(Raison::Automatique, 48).unwrap();
    let ino = |s: &Sauvegarde, f: &str| fs::metadata(b.sauve(s, f)).unwrap().ino();
    for f in [
        "espace-agents/gros.bin",
        "projet.loro",
        "journal.sqlite",
        "project.json",
    ] {
        assert_eq!(ino(&un, f), ino(&deux, f), "{f}");
    }
    assert_ne!(
        ino(&un, "espace-agents/petit.txt"),
        ino(&deux, "espace-agents/petit.txt")
    );
    assert_ne!(
        fs::metadata(b.projet("espace-agents/gros.bin"))
            .unwrap()
            .ino(),
        ino(&un, "espace-agents/gros.bin"),
        "jamais lié au projet lui-même"
    );
    // Seul le nouveau est compté.
    assert_eq!((deux.fichiers, deux.octets), (5, 5));
    assert_eq!(un.fichiers, 5);
    // Même taille, autre contenu : la date tranche.
    b.ecrire("espace-agents/petit.txt", "trois");
    let trois = b.faire(Raison::Automatique, 72).unwrap();
    assert_eq!(
        fs::read_to_string(b.sauve(&trois, "espace-agents/petit.txt")).unwrap(),
        "trois"
    );
    // Supprimé seulement : une nouvelle sauvegarde aussi.
    fs::remove_file(b.projet("espace-agents/petit.txt")).unwrap();
    assert_eq!(b.faire(Raison::Automatique, 96).unwrap().fichiers, 4);
    // À la demande : toujours.
    assert!(b.faire(Raison::Manuelle, 97).is_some());
    // Effacer la première ne casse pas les suivantes.
    b.depot.supprimer(&b.id, &un.nom).unwrap();
    assert_eq!(
        fs::read_to_string(b.sauve(&deux, "espace-agents/gros.bin")).unwrap(),
        "inchangé"
    );
}

#[test]
fn excluded_names_and_the_files_are_optional() {
    let b = Banc::new();
    b.ecrire("espace-agents/web/node_modules/x/index.js", "x");
    b.ecrire("espace-agents/web/app.ts", "x");
    let s = b.faire(Raison::Manuelle, 0).unwrap();
    assert!(b.sauve(&s, "espace-agents/web/app.ts").exists());
    assert!(!b.sauve(&s, "espace-agents/web/node_modules").exists());
    let options = Options {
        fichiers: false,
        ..Options::default()
    };
    let s = b
        .store
        .sauvegarder(
            &b.depot,
            &b.id,
            Raison::Manuelle,
            &options,
            T0 + Duration::HOUR,
        )
        .unwrap()
        .unwrap();
    assert!(!b.sauve(&s, "espace-agents").exists());
    assert!(!s.avec_fichiers);
    // Restaurer sans les fichiers garde ceux du projet.
    b.store.restaurer(&b.depot, &b.id, &s.nom).unwrap();
    assert!(b.projet("espace-agents/web/app.ts").exists());
}

#[test]
fn a_broken_backup_is_refused_and_leaves_the_project_alone() {
    let b = Banc::new();
    let s = b.faire(Raison::Manuelle, 0).unwrap();
    b.note("Après");
    for f in ["projet.loro", "journal.sqlite", "project.json"] {
        let chemin = b.sauve(&s, f);
        let bon = fs::read(&chemin).unwrap();
        fs::write(&chemin, "abîmé").unwrap();
        let e = b.store.restaurer(&b.depot, &b.id, &s.nom).unwrap_err();
        assert!(
            e.to_string().starts_with("la sauvegarde est abîmée"),
            "{f} : {e}"
        );
        assert!(b.contenu().contains("Après"));
        fs::write(&chemin, bon).unwrap();
    }
    b.store.restaurer(&b.depot, &b.id, &s.nom).unwrap();
    let restes: Vec<_> = fs::read_dir(&b.projets)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| *n != b.id && n != ".corbeille")
        .collect();
    assert!(restes.is_empty(), "{restes:?}");
}

#[test]
fn a_damaged_project_does_not_make_a_backup() {
    let b = Banc::new();
    fs::write(b.projet("projet.loro"), "abîmé").unwrap();
    let e = b
        .store
        .sauvegarder(
            &b.depot,
            &b.id,
            Raison::Automatique,
            &Options::default(),
            T0,
        )
        .unwrap_err();
    assert!(e.to_string().starts_with("la sauvegarde est abîmée"), "{e}");
    assert!(b.depot.lister(&b.id).is_empty());
    // Rien d'à moitié fait ne traîne.
    assert_eq!(
        fs::read_dir(b.depot.dossier().join(&b.id)).unwrap().count(),
        0
    );
}

#[test]
fn only_real_names_are_accepted() {
    let b = Banc::new();
    let s = b.faire(Raison::Manuelle, 0).unwrap();
    for nom in [
        "",
        "..",
        "../x",
        "2026",
        "/etc",
        "2026-12-22T06-30-05Z-autre",
        ".en-cours",
    ] {
        assert!(
            matches!(
                b.store.restaurer(&b.depot, &b.id, nom),
                Err(StoreError::NotFound(_))
            ),
            "{nom}"
        );
        assert!(matches!(
            b.depot.supprimer(&b.id, nom),
            Err(StoreError::NotFound(_))
        ));
    }
    assert!(b.depot.supprimer("..", &s.nom).is_err());
    assert!(b.depot.lister("..").is_empty());
    b.depot.supprimer(&b.id, &s.nom).unwrap();
    assert!(b.depot.lister(&b.id).is_empty());
    assert!(b.depot.projets().is_empty(), "plus rien à restaurer");
}

#[test]
fn rotation_keeps_days_then_weeks() {
    let b = Banc::new();
    let mut n = 0;
    let mut faire = |raison, heures| {
        n += 1;
        b.ecrire("espace-agents/n", &"x".repeat(n));
        b.faire(raison, heures).unwrap().nom
    };
    let conversion = faire(Raison::Conversion, -24 * 400);
    // T0 est un mardi ; une sauvegarde par jour pendant 30 jours.
    let jours: Vec<String> = (0..30)
        .rev()
        .map(|j| faire(Raison::Automatique, -24 * j))
        .collect();
    // Deux le dernier jour : à moins de 24 h de la dernière, les deux restent.
    let tot = faire(Raison::Automatique, -3);
    let retirees = b.depot.tourner(&b.id, 3, 3).unwrap();
    let restent: Vec<String> = b.depot.lister(&b.id).into_iter().map(|s| s.nom).collect();
    // La plus récente d'abord : 3 jours, puis la dernière de chaque semaine
    // (celle-ci, puis les dimanches 20 et 13), et la conversion, jamais retirée.
    let attendu = [
        &jours[29],
        &tot,
        &jours[28],
        &jours[27],
        &jours[20],
        &conversion,
    ];
    assert_eq!(restent.iter().collect::<Vec<_>>(), attendu);
    assert_eq!(retirees, 31 - 5);
    // Rien à garder : la dernière reste toujours.
    b.depot.tourner(&b.id, 0, 0).unwrap();
    let restent: Vec<String> = b.depot.lister(&b.id).into_iter().map(|s| s.nom).collect();
    assert_eq!(restent, [jours[29].clone(), tot, conversion]);
}

#[test]
fn two_backups_in_the_same_second_keep_their_order() {
    let b = Banc::new();
    let noms: Vec<String> = (0..3)
        .map(|_| b.faire(Raison::Manuelle, 0).unwrap().nom)
        .collect();
    assert_eq!(
        noms,
        [5, 6, 7].map(|s| format!("2026-12-22T06-30-0{s}Z-manuelle"))
    );
}

#[test]
fn the_folder_name_wins_over_the_one_in_the_card() {
    let b = Banc::new();
    let s = b.faire(Raison::Manuelle, 0).unwrap();
    let fiche = b.sauve(&s, "sauvegarde.json");
    let brut = fs::read_to_string(&fiche).unwrap();
    fs::write(&fiche, brut.replace(&s.nom, "../../ailleurs")).unwrap();
    assert_eq!(b.depot.lister(&b.id)[0].nom, s.nom);
}

#[test]
fn an_abandoned_restore_leaves_nothing_behind() {
    let b = Banc::new();
    let s = b.faire(Raison::Manuelle, 0).unwrap();
    let liste = || fs::read_dir(&b.projets).unwrap().count();
    let avant = liste();
    let pret = b
        .store
        .preparer_restauration(&b.depot, &b.id, &s.nom)
        .unwrap();
    assert_eq!(liste(), avant + 1);
    drop(pret);
    assert_eq!(liste(), avant);
}

#[test]
fn the_versions_and_the_copies_are_not_backed_up_but_survive_a_restore() {
    let b = Banc::new();
    b.ecrire("versions/versions.sqlite", "l'historique");
    b.ecrire("conversions/a-docx.pdf", "se refait");
    b.ecrire("apercus/versions.json", "[]");
    b.ecrire("copies/a1/travail/a.txt", "en cours");
    b.ecrire("espace-agents/a.txt", "un");
    let s = b.faire(Raison::Manuelle, 0).unwrap();
    for hors in ["versions", "copies", "apercus", "conversions"] {
        assert!(!b.sauve(&s, hors).exists(), "{hors}");
    }
    b.ecrire("espace-agents/a.txt", "deux");
    b.store.restaurer(&b.depot, &b.id, &s.nom).unwrap();
    assert_eq!(
        fs::read_to_string(b.projet("espace-agents/a.txt")).unwrap(),
        "un"
    );
    // La restauration sera une version : elle s'annule.
    assert_eq!(
        fs::read_to_string(b.projet("versions/versions.sqlite")).unwrap(),
        "l'historique"
    );
    assert_eq!(
        fs::read_to_string(b.projet("apercus/versions.json")).unwrap(),
        "[]"
    );
    // Le travail d'un agent, pas encore repris, ne se perd pas.
    assert_eq!(
        fs::read_to_string(b.projet("copies/a1/travail/a.txt")).unwrap(),
        "en cours"
    );
}

#[test]
fn only_automatic_backups_before_the_last_one_are_old() {
    let b = Banc::new();
    assert_eq!(b.depot.anciennes(&b.id), []);
    let mut faites = Vec::new();
    for (i, raison) in [
        Raison::Automatique,
        Raison::Manuelle,
        Raison::Automatique,
        Raison::Automatique,
        Raison::AvantRestauration,
    ]
    .into_iter()
    .enumerate()
    {
        b.note(&format!("note {i}"));
        faites.push(b.faire(raison, i as i64).unwrap().nom);
    }
    let vieilles = b.depot.anciennes(&b.id);
    let noms: Vec<_> = vieilles.iter().map(|s| &s.nom).collect();
    assert_eq!(noms, [&faites[2], &faites[0]]);
    let dossiers = b.depot.dossiers(&b.id, &vieilles);
    assert!(dossiers[0].ends_with(&faites[2]) && dossiers.iter().all(|d| d.is_dir()));
    // Un nom qui remonte n'est pas un projet.
    assert_eq!(b.depot.anciennes(".."), []);
}

#[test]
fn the_imported_conversations_are_backed_up_once() {
    use binome_core::historique::{Conversation, Message, Service};
    let b = Banc::new();
    b.faire(Raison::Automatique, 0).unwrap();
    let c = Conversation {
        service: Service::Claude,
        origine: "o".into(),
        titre: "Une idée".into(),
        cree: "2025-01-01T00:00:00Z".into(),
        modifie: "2025-01-01T00:00:00Z".into(),
        messages: vec![Message {
            humain: true,
            quand: None,
            texte: "Bonjour".into(),
            pieces: vec![],
        }],
    };
    let mut h = b.store.historique_a_remplir(&b.id).unwrap();
    let mut i = h.importer().unwrap();
    i.ranger(&c).unwrap();
    i.finir("2026-12-22T00:00:00Z").unwrap();
    let s = b.faire(Raison::Automatique, 24).expect("du nouveau");
    assert!(b.faire(Raison::Automatique, 48).is_none(), "plus rien");
    h.effacer(Service::Claude).unwrap();
    drop(h);
    b.store.restaurer(&b.depot, &b.id, &s.nom).unwrap();
    let h = b.store.historique(&b.id).unwrap().unwrap();
    assert_eq!(h.liste(None, 0, 10).unwrap()[0].titre, "Une idée");
}
