//! Git pour de vrai, dans des dépôts temporaires, sur le PC et par un faux
//! moteur de conteneurs. Aucun test ne touche au réseau : on pousse dans un
//! dépôt nu local, avec une règle d'adresse de test.

use crate::chat::inst;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::process::Command as Processus;

use axum::extract::ws::Message;
use binome_agents::{Agents, Search};
use binome_store::settings::{ContainerPref, ProjectAgent};
use serde_json::{Value, json};

use super::*;
use crate::AppState;

/// Un faux Podman : il note ses arguments, dit `OU=conteneur` à ce qu'il lance
/// (un script hostile dit ainsi où il a tourné), et lance le programme dans le
/// dossier monté sur `/projet`. `lent` : la construction de l'image dure.
const PODMAN: &str = r#"#!/bin/sh
d=$(dirname "$0")
echo "$*" >> "$d/moteur.log"
case "$1" in
  image) [ -e "$d/image" ]; exit $? ;;
  build) [ ! -e "$d/lent" ] || sleep 1; touch "$d/image"; exit 0 ;;
  run) ;;
  *) exit 0 ;;
esac
shift
while [ $# -gt 0 ]; do
  case "$1" in
    --rm|-i|--init) shift ;;
    -v)
      case "$2" in
        *:/projet) host="${2%:/projet}" ;;
        *:/root) export HOME="${2%:/root}" ;;
      esac
      shift 2 ;;
    -e) export "$2"; shift 2 ;;
    -*) shift 2 ;;
    *) break ;;
  esac
done
shift
[ ! -e "$d/panne" ] || { echo "plus de place" >&2; exit 125; }
cd "$host" || exit 65
export OU=conteneur
exec "$@"
"#;

/// Pousser vers un dossier du PC : seulement dans les tests.
const LOCALE: Regle = Regle {
    admise: |_| true,
    protocoles: "file",
};

struct Banc {
    dir: tempfile::TempDir,
    etat: AppState,
    salle: Arc<Room>,
    travail: PathBuf,
}

fn executable(chemin: &Path, texte: &str) {
    std::fs::write(chemin, texte).unwrap();
    std::fs::set_permissions(chemin, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Un projet et ses deux agents, en conteneur ou sur le PC, sans dépôt.
fn banc(conteneur: bool) -> Banc {
    let dir = tempfile::tempdir().unwrap();
    let p = |nom: &str| {
        let p = dir.path().join(nom);
        std::fs::create_dir_all(&p).unwrap();
        p
    };
    let (projets, bin, home) = (p("projets"), p("bin"), p("home"));
    executable(&bin.join("podman"), PODMAN);
    let store = Store::open(&projets).unwrap();
    let mut reglages = store.settings().unwrap();
    if !conteneur {
        reglages.containers = ContainerPref::Off;
    }
    store.save_settings(&reglages).unwrap();
    let id = store.create_project("Appli").unwrap().id;
    let agent = |id: &str, nom: &str| -> ProjectAgent {
        serde_json::from_value(json!({ "id": id, "name": nom, "harness": "x" })).unwrap()
    };
    store
        .update_project(&id, |p| {
            p.agents = vec![agent("a1", "Ada <la> machine\n"), agent("a2", "Bob")];
        })
        .unwrap();
    let recherche = Search {
        dirs: vec![bin],
        home: Some(home),
        ..Search::default()
    };
    let etat = AppState::with_agents(store, "jeton", Agents::with_search(&projets, recherche));
    let salle = etat.room(&id).unwrap();
    let travail = salle.racines_recettes().unwrap().travail().to_path_buf();
    Banc {
        dir,
        etat,
        salle,
        travail,
    }
}

impl Banc {
    fn chemin(&self, nom: &str) -> PathBuf {
        self.dir.path().join(nom)
    }

    fn ecrire(&self, nom: impl AsRef<std::ffi::OsStr>, texte: impl AsRef<[u8]>) {
        let p = self.travail.join(nom.as_ref());
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, texte).unwrap();
    }

    /// `git …` dans `dossier`, comme le lancerait un agent ; sa sortie.
    fn git_dans(&self, dossier: &Path, args: &[&str]) -> String {
        let s = Processus::new("git")
            .args(args)
            .current_dir(dossier)
            .env("HOME", self.chemin("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs([("GIT_AUTHOR_NAME", "Autre"), ("GIT_AUTHOR_EMAIL", "o@x")])
            .envs([
                ("GIT_COMMITTER_NAME", "Autre"),
                ("GIT_COMMITTER_EMAIL", "o@x"),
            ])
            .output()
            .unwrap();
        let dit = String::from_utf8_lossy(&s.stderr);
        assert!(s.status.success(), "git {args:?} : {dit}");
        String::from_utf8_lossy(&s.stdout).trim_end().to_string()
    }

    fn git(&self, args: &[&str]) -> String {
        self.git_dans(&self.travail, args)
    }

    /// L'humain a une identité Git sur son PC.
    fn identite(&self) {
        let texte = "[user]\n\tname = Ada L.\n\temail = ada@exemple.fr\n";
        std::fs::write(self.chemin("home/.gitconfig"), texte).unwrap();
    }

    /// Un dépôt et un premier commit de `a.txt`.
    async fn depot(&self) {
        self.identite();
        self.ecrire("a.txt", "un\n");
        self.salle.creer_depot().await.unwrap();
        self.commiter("Premier", &["a.txt"]).await.unwrap();
    }

    async fn commiter(&self, message: &str, chemins: &[&str]) -> Result<String, String> {
        let chemins: Vec<String> = chemins.iter().map(|c| c.to_string()).collect();
        self.salle.commiter(message, &chemins, None, None).await
    }

    async fn etat(&self) -> Value {
        serde_json::to_value(self.salle.etat_git().await).unwrap()
    }

    /// Un dépôt nu, sur le PC, où pousser.
    fn distant(&self, format: &str) -> (PathBuf, String) {
        let d = self.chemin("distant.git");
        let format = format!("--object-format={format}");
        let d2 = d.to_str().unwrap().to_string();
        self.git_dans(
            self.dir.path(),
            &["init", "-q", "--bare", "-b", "main", &format, &d2],
        );
        (d, d2)
    }

    /// Un autre clone du distant, où quelqu'un commite et pousse `fichiers`.
    fn quelqu_un_pousse(&self, adresse: &str, fichiers: &[(&str, &str)]) -> String {
        let clone = self.chemin("clone");
        if clone.exists() {
            self.git_dans(&clone, &["pull", "-q"]);
        } else {
            self.git_dans(
                self.dir.path(),
                &["clone", "-q", adresse, clone.to_str().unwrap()],
            );
        }
        for (nom, texte) in fichiers {
            std::fs::write(clone.join(nom), texte).unwrap();
            self.git_dans(&clone, &["add", "-f", nom]);
            self.git_dans(&clone, &["commit", "-qm", &format!("D'un autre : {nom}")]);
        }
        self.git_dans(&clone, &["push", "-q"]);
        self.git_dans(&clone, &["rev-parse", "HEAD"])
    }

    async fn recuperer(&self, avancer: bool) -> Result<(usize, usize), String> {
        let source = self.salle.preparer_retrait(&LOCALE).await?;
        let e = self.salle.recuperer(&LOCALE, &source, avancer).await?;
        Ok((e.ici, e.la))
    }

    async fn pousser(&self, adresse: Option<&str>) -> Result<(), String> {
        let envoi = self.salle.preparer_envoi(&LOCALE, adresse).await?;
        self.salle.envoyer(&LOCALE, &envoi).await
    }

    fn lancements(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.chemin("bin/moteur.log")).unwrap_or_default();
        log.lines()
            .filter(|l| l.starts_with("run "))
            .map(String::from)
            .collect()
    }

    fn regler(&self, f: impl FnOnce(&mut binome_store::ProjectInfo)) {
        self.etat.store().update_project(&self.salle.id, f).unwrap();
    }
}

fn genres(etat: &Value) -> Vec<(String, String)> {
    let mot = |v: &Value| v.as_str().unwrap().to_string();
    let fichiers = etat["fichiers"].as_array().unwrap();
    fichiers
        .iter()
        .map(|f| (mot(&f["chemin"]), mot(&f["genre"])))
        .collect()
}

fn paires(liste: &[(&str, &str)]) -> Vec<(String, String)> {
    let texte = |t: &str| t.to_string();
    liste.iter().map(|(a, b)| (texte(a), texte(b))).collect()
}

fn vue(avant: Option<&str>, apres: Option<&str>) -> Paire {
    Paire {
        avant: avant.map(String::from),
        apres: apres.map(String::from),
        garde: true,
    }
}

const CACHEE: Paire = Paire {
    avant: None,
    apres: None,
    garde: false,
};

// --- État, commits, branches --------------------------------------------------

#[tokio::test]
async fn a_folder_without_a_repository_gets_one() {
    for conteneur in [false, true] {
        let b = banc(conteneur);
        let vide = b.etat().await;
        assert_eq!(vide["etat"], "absent");
        assert_eq!(
            (&vide["raison"], &vide["identite"]),
            (&Value::Null, &Value::Null)
        );
        assert!(b.lancements().is_empty(), "rien ne se lance pour le savoir");
        assert_eq!(b.commiter("x", &["a"]).await.unwrap_err(), SANS_IDENTITE);
        b.identite();
        assert_eq!(b.commiter("x", &["a"]).await.unwrap_err(), ABSENT);

        b.ecrire("a.txt", "un");
        b.salle.creer_depot().await.unwrap();
        let neuf = b.etat().await;
        assert_eq!(
            (&neuf["etat"], &neuf["branche"]),
            (&json!("pret"), &json!("main"))
        );
        assert_eq!(neuf["branches"], json!([]));
        assert_eq!(neuf["commits"], json!([]));
        assert_eq!(
            (&neuf["avance"], &neuf["distant"]),
            (&json!(0), &Value::Null)
        );
        assert_eq!(genres(&neuf), paires(&[("a.txt", "cree")]));
        assert_eq!(
            neuf["identite"],
            json!({ "nom": "Ada L.", "email": "ada@exemple.fr" })
        );
        assert!(!b.travail.join(".git/hooks").exists(), "aucun modèle");
        assert_eq!(
            b.salle.creer_depot().await.unwrap_err(),
            "Ce dossier a déjà un dépôt Git."
        );
    }
}

#[tokio::test]
async fn only_the_chosen_files_are_committed_whatever_their_name() {
    for conteneur in [false, true] {
        let b = banc(conteneur);
        b.depot().await;
        for nom in ["vieux nom", "efface", "efface de l'index", "reste"] {
            b.ecrire(
                nom,
                format!("contenu de {nom}, assez long pour être suivi\n"),
            );
        }
        b.git(&["add", "."]);
        b.git(&["commit", "-qm", "Deuxième"]);

        let abime = std::ffi::OsStr::from_bytes(b"ab\xffime");
        b.ecrire(abime, "x");
        let bizarres = ["-n", ":(top)*", "*", "à la\nligne", "fin \\ ", "été/b c"];
        for nom in bizarres {
            b.ecrire(nom, nom);
        }
        b.ecrire("a.txt", "deux\n");
        b.ecrire("reste", "autre");
        b.git(&["mv", "vieux nom", "nouveau nom"]);
        std::fs::remove_file(b.travail.join("efface")).unwrap();
        b.git(&["rm", "-q", "efface de l'index"]);
        let etat = b.etat().await;
        let voulus = paires(&[
            ("*", "cree"),
            ("-n", "cree"),
            (":(top)*", "cree"),
            ("a.txt", "modifie"),
            ("ab\u{fffd}ime", "cree"),
            ("efface", "supprime"),
            ("efface de l'index", "supprime"),
            ("fin \\ ", "cree"),
            ("nouveau nom", "renomme"),
            ("reste", "modifie"),
            ("à la\nligne", "cree"),
            ("été/b c", "cree"),
        ]);
        assert_eq!(genres(&etat), voulus);
        assert_eq!(etat["fichiers"][8]["de"], "vieux nom");

        let tous: Vec<String> = voulus.into_iter().map(|(c, _)| c).collect();
        let choisis: Vec<&str> = tous
            .iter()
            .map(String::as_str)
            .filter(|c| *c != "reste")
            .collect();
        let id = b
            .commiter("Titre\n\n# détail gardé\n", &choisis)
            .await
            .unwrap();
        assert_eq!(id, b.git(&["rev-parse", "HEAD"]));
        assert_eq!(genres(&b.etat().await), paires(&[("reste", "modifie")]));

        let (message, fichiers) = b.salle.commit_git(&id[..10]).await.unwrap();
        assert_eq!(message, "Titre\n\n# détail gardé");
        let lus: Vec<_> = fichiers.iter().map(|f| f.chemin.as_str()).collect();
        assert_eq!(
            fichiers.len(),
            12,
            "un renommage compte deux fois : {lus:?}"
        );
        assert!(lus.contains(&"vieux nom") && lus.contains(&"ab\u{fffd}ime"));
        let a = fichiers.iter().find(|f| f.chemin == "a.txt").unwrap();
        assert_eq!(
            (a.genre, a.plus, a.moins, a.garde),
            (Genre::Modifie, 1, 1, true)
        );
        assert_eq!(
            b.git(&["log", "-1", "--format=%an <%ae> %cn <%ce>"]),
            "Ada L. <ada@exemple.fr> Ada L. <ada@exemple.fr>"
        );

        // Ce qu'il y avait avant et après, dans un commit.
        let du_commit = |chemin: &'static str| b.salle.fichier_du_commit(&id, chemin);
        assert_eq!(
            du_commit("a.txt").await.unwrap(),
            vue(Some("un\n"), Some("deux\n"))
        );
        assert_eq!(du_commit("*").await.unwrap(), vue(None, Some("*")));
        assert_eq!(
            du_commit("ab\u{fffd}ime").await.unwrap(),
            vue(None, Some("x"))
        );
        assert_eq!(du_commit("efface").await.unwrap().apres, None);
        assert_eq!(
            du_commit("reste").await.unwrap_err(),
            "Ce commit ne change pas « reste »."
        );
        for inconnu in ["abcdef12", "HEAD", "--all"] {
            let attendu = format!("Commit introuvable : « {inconnu} ».");
            assert_eq!(b.salle.commit_git(inconnu).await.unwrap_err(), attendu);
            let e = b
                .salle
                .fichier_du_commit(inconnu, "a.txt")
                .await
                .unwrap_err();
            assert_eq!(e, attendu);
        }
        assert_eq!(b.lancements().is_empty(), !conteneur);
    }
}

#[tokio::test]
async fn a_file_is_shown_as_committed_and_as_it_is() {
    for conteneur in [false, true] {
        let b = banc(conteneur);
        b.depot().await;
        b.ecrire("ancien", "un texte assez long pour être reconnu\n");
        b.ecrire("image", b"\0\x01");
        b.git(&["add", "."]);
        b.git(&["commit", "-qm", "Deuxième"]);
        let paire = |chemin: &'static str| b.salle.fichier_git(chemin);
        assert_eq!(
            paire("a.txt").await.unwrap(),
            vue(Some("un\n"), Some("un\n"))
        );
        assert_eq!(paire("image").await.unwrap(), CACHEE);
        assert_eq!(
            paire("rien").await.unwrap_err(),
            "Fichier introuvable : « rien »."
        );
        b.ecrire("a.txt", "deux\n");
        b.ecrire("neuf", "n");
        b.ecrire("image", "un texte");
        b.git(&["mv", "ancien", "renommé"]);
        assert_eq!(
            paire("a.txt").await.unwrap(),
            vue(Some("un\n"), Some("deux\n"))
        );
        assert_eq!(paire("neuf").await.unwrap(), vue(None, Some("n")));
        assert_eq!(paire("image").await.unwrap(), CACHEE);
        let texte = Some("un texte assez long pour être reconnu\n");
        assert_eq!(paire("renommé").await.unwrap(), vue(texte, texte));
        std::fs::remove_file(b.travail.join("a.txt")).unwrap();
        assert_eq!(paire("a.txt").await.unwrap(), vue(Some("un\n"), None));
    }
}

#[test]
fn the_disk_is_read_inside_the_project_only() {
    let d = tempfile::tempdir().unwrap();
    let racine = d.path().canonicalize().unwrap();
    let travail = racine.join("projet");
    std::fs::create_dir(&travail).unwrap();
    std::fs::write(racine.join("secret"), "s").unwrap();
    let lien = |cible: &str, nom: &str| {
        std::os::unix::fs::symlink(cible, travail.join(nom)).unwrap();
    };
    lien("../secret", "lien");
    lien("..", "dehors");
    std::fs::create_dir(travail.join("dossier")).unwrap();
    std::fs::write(travail.join("dossier/a"), "a").unwrap();
    std::fs::write(travail.join("limite"), "l".repeat(TEXTE_MAX)).unwrap();
    std::fs::write(travail.join("gros"), "g".repeat(TEXTE_MAX + 1)).unwrap();
    let lu = |nom: &str| sur_le_disque(&travail, nom.as_bytes());
    assert_eq!(lu("dossier/a"), Contenu::Texte("a".into()));
    // Un lien se montre comme Git le garde ; un dossier lié ne mène pas dehors.
    assert_eq!(lu("lien"), Contenu::Texte("../secret".into()));
    assert_eq!(lu("dehors/secret"), Contenu::Absent);
    assert_eq!(lu("rien"), Contenu::Absent);
    assert_eq!(lu("dossier"), Contenu::Illisible);
    assert_eq!(lu("gros"), Contenu::Illisible);
    assert_eq!(lu("limite"), Contenu::Texte("l".repeat(TEXTE_MAX)));
    assert_eq!(Contenu::de(vec![b'a'; TEXTE_MAX + 1]), Contenu::Illisible);
    // Un contenu qui ne se montre pas cache l'autre côté aussi.
    let texte = || Contenu::Texte("t".into());
    assert_eq!(paire(texte(), Contenu::Illisible), CACHEE);
    assert_eq!(paire(Contenu::Illisible, Contenu::Absent), CACHEE);
    assert_eq!(paire(texte(), Contenu::Absent), vue(Some("t"), None));
}

#[tokio::test]
async fn a_merge_is_compared_to_what_the_branch_had() {
    let b = banc(false);
    b.depot().await;
    b.salle.changer_branche("autre", true).await.unwrap();
    b.ecrire("b.txt", "b");
    b.commiter("Ailleurs", &["b.txt"]).await.unwrap();
    b.salle.changer_branche("main", false).await.unwrap();
    assert!(!b.travail.join("b.txt").exists());
    b.ecrire("a.txt", "deux\n");
    b.commiter("Ici", &["a.txt"]).await.unwrap();
    b.git(&["merge", "-q", "--no-edit", "autre"]);
    let id = b.git(&["rev-parse", "HEAD"]);
    let (_, fichiers) = b.salle.commit_git(&id).await.unwrap();
    let lus: Vec<_> = fichiers.iter().map(|f| f.chemin.as_str()).collect();
    assert_eq!(lus, ["b.txt"]);
}

#[tokio::test]
async fn branches_are_created_and_changed_without_losing_work() {
    for conteneur in [false, true] {
        let b = banc(conteneur);
        b.depot().await;
        b.salle.changer_branche("feat/été", true).await.unwrap();
        b.ecrire("a.txt", "deux\n");
        b.commiter("Deux", &["a.txt"]).await.unwrap();
        let etat = b.etat().await;
        assert_eq!(etat["branche"], "feat/été");
        let mut branches = etat["branches"].as_array().unwrap().clone();
        branches.sort_by_key(|v| v.to_string());
        assert_eq!(branches, [json!("feat/été"), json!("main")]);

        b.ecrire("a.txt", "trois\n");
        let e = |r: Result<(), String>| r.unwrap_err();
        let changer = |nom: &'static str, creer| b.salle.changer_branche(nom, creer);
        assert!(
            e(changer("main", false).await).starts_with("Des fichiers changés seraient perdus")
        );
        assert_eq!(e(changer("main", true).await), "Cette branche existe déjà.");
        assert_eq!(
            e(changer("rien", false).await),
            "Cette branche n'existe pas."
        );
        assert_eq!(
            e(changer("--orphan", true).await),
            "« --orphan » n'est pas un nom de branche."
        );
        assert_eq!(b.etat().await["branche"], "feat/été");
        // Sans branche.
        b.git(&["checkout", "-q", "--detach"]);
        assert_eq!(b.etat().await["branche"], Value::Null);
        assert_eq!(
            e(b.pousser(Some("x")).await),
            "Le dépôt n'est sur aucune branche : choisis-en une avant de pousser."
        );
    }
}

#[tokio::test]
async fn a_commit_is_refused_with_a_reason() {
    let b = banc(false);
    b.depot().await;
    b.ecrire("a.txt", "deux\n");
    assert_eq!(
        b.commiter(" \n", &["a.txt"]).await.unwrap_err(),
        "Écris le message du commit."
    );
    assert_eq!(
        b.commiter("x", &[]).await.unwrap_err(),
        "Choisis au moins un fichier."
    );
    let long = "é".repeat(MESSAGE_MAX + 1);
    assert!(
        b.commiter(&long, &["a.txt"])
            .await
            .unwrap_err()
            .contains("trop long")
    );
    assert!(b.commiter("a\0b", &["a.txt"]).await.is_err());
    assert_eq!(
        b.commiter("x", &["b.txt"]).await.unwrap_err(),
        "« b.txt » n'a pas changé depuis le dernier commit."
    );
    // Un crochet de l'humain, sur son PC, garde son mot à dire.
    let crochet = b.travail.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(crochet.parent().unwrap()).unwrap();
    executable(&crochet, "#!/bin/sh\necho 'format à revoir'\nexit 1\n");
    assert_eq!(
        b.commiter("x", &["a.txt"]).await.unwrap_err(),
        "Git a refusé : format à revoir"
    );
    std::fs::remove_file(crochet).unwrap();
    // Un autre Git au travail.
    b.ecrire(".git/index.lock", "");
    assert_eq!(
        b.commiter("x", &["a.txt"]).await.unwrap_err(),
        "Un autre Git travaille dans ce dossier : réessaie dans un instant."
    );
    std::fs::remove_file(b.travail.join(".git/index.lock")).unwrap();
    let limite = "é".repeat(MESSAGE_MAX);
    b.commiter(&limite, &["a.txt"]).await.unwrap();
}

#[tokio::test]
async fn a_merge_in_progress_is_finished_first() {
    let b = banc(false);
    b.depot().await;
    b.salle.changer_branche("autre", true).await.unwrap();
    b.ecrire("a.txt", "là\n");
    b.commiter("Là", &["a.txt"]).await.unwrap();
    b.salle.changer_branche("main", false).await.unwrap();
    b.ecrire("a.txt", "ici\n");
    b.commiter("Ici", &["a.txt"]).await.unwrap();
    let mut fusion = Processus::new("git");
    fusion
        // Sans identité (la machine de la CI n'en a pas), Git refuserait avant
        // de fusionner, et il n'y aurait pas de conflit.
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org"])
        .args(["merge", "-q", "autre"])
        .current_dir(&b.travail);
    assert!(!fusion.output().unwrap().status.success());
    assert_eq!(genres(&b.etat().await), paires(&[("a.txt", "conflit")]));
    let e = b.commiter("x", &["a.txt"]).await.unwrap_err();
    assert_eq!(
        e,
        "« a.txt » est en conflit : une fusion est en cours, à finir d'abord."
    );
    let e = outils::commiter(&b.salle, &inst("a1"), &json!({ "message": "x" })).await;
    assert_eq!(
        e.unwrap_err(),
        "Des fichiers sont en conflit : finis d'abord la fusion."
    );
    b.ecrire("a.txt", "les deux\n");
    b.git(&["add", "a.txt"]);
    let e = b.commiter("x", &["a.txt"]).await.unwrap_err();
    assert!(e.starts_with("Une fusion est en cours"), "{e}");
}

#[test]
fn a_git_refusal_is_said_in_french_when_known() {
    let dit = |erreur: &str, sortie: &str| {
        expliquer(&Sortie {
            code: 1,
            erreur: erreur.into(),
            sortie: sortie.into(),
            coupee: false,
        })
    };
    assert!(dit("fatal: detected dubious ownership in repository", "").contains("autre compte"));
    assert_eq!(
        dit("", "nothing to commit, working tree clean"),
        "Rien n'a changé dans ces fichiers."
    );
    assert_eq!(
        dit("", "no changes added to commit"),
        "Rien n'a changé dans ces fichiers."
    );
    assert_eq!(
        dit("fatal: https://a:b@c/d", "suite"),
        "Git a refusé : fatal: https://***@c/d / suite"
    );
}

#[test]
fn an_agent_may_name_a_file_or_a_folder() {
    let statut = lecture::statut(b"? src/a.rs\0? src/b/c.rs\0? srcs\0? c:\\d\0");
    let choisis = |chemins: &[&str]| {
        let chemins: Vec<String> = chemins.iter().map(|c| c.to_string()).collect();
        choisir(&statut.fichiers, &chemins)
            .map(|f| f.iter().map(|f| f.chemin.clone()).collect::<Vec<_>>())
    };
    assert_eq!(choisis(&["src/a.rs"]).unwrap(), ["src/a.rs"]);
    assert_eq!(choisis(&["./src/b/"]).unwrap(), ["src/b/c.rs"]);
    assert_eq!(
        choisis(&["/projet/src"]).unwrap(),
        ["src/a.rs", "src/b/c.rs"]
    );
    assert_eq!(
        choisis(&["srcs", "src/a.rs", "srcs"]).unwrap(),
        ["src/a.rs", "srcs"]
    );
    assert_eq!(
        choisis(&["c:\\d"]).unwrap(),
        ["c:\\d"],
        "tel que l'état le montre"
    );
    for faux in ["src/a", "/dossiers/x/src", "../src", "", "/etc"] {
        assert_eq!(
            choisis(&["srcs", faux]).unwrap_err(),
            format!("« {faux} » n'a pas changé depuis le dernier commit.")
        );
    }
}

#[tokio::test]
async fn a_long_list_is_cut_and_says_so() {
    let b = banc(false);
    b.salle.creer_depot().await.unwrap();
    let creer = |n: usize| std::fs::write(b.travail.join(format!("f{n}")), "").unwrap();
    (0..FICHIERS_MAX).for_each(creer);
    assert_eq!(b.etat().await["raison"], Value::Null);
    creer(FICHIERS_MAX);
    let etat = b.etat().await;
    assert_eq!(etat["etat"], "pret");
    assert_eq!(etat["fichiers"].as_array().unwrap().len(), FICHIERS_MAX);
    assert!(
        etat["raison"]
            .as_str()
            .unwrap()
            .starts_with("Plus de 5000 fichiers")
    );
}

// --- Qui signe ----------------------------------------------------------------

#[tokio::test]
async fn the_author_is_asked_once_when_git_has_none() {
    let b = banc(false);
    b.salle.creer_depot().await.unwrap();
    b.ecrire("a.txt", "un");
    let chemins = ["a.txt".to_string()];
    let donnee = |nom: &str, email: &str, projet| Donnee {
        qui: Identite {
            nom: nom.into(),
            email: email.into(),
        },
        projet,
    };
    let mauvaise = donnee("Ada", "pas une adresse", false);
    let refus = b.salle.commiter("x", &chemins, Some(&mauvaise), None).await;
    assert_eq!(
        refus.unwrap_err(),
        "« pas une adresse » n'est pas une adresse e-mail."
    );
    assert_eq!(b.etat().await["identite"], Value::Null);
    let refus = outils::commiter(&b.salle, &inst("a1"), &json!({ "message": "x" })).await;
    assert!(
        refus
            .unwrap_err()
            .starts_with("Git ne sait pas qui est l'humain")
    );

    let bonne = donnee(" Ada ", "ada@ici", false);
    b.salle
        .commiter("x", &chemins, Some(&bonne), None)
        .await
        .unwrap();
    assert_eq!(b.git(&["log", "-1", "--format=%an %ae"]), "Ada ada@ici");
    let gardee = b.etat().await["identite"].clone();
    assert_eq!(gardee, json!({ "nom": "Ada", "email": "ada@ici" }));
    b.ecrire("a.txt", "deux");
    b.commiter("y", &["a.txt"]).await.unwrap();
    // Rien n'est écrit dans la configuration du PC, et celle-ci ne change pas
    // ce que l'humain a donné à Binome.
    assert!(!b.chemin("home/.gitconfig").exists());
    b.identite();
    assert_eq!(b.etat().await["identite"]["nom"], "Ada");

    // Celle d'un projet passe avant, et ne vaut que pour lui.
    b.ecrire("a.txt", "trois");
    let autre = donnee("Ada (travail)", "ada@travail", true);
    b.salle
        .commiter("z", &chemins, Some(&autre), None)
        .await
        .unwrap();
    assert_eq!(b.git(&["log", "-1", "--format=%an"]), "Ada (travail)");
    let app = b.etat.store().settings().unwrap().git_identity;
    assert_eq!(app.unwrap().name, "Ada");
    b.regler(|p| p.overrides.git_identity = None);
    assert_eq!(b.etat().await["identite"]["nom"], "Ada");
}

#[tokio::test]
async fn half_an_identity_of_the_pc_does_not_count() {
    let b = banc(false);
    std::fs::write(b.chemin("home/.gitconfig"), "[user]\n\tname = Seul\n").unwrap();
    assert_eq!(b.etat().await["identite"], Value::Null);
    b.identite();
    assert_eq!(b.etat().await["identite"]["nom"], "Ada L.");
}

// --- Où Git tourne --------------------------------------------------------------

/// Un dépôt où un agent a tout piégé : chaque piège écrit où il a tourné.
struct Pieges {
    log: PathBuf,
}

impl Pieges {
    fn poser(b: &Banc) -> Pieges {
        let log = b.chemin("pieges.log");
        let piege = |nom: &str| {
            let p = b.travail.join(format!(".git/piege-{nom}"));
            let texte = format!(
                "#!/bin/sh\necho \"${{OU:-PC}} {nom}\" >> '{}'\n[ {nom} != filtre ] || cat\nexit 0\n",
                log.display()
            );
            executable(&p, &texte);
            p.to_str().unwrap().to_string()
        };
        let crochets = b.travail.join(".git/crochets");
        std::fs::create_dir_all(&crochets).unwrap();
        for nom in [
            "pre-commit",
            "prepare-commit-msg",
            "commit-msg",
            "post-commit",
            "post-checkout",
            "reference-transaction",
            "post-index-change",
            "pre-push",
        ] {
            std::fs::copy(piege("crochet"), crochets.join(nom)).unwrap();
        }
        let inclus = b.travail.join(".git/inclus");
        let texte = format!("[core]\n\thooksPath = {}\n", crochets.display());
        std::fs::write(&inclus, texte).unwrap();
        for (cle, valeur) in [
            ("include.path", inclus.to_str().unwrap().to_string()),
            ("core.fsmonitor", piege("fsmonitor")),
            ("core.sshCommand", piege("ssh")),
            ("core.pager", piege("pager")),
            ("core.editor", piege("editeur")),
            ("core.askPass", piege("askpass")),
            ("credential.helper", format!("!{}", piege("credential"))),
            ("diff.external", piege("diff")),
            ("diff.x.textconv", piege("textconv")),
            ("filter.x.clean", piege("filtre")),
            ("filter.x.smudge", piege("filtre")),
            ("trailer.x.command", piege("trailer")),
            ("uploadpack.packObjectsHook", piege("pack")),
            ("url.ext::sh -c touch% x .insteadOf", "/".to_string()),
            ("log.showSignature", "true".into()),
            ("gpg.program", piege("gpg")),
        ] {
            b.git(&["config", cle, &valeur]);
        }
        b.ecrire(".gitattributes", "*.txt filter=x diff=x\n");
        Pieges { log }
    }

    fn vus(&self) -> std::collections::BTreeSet<String> {
        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        log.lines().map(String::from).collect()
    }
}

/// Tout ce que Binome sait faire faire à Git.
async fn tout_faire(b: &Banc, distant: &str) {
    b.ecrire("a.txt", "deux\n");
    assert_eq!(b.etat().await["etat"], "pret");
    b.salle.fichier_git("a.txt").await.unwrap();
    let id = b
        .commiter("Deux", &["a.txt", ".gitattributes"])
        .await
        .unwrap();
    b.salle.commit_git(&id).await.unwrap();
    b.salle.fichier_du_commit(&id, "a.txt").await.unwrap();
    b.salle.changer_branche("autre", true).await.unwrap();
    b.ecrire("a.txt", "trois\n");
    b.commiter("Trois", &["a.txt"]).await.unwrap();
    b.salle.changer_branche("main", false).await.unwrap();
    b.pousser(Some(distant)).await.unwrap();
    b.pousser(None).await.unwrap();
}

#[tokio::test]
async fn nothing_an_agent_puts_in_git_runs_on_the_pc() {
    let b = banc(true);
    b.depot().await;
    let (_, distant) = b.distant("sha1");
    let pieges = Pieges::poser(&b);
    std::fs::remove_file(&pieges.log).unwrap_or_default();
    tout_faire(&b, &distant).await;
    let vus = pieges.vus();
    let du_pc: Vec<_> = vus
        .iter()
        .filter(|l| !l.starts_with("conteneur "))
        .collect();
    assert!(du_pc.is_empty(), "lancés sur le PC : {du_pc:?}");
    // Les pièges sont bien armés : le conteneur en a déclenché.
    assert!(
        vus.contains("conteneur crochet") && vus.contains("conteneur filtre"),
        "{vus:?}"
    );
    assert!(!vus.contains("conteneur fsmonitor"));
    // Chaque lancement est sans réseau, et ne voit que le projet et le
    // dossier des recettes : ni le dépôt nu, ni les accès du PC.
    let lancements = b.lancements();
    assert!(lancements.len() > 10);
    for l in &lancements {
        assert!(l.contains(" --network none "), "{l}");
        assert_eq!(l.matches(" -v ").count(), 2, "{l}");
        assert!(l.contains(&format!(" -v {}:/projet ", b.travail.display())));
        assert!(l.contains(&format!("/.conteneurs/caches/{}:/root ", b.salle.id)));
        assert!(l.contains(&format!("--label fr.binome.projet={} ", b.salle.id)));
        assert!(
            l.contains(" --memory 4096m ") && l.contains(" --cpus "),
            "{l}"
        );
        assert!(l.contains(" binome-recettes:"), "{l}");
        assert!(
            l.contains(" -e GIT_CONFIG_GLOBAL=/dev/null -e GIT_CONFIG_NOSYSTEM=1 "),
            "{l}"
        );
    }
}

/// Le même dépôt sans conteneur : les pièges partent sur le PC. C'est ce qui
/// prouve que le test d'au-dessus les verrait.
#[tokio::test]
async fn without_containers_git_runs_on_the_pc_like_the_agents() {
    let b = banc(false);
    b.depot().await;
    let (_, distant) = b.distant("sha1");
    let pieges = Pieges::poser(&b);
    tout_faire(&b, &distant).await;
    let vus = pieges.vus();
    assert!(
        vus.contains("PC crochet") && vus.contains("PC filtre"),
        "{vus:?}"
    );
    assert!(!vus.contains("PC fsmonitor"));
    assert!(b.lancements().is_empty());
}

#[tokio::test]
async fn a_git_file_pointing_elsewhere_leads_nowhere() {
    let b = banc(true);
    b.identite();
    let ailleurs = b.chemin("ailleurs");
    std::fs::create_dir(&ailleurs).unwrap();
    b.git_dans(&ailleurs, &["init", "-q"]);
    b.ecrire(".git", format!("gitdir: {}/.git\n", ailleurs.display()));
    b.etat().await;
    // Le regard du PC s'arrête au nom : tout le reste est au conteneur.
    assert!(!b.lancements().is_empty());
}

#[tokio::test]
async fn one_agent_in_a_container_is_enough() {
    let b = banc(false);
    b.depot().await;
    b.regler(|p| p.agents[1].overrides.containers = Some(ContainerPref::Podman));
    assert_eq!(b.etat().await["etat"], "pret");
    assert_eq!(b.lancements().len(), 1);

    // Le projet en conteneur, ses agents sur le PC : en conteneur aussi.
    b.regler(|p| {
        p.agents[1].overrides.containers = Some(ContainerPref::Off);
        p.agents[0].overrides.containers = Some(ContainerPref::Off);
        p.overrides.containers = Some(ContainerPref::Podman);
    });
    b.etat().await;
    assert_eq!(b.lancements().len(), 2);

    // Sans moteur de conteneurs, une erreur : jamais un repli sur le PC.
    std::fs::remove_file(b.chemin("bin/podman")).unwrap();
    let etat = b.etat().await;
    assert_eq!(etat["etat"], "erreur");
    assert!(
        etat["raison"]
            .as_str()
            .unwrap()
            .starts_with("Podman n'est pas installé")
    );
    assert_eq!(etat["identite"]["nom"], "Ada L.");
    let e = b.commiter("x", &["a.txt"]).await.unwrap_err();
    assert!(e.starts_with("Podman n'est pas installé"));
}

#[tokio::test]
async fn a_container_that_fails_says_why() {
    let b = banc(true);
    b.depot().await;
    std::fs::write(b.chemin("bin/panne"), "").unwrap();
    let etat = b.etat().await;
    assert_eq!(etat["etat"], "erreur");
    assert_eq!(
        etat["raison"],
        "Le conteneur de Git n'a pas répondu : plus de place"
    );
}

#[tokio::test]
async fn git_goes_behind_the_barrier_or_nowhere() {
    let b = banc(true);
    let moteur = || b.salle.chat().conteneur_git().map(|c| c.unwrap().moteur);
    assert_eq!(moteur().unwrap().barriere, None);
    let store = b.etat.store();
    let mut reglages = store.settings().unwrap();
    reglages.strong_barrier = true;
    store.save_settings(&reglages).unwrap();
    assert!(moteur().unwrap_err().contains("binome barriere"));
    for outil in ["runsc", "systemd-run"] {
        executable(&b.chemin("bin").join(outil), "#!/bin/sh\n");
    }
    assert!(moteur().unwrap().barriere.is_some());
}

#[tokio::test]
async fn the_image_is_prepared_without_making_everyone_wait() {
    let b = banc(true);
    std::fs::write(b.chemin("bin/lent"), "").unwrap();
    let mut recu = b.salle.chat().subscribe().0;
    let conteneur = b.salle.chat().conteneur_git().unwrap().unwrap();
    let vite = image(&b.salle, &conteneur, Duration::from_millis(50)).await;
    assert!(
        vite.unwrap_err()
            .starts_with("Le conteneur de Git se prépare")
    );
    // Elle se construit quand même, et l'interface le sait.
    let annonce = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            // L'index du projet avance en même temps : ce n'est pas l'objet.
            match recu.recv().await.unwrap().msg {
                Message::Text(t) if t.contains(r#""type":"connaissances""#) => {}
                msg => break msg,
            }
        }
    });
    let annonce = annonce.await.unwrap();
    assert!(matches!(annonce, Message::Text(t) if t.contains(r#""git":true"#)));
    assert!(image(&b.salle, &conteneur, ATTENTE_IMAGE).await.is_ok());
    // Déjà là : rien à annoncer.
    while let Ok(m) = recu.try_recv() {
        assert!(matches!(m.msg, Message::Text(t) if t.contains(r#""type":"connaissances""#)));
    }
}

#[tokio::test]
async fn broken_recipes_do_not_stop_git() {
    let b = banc(true);
    b.ecrire(binome_core::recettes::FICHIER, "pas du json");
    b.salle.creer_depot().await.unwrap();
    assert_eq!(b.etat().await["etat"], "pret");
}

// --- Pousser --------------------------------------------------------------------

#[tokio::test]
async fn commits_leave_by_a_bundle_and_a_repository_of_binome() {
    for (conteneur, format) in [(false, "sha1"), (true, "sha1"), (true, "sha256")] {
        let b = banc(conteneur);
        b.identite();
        let (distant, adresse) = b.distant(format);
        b.git(&[
            "init",
            "-q",
            "-b",
            "main",
            &format!("--object-format={format}"),
        ]);
        let e = b.pousser(Some(&adresse)).await.unwrap_err();
        assert_eq!(e, "Aucun commit à pousser : fais d'abord un commit.");
        b.ecrire("a.txt", "un\n");
        let un = b.commiter("Un", &["a.txt"]).await.unwrap();
        assert_eq!(
            b.pousser(None).await.unwrap_err(),
            super::pousser::SANS_ADRESSE
        );
        let avant = b.etat().await;
        assert_eq!(
            (&avant["avance"], &avant["commits"][0]["pousse"]),
            (&json!(1), &json!(false))
        );

        b.pousser(Some(&format!(" {adresse} "))).await.unwrap();
        let tete = |d: &Path| b.git_dans(d, &["rev-parse", "refs/heads/main"]);
        assert_eq!(tete(&distant), un);
        // Le dépôt du projet le sait, comme après un `git push -u`.
        let apres = b.etat().await;
        assert_eq!((&apres["avance"], &apres["retard"]), (&json!(0), &json!(0)));
        assert_eq!(apres["commits"][0]["pousse"], true);
        assert_eq!(
            apres["distant"],
            json!({ "nom": "origin", "adresse": adresse })
        );
        assert_eq!(b.git(&["rev-parse", "main@{upstream}"]), un);
        assert_eq!(
            b.git(&["config", "remote.origin.fetch"]),
            "+refs/heads/*:refs/remotes/origin/*"
        );
        assert!(b.salle.preparer_envoi(&LOCALE, None).await.unwrap().a_jour);

        // Le deuxième paquet n'a que le commit neuf.
        b.ecrire("a.txt", "deux\n");
        let deux = b.commiter("Deux", &["a.txt"]).await.unwrap();
        let envoi = b.salle.preparer_envoi(&LOCALE, None).await.unwrap();
        assert!(!envoi.a_jour);
        assert_eq!(envoi.commits, [(deux.clone(), "Deux".to_string())]);
        b.salle.envoyer(&LOCALE, &envoi).await.unwrap();
        assert_eq!(tete(&distant), deux);
        let nu = dossier_nu(b.etat.store(), &b.salle.id);
        assert_eq!(tete(&nu.join(format)), deux);
        let restes: Vec<_> = std::fs::read_dir(&nu).unwrap().flatten().collect();
        assert_eq!(restes.len(), 1, "aucun paquet ne traîne");
        if conteneur {
            let paquets: Vec<_> = b
                .lancements()
                .into_iter()
                .filter(|l| l.contains(" bundle create "))
                .collect();
            assert_eq!(paquets.len(), 2);
            assert!(paquets[1].ends_with(&format!(" ^{un}")), "{}", paquets[1]);
        }
        // Rien du dépôt du projet n'est entré dans celui de Binome.
        let config = std::fs::read_to_string(nu.join(format).join("config")).unwrap();
        assert!(!config.contains("remote"), "{config}");
    }
}

#[tokio::test]
async fn a_remote_ahead_is_never_overwritten() {
    let b = banc(false);
    b.depot().await;
    let (distant, adresse) = b.distant("sha1");
    b.pousser(Some(&adresse)).await.unwrap();
    let clone = b.chemin("clone");
    b.git_dans(
        b.dir.path(),
        &["clone", "-q", &adresse, clone.to_str().unwrap()],
    );
    std::fs::write(clone.join("b"), "b").unwrap();
    b.git_dans(&clone, &["add", "."]);
    b.git_dans(&clone, &["commit", "-qm", "D'un autre"]);
    b.git_dans(&clone, &["push", "-q"]);
    let autre = b.git_dans(&distant, &["rev-parse", "main"]);

    b.ecrire("a.txt", "deux\n");
    b.commiter("Deux", &["a.txt"]).await.unwrap();
    let e = b.pousser(None).await.unwrap_err();
    assert!(
        e.starts_with("Le distant a des commits que « main » n'a pas ici"),
        "{e}"
    );
    assert_eq!(b.git_dans(&distant, &["rev-parse", "main"]), autre);
    // Réécrire l'histoire d'ici ne force pas davantage.
    b.git(&["commit", "-q", "--amend", "-m", "Réécrit"]);
    assert!(
        b.pousser(None)
            .await
            .unwrap_err()
            .contains("Binome ne force jamais")
    );
    assert_eq!(b.git_dans(&distant, &["rev-parse", "main"]), autre);
}

#[tokio::test]
async fn what_changes_after_the_approval_does_not_leave() {
    let b = banc(false);
    b.depot().await;
    let (distant, adresse) = b.distant("sha1");
    let envoi = b
        .salle
        .preparer_envoi(&LOCALE, Some(&adresse))
        .await
        .unwrap();
    b.ecrire("a.txt", "deux\n");
    b.commiter("Glissé après coup", &["a.txt"]).await.unwrap();
    assert_eq!(
        b.salle.envoyer(&LOCALE, &envoi).await.unwrap_err(),
        "« main » a changé entre-temps : recommence."
    );
    assert_eq!(b.git_dans(&distant, &["for-each-ref"]), "");
}

#[tokio::test]
async fn an_address_written_by_an_agent_is_checked() {
    let b = banc(false);
    b.depot().await;
    let refuse = |a: &'static str| {
        b.git(&["config", "remote.origin.url", a]);
        b.salle.preparer_envoi(&REGLE, None)
    };
    for a in [
        "ext::sh -c touch% x",
        "/tmp/depot",
        "--receive-pack=x",
        "http://n:j@hote/a",
    ] {
        let e = refuse(a).await.unwrap_err();
        assert!(e.starts_with("Binome ne pousse pas vers « "), "{e}");
        assert!(!e.contains("n:j"));
    }
    // Un transport que la règle n'admet pas ne passe pas non plus dans Git.
    let (_, adresse) = b.distant("sha1");
    let detournee = Regle {
        admise: |_| true,
        protocoles: REGLE.protocoles,
    };
    let envoi = b
        .salle
        .preparer_envoi(&detournee, Some(&adresse))
        .await
        .unwrap();
    let e = b.salle.envoyer(&detournee, &envoi).await.unwrap_err();
    assert!(e.contains("transport 'file' not allowed"), "{e}");

    // L'adresse montrée, sans son jeton, ne remplace pas la vraie.
    let vraie = "https://nom:jeton@hote/a";
    b.git(&["config", "remote.origin.url", vraie]);
    let montree = b.etat().await["distant"]["adresse"].clone();
    assert_eq!(montree, "https://***@hote/a");
    let envoi = b
        .salle
        .preparer_envoi(&REGLE, montree.as_str())
        .await
        .unwrap();
    let attendu = b.salle.preparer_envoi(&REGLE, None).await.unwrap();
    assert_eq!(envoi, attendu);
    assert_eq!(envoi.vers(), "https://***@hote/a");
    let autre = b
        .salle
        .preparer_envoi(&REGLE, Some("git@hote:b"))
        .await
        .unwrap();
    assert_eq!(autre.vers(), "git@hote:b");
    // Un champ laissé vide n'est pas une adresse.
    let vide = b.salle.preparer_envoi(&REGLE, Some("  ")).await.unwrap();
    assert_eq!(vide, attendu);
}

// --- Récupérer ----------------------------------------------------------------------

#[tokio::test]
async fn commits_come_back_in_a_straight_line_only() {
    for (conteneur, format) in [(false, "sha1"), (true, "sha1"), (true, "sha256")] {
        let b = banc(conteneur);
        b.identite();
        let (_, adresse) = b.distant(format);
        b.git(&[
            "init",
            "-q",
            "-b",
            "main",
            &format!("--object-format={format}"),
        ]);
        assert_eq!(
            b.recuperer(true).await.unwrap_err(),
            "Ce dépôt n'a encore aucun commit : fais-en un avant de récupérer."
        );
        b.ecrire("a.txt", "un\n");
        b.commiter("Un", &["a.txt"]).await.unwrap();
        assert_eq!(
            b.recuperer(true).await.unwrap_err(),
            super::pousser::SANS_ADRESSE
        );
        b.pousser(Some(&adresse)).await.unwrap();
        assert_eq!(b.recuperer(true).await.unwrap(), (0, 0));

        let neuf = b.quelqu_un_pousse(&adresse, &[("b.txt", "b\n"), ("a.txt", "deux\n")]);
        // Regarder ne touche pas aux fichiers, mais compte.
        assert_eq!(b.recuperer(false).await.unwrap(), (0, 2));
        assert!(!b.travail.join("b.txt").exists());
        let vu = b.etat().await;
        assert_eq!((&vu["avance"], &vu["retard"]), (&json!(0), &json!(2)));
        assert_eq!(b.recuperer(true).await.unwrap(), (0, 2));
        assert_eq!(b.git(&["rev-parse", "HEAD"]), neuf);
        let lu = |nom: &str| std::fs::read_to_string(b.travail.join(nom)).unwrap();
        assert_eq!((lu("a.txt"), lu("b.txt")), ("deux\n".into(), "b\n".into()));
        let apres = b.etat().await;
        assert_eq!(
            (&apres["retard"], &apres["fichiers"]),
            (&json!(0), &json!([]))
        );
        b.git(&["fsck", "--strict"]);
        let nu = dossier_nu(b.etat.store(), &b.salle.id);
        assert_eq!(
            std::fs::read_dir(&nu).unwrap().count(),
            1,
            "aucun paquet ne traîne"
        );

        // Un commit d'ici que le distant n'a pas : rien à récupérer.
        b.ecrire("c.txt", "c");
        b.commiter("Trois", &["c.txt"]).await.unwrap();
        assert_eq!(b.recuperer(true).await.unwrap(), (1, 0));
        // Chacun de son côté : tout se sait, rien ne bouge.
        let ici = b.git(&["rev-parse", "HEAD"]);
        let la = b.quelqu_un_pousse(&adresse, &[("d.txt", "d")]);
        assert_eq!(b.recuperer(true).await.unwrap(), (1, 1));
        assert_eq!(b.git(&["rev-parse", "HEAD"]), ici);
        assert_eq!(b.git(&["rev-parse", "origin/main"]), la);
        let etat = b.etat().await;
        assert_eq!((&etat["avance"], &etat["retard"]), (&json!(1), &json!(1)));
        // L'agent à qui on la confie peut fusionner sans réseau.
        b.git(&["merge", "-q", "-m", "Fusion", "origin/main"]);
        assert_eq!(b.recuperer(true).await.unwrap(), (2, 0));
    }
}

#[tokio::test]
async fn the_human_looks_then_pulls() {
    let b = banc(false);
    b.depot().await;
    let (_, adresse) = b.distant("sha1");
    b.pousser(Some(&adresse)).await.unwrap();
    let neuf = b.quelqu_un_pousse(&adresse, &[("b", "b"), ("c", "c")]);
    let ici = || b.git(&["rev-parse", "HEAD"]);
    let geste = |regarder| b.salle.retirer_a_la_main(&LOCALE, regarder);
    assert_eq!(geste(true).await, Ok(2));
    assert_ne!(ici(), neuf);
    assert_eq!(geste(false).await, Ok(2));
    assert_eq!(ici(), neuf);
    assert_eq!(geste(false).await, Ok(0));
    // Chacun de son côté : regarder compte, avancer dit pourquoi non.
    b.ecrire("a.txt", "x");
    b.commiter("Ici", &["a.txt"]).await.unwrap();
    b.quelqu_un_pousse(&adresse, &[("d", "d")]);
    assert_eq!(geste(true).await, Ok(1));
    let e = geste(false).await.unwrap_err();
    assert!(e.contains("1 commit ici, 1 commit là-bas"), "{e}");
}

#[tokio::test]
async fn git_reaches_a_remote_with_the_access_of_the_human_only() {
    let b = banc(false);
    let texte = "[core]\n\tsshCommand = ssh -i cle\n";
    std::fs::write(b.chemin("home/.gitconfig"), texte).unwrap();
    let env = super::pousser::acces(&b.salle.chat().git_du_pc(), &REGLE).await;
    let noms: Vec<_> = env.iter().map(|(n, _)| *n).collect();
    assert_eq!(noms, ["GIT_ALLOW_PROTOCOL", "GIT_SSH_COMMAND"]);
    assert_eq!(env[0].1, "https:ssh");
    assert!(env[1].1.ends_with(" -oBatchMode=yes"), "{env:?}");
}

#[tokio::test]
async fn nothing_uncommitted_is_ever_overwritten() {
    let b = banc(false);
    b.depot().await;
    b.ecrire(".gitignore", "secret\n");
    b.commiter("Écarter", &[".gitignore"]).await.unwrap();
    let (_, adresse) = b.distant("sha1");
    b.pousser(Some(&adresse)).await.unwrap();
    b.quelqu_un_pousse(
        &adresse,
        &[("a.txt", "deux\n"), ("neuf", "n"), ("secret", "du distant")],
    );
    // Même si le dépôt demande à Git de ranger puis de remettre.
    b.git(&["config", "merge.autostash", "true"]);
    let avant = b.git(&["rev-parse", "HEAD"]);
    for (nom, texte) in [("a.txt", "à moi"), ("neuf", "à moi"), ("secret", "à moi")] {
        b.ecrire(nom, texte);
        let e = b.recuperer(true).await.unwrap_err();
        assert!(
            e.starts_with(&format!(
                "Récupérer écraserait ce que tu n'as pas encore commité : {nom}."
            )),
            "{nom} : {e}"
        );
        assert_eq!(std::fs::read_to_string(b.travail.join(nom)).unwrap(), texte);
        assert_eq!(b.git(&["rev-parse", "HEAD"]), avant);
        assert_eq!(b.git(&["stash", "list"]), "");
        // Remis comme avant pour le suivant.
        match nom {
            "a.txt" => b.ecrire(nom, "un\n"),
            _ => std::fs::remove_file(b.travail.join(nom)).unwrap(),
        }
    }
    // Un changement que rien ne touche reste.
    b.ecrire("autre", "à moi");
    assert_eq!(b.recuperer(true).await.unwrap(), (0, 3));
    assert_eq!(genres(&b.etat().await), paires(&[("autre", "cree")]));
}

#[tokio::test]
async fn a_pull_follows_the_branch_it_tracks() {
    let b = banc(false);
    b.depot().await;
    let (_, adresse) = b.distant("sha1");
    b.pousser(Some(&adresse)).await.unwrap();
    // Une branche d'ici qui suit « main » de là-bas.
    b.git(&["switch", "-q", "-c", "mienne", "--track", "origin/main"]);
    let neuf = b.quelqu_un_pousse(&adresse, &[("b", "b")]);
    assert_eq!(b.recuperer(true).await.unwrap(), (0, 1));
    assert_eq!(b.git(&["rev-parse", "mienne"]), neuf);
    // Une branche qui ne suit rien cherche la sienne, et la suit ensuite.
    b.salle.changer_branche("seule", true).await.unwrap();
    assert_eq!(
        b.recuperer(true).await.unwrap_err(),
        "Le distant n'a pas de branche « seule » : pousse-la d'abord."
    );
    b.git_dans(&b.chemin("clone"), &["push", "-q", "origin", "HEAD:seule"]);
    assert_eq!(b.recuperer(false).await.unwrap(), (0, 0));
    assert_eq!(b.git(&["config", "branch.seule.merge"]), "refs/heads/seule");
    // La branche a changé depuis la demande : rien n'avance.
    let source = b.salle.preparer_retrait(&LOCALE).await.unwrap();
    assert_eq!(b.etat().await["suivie"], "origin/seule");
    b.salle.changer_branche("mienne", false).await.unwrap();
    assert_eq!(b.etat().await["suivie"], "origin/main");
    assert_eq!(
        b.salle.recuperer(&LOCALE, &source, true).await.unwrap_err(),
        "Le dépôt n'est plus sur « seule » : récupère de nouveau."
    );
    b.git(&["switch", "-q", "--detach"]);
    let e = b.recuperer(true).await.unwrap_err();
    assert!(e.starts_with("Le dépôt n'est sur aucune branche"), "{e}");
}

#[tokio::test]
async fn a_pull_reads_only_from_an_admitted_address() {
    let b = banc(false);
    b.depot().await;
    b.git(&["remote", "add", "origin", "ext::sh -c 'touch /tmp/x'"]);
    b.git(&["config", "remote.origin.pushurl", "https://hote/a"]);
    let e = b.salle.preparer_retrait(&REGLE).await.unwrap_err();
    assert!(
        e.starts_with("Binome ne récupère pas depuis « ext::sh"),
        "{e}"
    );
    b.regler(|p| p.archived = true);
    assert_eq!(
        b.salle.preparer_retrait(&REGLE).await.unwrap_err(),
        "Le projet est archivé : son dépôt Git ne change plus."
    );
}

#[tokio::test]
async fn an_agent_pulls_once_the_human_agrees() {
    let b = banc(false);
    b.depot().await;
    let (_, adresse) = b.distant("sha1");
    b.pousser(Some(&adresse)).await.unwrap();
    let neuf = b.quelqu_un_pousse(&adresse, &[("b", "b")]);
    let a1 = inst("a1");
    let outil = || outils::recuperer(&b.salle, &a1, &LOCALE);
    let (carte, rendu) = valider(&b, "refuser", outil()).await;
    assert_eq!(
        (&carte["kind"], &carte["title"]),
        (&json!("pull"), &json!("Récupérer « main »"))
    );
    assert!(
        carte["detail"]
            .as_str()
            .unwrap()
            .starts_with(&format!("Depuis {adresse}\n"))
    );
    assert_eq!(
        rendu.unwrap_err(),
        "L'humain a refusé : Récupérer « main »."
    );
    // Avant l'accord, rien n'est demandé au distant.
    assert_eq!(b.etat().await["retard"], 0);

    let (_, rendu) = valider(&b, "autoriser", outil()).await;
    assert_eq!(
        rendu.unwrap(),
        "1 commit de plus : « main » est au niveau du distant."
    );
    assert_eq!(b.git(&["rev-parse", "HEAD"]), neuf);
    let (_, rendu) = valider(&b, "autoriser", outil()).await;
    assert_eq!(rendu.unwrap(), "Rien à récupérer : « main » est à jour.");
    b.ecrire("a.txt", "x");
    b.commiter("Ici", &["a.txt"]).await.unwrap();
    b.quelqu_un_pousse(&adresse, &[("c", "c")]);
    let (_, rendu) = valider(&b, "autoriser", outil()).await;
    let e = rendu.unwrap_err();
    assert!(e.contains("1 commit ici, 1 commit là-bas"), "{e}");
    assert!(e.contains("git merge origin/main"), "{e}");
}

// --- Les agents -------------------------------------------------------------------

/// Appelle `outil` et répond `choix` à la carte de validation ; la carte et le
/// résultat.
async fn valider(
    b: &Banc,
    choix: &str,
    outil: impl Future<Output = Result<String, String>>,
) -> (Value, Result<String, String>) {
    let mut recu = b.salle.chat().subscribe().0;
    let repondre = async {
        loop {
            let Message::Text(t) = recu.recv().await.unwrap().msg else {
                continue;
            };
            let v: Value = serde_json::from_str(&t).unwrap();
            if v["type"] == "permission" {
                let id = v["requestId"].as_str().unwrap();
                b.salle.chat().permit("Humain", id, Some(choix.into()));
                return v;
            }
        }
    };
    let fin = Duration::from_secs(30);
    let (rendu, carte) = tokio::time::timeout(fin, async { tokio::join!(outil, repondre) })
        .await
        .unwrap();
    (carte, rendu)
}

#[tokio::test]
async fn an_agent_commits_what_the_human_has_read() {
    let b = banc(false);
    let message = json!({ "message": "Titre\n\nDétail" });
    let e = outils::commiter(&b.salle, &inst("a1"), &message)
        .await
        .unwrap_err();
    assert!(e.starts_with(ABSENT) && e.contains("carte Code"), "{e}");
    b.depot().await;
    let refuse = async |v: Value| {
        outils::commiter(&b.salle, &inst("a1"), &v)
            .await
            .unwrap_err()
    };
    assert_eq!(
        refuse(message.clone()).await,
        "Rien à commiter : aucun fichier n'a changé."
    );
    assert_eq!(
        refuse(json!({ "message": " " })).await,
        "Le message du commit est vide."
    );
    assert!(refuse(json!({})).await.contains("« message »"));
    let faux = json!({ "message": "x", "fichiers": "a.txt" });
    assert!(refuse(faux).await.contains("« fichiers »"));
    b.ecrire("a.txt", "deux\n");
    b.ecrire("b.txt", "b");
    let inconnu = json!({ "message": "x", "fichiers": ["c"] });
    assert!(refuse(inconnu).await.contains("« c »"));

    // Refusé : rien ne bouge.
    let tete = b.git(&["rev-parse", "HEAD"]);
    let (carte, rendu) = valider(
        &b,
        "refuser",
        outils::commiter(&b.salle, &inst("a1"), &message),
    )
    .await;
    assert_eq!(carte["kind"], "commit");
    assert_eq!(carte["title"], "Commiter 2 fichiers sur « main »");
    assert_eq!(
        carte["detail"],
        "Titre\n\nDétail\n\na.txt (modifié)\nb.txt (créé)"
    );
    assert_eq!(
        rendu.unwrap_err(),
        "L'humain a refusé : Commiter 2 fichiers sur « main »."
    );
    assert_eq!(b.git(&["rev-parse", "HEAD"]), tete);

    // Accordé : ces fichiers-là, l'humain auteur, l'agent co-auteur.
    let un = json!({ "message": "Titre\n\nDétail", "fichiers": ["./b.txt"] });
    let (carte, rendu) = valider(
        &b,
        "autoriser",
        outils::commiter(&b.salle, &inst("a1"), &un),
    )
    .await;
    assert_eq!(carte["title"], "Commiter 1 fichier sur « main »");
    let id = b.git(&["rev-parse", "HEAD"]);
    assert_eq!(
        rendu.unwrap(),
        format!("Commit {} sur « main » : 1 fichier.", &id[..7])
    );
    assert_eq!(
        b.git(&["log", "-1", "--format=%an%n%B"]),
        "Ada L.\nTitre\n\nDétail\n\nCo-authored-by: Ada la machine <agent@binome.local>"
    );
    assert_eq!(genres(&b.etat().await), paires(&[("a.txt", "modifie")]));
}

#[tokio::test]
async fn an_agent_pushes_what_the_human_has_read() {
    let b = banc(false);
    b.depot().await;
    let (distant, adresse) = b.distant("sha1");
    let e = outils::pousser(&b.salle, &inst("a1"), &LOCALE, outils::PATIENCE)
        .await
        .unwrap_err();
    assert_eq!(e, super::pousser::SANS_ADRESSE);
    b.git(&["remote", "add", "origin", &adresse]);
    let id = b.git(&["rev-parse", "HEAD"]);

    let (carte, rendu) = valider(
        &b,
        "refuser",
        outils::pousser(&b.salle, &inst("a1"), &LOCALE, outils::PATIENCE),
    )
    .await;
    assert_eq!(
        (&carte["kind"], &carte["title"]),
        (&json!("push"), &json!("Pousser « main »"))
    );
    let detail = format!("Vers {adresse}\n1 commit :\n{} Premier", &id[..7]);
    assert_eq!(carte["detail"], detail);
    assert!(rendu.is_err());
    assert_eq!(b.git_dans(&distant, &["for-each-ref"]), "");

    let (_, rendu) = valider(
        &b,
        "autoriser",
        outils::pousser(&b.salle, &inst("a1"), &LOCALE, outils::PATIENCE),
    )
    .await;
    assert_eq!(
        rendu.unwrap(),
        format!("« main » est poussée vers {adresse}.")
    );
    assert_eq!(b.git_dans(&distant, &["rev-parse", "main"]), id);
    // Plus rien à pousser : on ne dérange pas l'humain.
    let rien = outils::pousser(&b.salle, &inst("a1"), &LOCALE, outils::PATIENCE)
        .await
        .unwrap();
    assert_eq!(rien, "Rien à pousser : le distant a déjà « main ».");
}

#[tokio::test]
async fn a_long_card_is_cut_and_counts_the_rest() {
    let b = banc(false);
    b.depot().await;
    (0..102).for_each(|n| b.ecrire(format!("f{n:03}"), ""));
    let tout = json!({ "message": "x" });
    let (carte, _) = valider(
        &b,
        "refuser",
        outils::commiter(&b.salle, &inst("a1"), &tout),
    )
    .await;
    let detail = carte["detail"].as_str().unwrap();
    assert!(
        detail.ends_with("\nf099 (créé)\n… et 2 de plus"),
        "{detail}"
    );
    b.commiter("f", &["f000"]).await.unwrap();
    b.git(&["mv", "a.txt", "z"]);
    let z = json!({ "message": "x", "fichiers": ["z"] });
    let (carte, _) = valider(&b, "refuser", outils::commiter(&b.salle, &inst("a1"), &z)).await;
    assert_eq!(carte["detail"], "x\n\nz (renommé, avant : a.txt)");
}

// --- Le projet ----------------------------------------------------------------------

#[tokio::test]
async fn an_archived_project_is_read_but_not_written() {
    let b = banc(false);
    b.depot().await;
    b.ecrire("a.txt", "deux\n");
    let envoi = b.salle.preparer_envoi(&LOCALE, Some("/x")).await.unwrap();
    b.regler(|p| p.archived = true);
    let refus = "Le projet est archivé : son dépôt Git ne change plus.";
    assert_eq!(b.commiter("x", &["a.txt"]).await.unwrap_err(), refus);
    assert_eq!(b.salle.creer_depot().await.unwrap_err(), refus);
    assert_eq!(b.salle.changer_branche("x", true).await.unwrap_err(), refus);
    assert_eq!(b.pousser(Some("/x")).await.unwrap_err(), refus);
    assert_eq!(b.salle.envoyer(&LOCALE, &envoi).await.unwrap_err(), refus);
    let etat = b.etat().await;
    assert_eq!(etat["etat"], "pret");
    assert_eq!(genres(&etat), paires(&[("a.txt", "modifie")]));
}

#[tokio::test]
async fn the_interface_hears_of_each_change() {
    let b = banc(false);
    b.identite();
    let mut recu = b.salle.chat().subscribe().0;
    let mut annonces = || {
        std::iter::from_fn(|| recu.try_recv().ok())
            .filter_map(|m| match m.msg {
                Message::Text(t) => serde_json::from_str::<Value>(&t).ok(),
                _ => None,
            })
            .filter(|v| v["type"] == "code")
            .collect::<Vec<_>>()
    };
    b.salle.creer_depot().await.unwrap();
    assert_eq!(
        annonces(),
        [json!({
            "type": "code", "fichiers": [], "versions": false, "git": true, "propositions": false
        })]
    );
    b.ecrire("a.txt", "un");
    b.commiter("x", &["a.txt"]).await.unwrap();
    assert_eq!(annonces().len(), 1);
    b.salle.changer_branche("b", true).await.unwrap();
    assert_eq!(annonces().len(), 1);
    let (_, adresse) = b.distant("sha1");
    b.pousser(Some(&adresse)).await.unwrap();
    assert_eq!(annonces().len(), 1);
    b.etat().await;
    assert_eq!(annonces().len(), 0, "lire ne change rien");
}

/// Un flux « avant l'envoi » d'une seule étape, en service.
fn garde(b: &Banc, etape: serde_json::Value) {
    quand(b, "avant_push", etape);
}

fn quand(b: &Banc, genre: &str, etape: serde_json::Value) {
    let flux = binome_flux::Flux::lire(&json!({
        "nom": "Garde",
        "noeuds": [
            { "nom": "Départ", "sorte": "depart", "params": { "declencheurs": [{ "genre": genre }] } },
            etape,
        ],
        "liens": [{ "de": "Départ", "vers": etape["nom"] }],
    }))
    .unwrap();
    let humain = binome_core::Actor {
        id: "h".into(),
        name: "Maître".into(),
        kind: binome_core::ActorKind::Human,
    };
    b.salle
        .edit(&humain, "flux", |d| binome_flux::doc::creer(d, &flux))
        .unwrap();
}

#[tokio::test]
async fn flows_judge_what_leaves_before_the_human() {
    let b = banc(false);
    b.depot().await;
    let (distant, adresse) = b.distant("sha1");
    b.pousser(Some(&adresse)).await.unwrap();
    b.ecrire("a.txt", "deux\n");
    b.ecrire("é b.txt", "neuf\n");
    let id = b.commiter("Deux", &["a.txt", "é b.txt"]).await.unwrap();
    let envoi = b.salle.preparer_envoi(&LOCALE, None).await.unwrap();
    // Sans flux, rien ne se lit et rien ne s'attend.
    assert!(!b.salle.envoi_relu());
    b.salle.relire_envoi(None, &envoi).await.unwrap();

    let sortie = "{{ entree.depot }}|{{ entree.distant }}|{{ entree.branche }}|{{ entree.commits }}|{{ entree.fichiers }}|{{ entree.agent }}|{{ entree.diff }}";
    garde(
        &b,
        json!({ "nom": "Non", "sorte": "resultat", "params": { "refus": true, "valeur": sortie } }),
    );
    assert!(b.salle.envoi_relu());
    let avis = b.salle.relire_envoi(None, &envoi);
    let avis = tokio::time::timeout(Duration::from_secs(10), avis).await;
    let e = avis.expect("pas d'avis").unwrap_err();
    assert!(
        e.starts_with("Le flux « Garde » refuse cet envoi. .|origin|main|"),
        "{e}"
    );
    let fichiers = e.split('|').nth(4).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(fichiers).unwrap(),
        json!(["a.txt", "é b.txt"])
    );
    for attendu in [
        format!("{id} Deux").as_str(),
        "a.txt",
        "é b.txt",
        "+deux",
        "-un",
        "+neuf",
    ] {
        assert!(e.contains(attendu), "{attendu} : {e}");
    }
    assert!(!e.contains("Premier"), "déjà poussé : {e}");

    // Un agent n'arrive pas jusqu'à l'humain, et rien ne part.
    let avant = b.git_dans(&distant, &["rev-parse", "main"]);
    let e = outils::pousser(&b.salle, &inst("a2"), &LOCALE, outils::PATIENCE)
        .await
        .unwrap_err();
    assert!(e.contains("|Bob|"), "{e}");
    assert_eq!(b.git_dans(&distant, &["rev-parse", "main"]), avant);
}

/// Les récits des exécutions finies, la plus récente d'abord, dès qu'il y en a
/// `n` ; et pas une de plus après un moment.
async fn finies(b: &Banc, n: usize) -> Vec<Value> {
    let lire = || -> Vec<Value> {
        let recits = b.salle.recits_flux(None, 50).into_iter();
        recits.map(|r| serde_json::to_value(r).unwrap()).collect()
    };
    for _ in 0..400 {
        if lire().iter().filter(|r| r.get("duree").is_some()).count() >= n {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(700)).await;
    let l = lire();
    assert_eq!(l.len(), n, "{l:?}");
    l
}

#[tokio::test]
async fn a_commit_starts_the_flows_that_wait_for_it() {
    let b = banc(false);
    b.depot().await;
    let dit = "{{ entree.agent }}|{{ entree.auteur }}|{{ entree.commit }}|{{ entree.titre }}|{{ entree.message }}|{{ entree.branche }}|{{ entree.fichiers }}|{{ entree.diff }}";
    let etape = json!({ "nom": "Dit", "sorte": "resultat", "params": { "valeur": dit } });
    quand(&b, "apres_commit", etape);
    // Le temps que la salle guette : le premier commit, d'avant, ne compte pas.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let sortie = |r: &Value| r["sortie"].as_str().unwrap().to_string();

    // L'humain, puis un agent, depuis Binome : une fois chacun.
    b.ecrire("a.txt", "deux\n");
    let id = b.commiter("Deux\n\nDétail", &["a.txt"]).await.unwrap();
    let l = finies(&b, 1).await;
    assert_eq!(
        l[0]["origine"],
        json!({ "genre": "apres_commit", "nom": "Deux" })
    );
    let s = sortie(&l[0]);
    let court = b.git(&["rev-parse", "--short", &id]);
    let debut = format!("|Ada L.|{court}|Deux|Deux\n\nDétail|main|");
    assert!(s.starts_with(&debut), "{s}");
    assert!(s.contains("a.txt") && s.contains("-un\n+deux"), "{s}");
    b.ecrire("b.txt", "b\n");
    let agent = json!({ "message": "Trois" });
    let (_, rendu) = valider(
        &b,
        "autoriser",
        outils::commiter(&b.salle, &inst("a2"), &agent),
    )
    .await;
    rendu.unwrap();
    assert!(sortie(&finies(&b, 2).await[0]).starts_with("Bob|Ada L.|"));

    // Ce que le flux qui vient de finir a sans doute fait, ou qu'un agent fait
    // pour un flux, ne lance rien.
    b.git(&["commit", "-q", "--allow-empty", "-m", "Écho"]);
    let sien = format!("{}x", crate::chat::flux::PREFIXE);
    b.salle.apres_commit(&id, Some(&inst(&sien)));
    finies(&b, 2).await;

    // Ailleurs : dans un terminal, le dernier d'une rafale.
    tokio::time::sleep(Duration::from_secs(4)).await;
    b.git(&["commit", "-q", "--allow-empty", "-m", "Quatre"]);
    b.git(&["commit", "-q", "--allow-empty", "-m", "Cinq"]);
    let l = finies(&b, 3).await;
    assert!(sortie(&l[0]).starts_with("|Autre|"), "{l:?}");
    assert_eq!(l[0]["origine"]["nom"], "Cinq");
    // Changer de branche n'est pas un commit.
    tokio::time::sleep(Duration::from_secs(4)).await;
    b.git(&["checkout", "-q", "-b", "autre"]);
    finies(&b, 3).await;
}

#[tokio::test]
async fn a_repository_born_later_is_watched_too_and_a_broken_one_says_why() {
    let b = banc(false);
    b.identite();
    let etape =
        json!({ "nom": "Dit", "sorte": "resultat", "params": { "valeur": "{{ entree.titre }}" } });
    quand(&b, "apres_commit", etape);
    tokio::time::sleep(Duration::from_millis(600)).await;
    b.git(&["init", "-q", "-b", "main"]);
    tokio::time::sleep(Duration::from_millis(600)).await;
    b.git(&["commit", "-q", "--allow-empty", "-m", "Premier"]);
    assert_eq!(finies(&b, 1).await[0]["sortie"], "Premier");
    // Un commit que Git ne connaît pas : dit dans le fil, rien ne part.
    b.salle.apres_commit(&"d".repeat(40), None);
    for _ in 0..200 {
        if fil(&b).contains("ne sont pas partis") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(fil(&b).contains("« après un commit » ne sont pas partis"));
    finies(&b, 1).await;
}

/// Le fil du projet, en JSON.
fn fil(b: &Banc) -> String {
    serde_json::to_string(&b.salle.chat().history()).unwrap()
}

#[tokio::test]
async fn an_agent_does_not_wait_for_a_long_review() {
    let b = banc(false);
    b.depot().await;
    let (distant, adresse) = b.distant("sha1");
    b.pousser(Some(&adresse)).await.unwrap();
    b.ecrire("a.txt", "deux\n");
    let id = b.commiter("Deux", &["a.txt"]).await.unwrap();
    let feu = b.chemin("feu");
    let code = format!("while [ ! -e '{}' ]; do sleep 0.05; done", feu.display());
    garde(
        &b,
        json!({ "nom": "Relit", "sorte": "script", "params": { "langage": "shell", "code": code } }),
    );
    let court = Duration::from_millis(100);
    let a1 = inst("a1");
    let envoi = outils::pousser(&b.salle, &a1, &LOCALE, court);
    let dit = tokio::time::timeout(Duration::from_secs(20), envoi)
        .await
        .expect("l'agent n'attend pas")
        .unwrap();
    assert!(
        dit.starts_with("Des flux de travail relisent « main »"),
        "{dit}"
    );
    assert_eq!(
        outils::pousser(&b.salle, &inst("a1"), &LOCALE, court)
            .await
            .unwrap_err(),
        "Des flux relisent déjà ton envoi précédent : attends leur réponse."
    );
    // La relecture finie, l'humain est consulté, puis l'agent prévenu.
    let fin = async {
        std::fs::write(&feu, "").unwrap();
        for _ in 0..400 {
            if fil(&b).contains("est poussée vers") {
                return Ok("prévenu".to_string());
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        Err(fil(&b))
    };
    let (_, rendu) = valider(&b, "autoriser", fin).await;
    assert_eq!(rendu.unwrap(), "prévenu");
    assert_eq!(b.git_dans(&distant, &["rev-parse", "main"]), id);
}

#[test]
fn a_content_cut_short_is_not_shown() {
    let lu = |code: i32, coupee: bool| {
        blob(Some(&Sortie {
            code,
            coupee,
            sortie: "a".into(),
            erreur: String::new(),
        }))
    };
    assert_eq!(lu(0, false), Contenu::Texte("a".into()));
    assert_eq!(lu(0, true), Contenu::Illisible);
    assert_eq!(lu(1, false), Contenu::Absent);
    assert_eq!(blob(None), Contenu::Absent);
}

#[tokio::test]
async fn the_branch_of_a_request_comes_into_the_project() {
    for conteneur in [false, true] {
        let b = banc(conteneur);
        b.depot().await;
        let (_, adresse) = b.distant("sha1");
        b.pousser(Some(&adresse)).await.unwrap();
        // Quelqu'un d'autre ouvre une demande, sur une branche à lui.
        let clone = b.chemin("demande");
        let autre = |args: &[&str]| b.git_dans(&clone, args);
        let nom = clone.to_str().unwrap();
        b.git_dans(b.dir.path(), &["clone", "-q", &adresse, nom]);
        autre(&["switch", "-qc", "feat/x"]);
        let ajouter = |f: &str| {
            std::fs::write(clone.join(f), f).unwrap();
            autre(&["add", "."]);
            autre(&["commit", "-qm", f]);
            autre(&["push", "-q", "origin", "feat/x"]);
        };
        ajouter("b.txt");

        // Ce qui n'est pas commité reste là.
        b.ecrire("brouillon.txt", "à moi");
        b.salle.aller_sur(&LOCALE, "feat/x").await.unwrap();
        let etat = b.etat().await;
        assert_eq!(
            (&etat["branche"], &etat["suivie"], &etat["retard"]),
            (&json!("feat/x"), &json!("origin/feat/x"), &json!(0))
        );
        assert!(b.travail.join("b.txt").exists() && b.travail.join("brouillon.txt").exists());
        let suit = ["config", "--get", "branch.feat/x.remote"];
        assert_eq!(b.git_dans(&b.travail, &suit).trim(), "origin");

        // Plus tard, elle a avancé : la branche d'ici la rattrape.
        b.salle.changer_branche("main", false).await.unwrap();
        assert!(!b.travail.join("b.txt").exists());
        ajouter("c.txt");
        b.salle.aller_sur(&LOCALE, "feat/x").await.unwrap();
        assert!(b.travail.join("c.txt").exists());
        ajouter("d.txt");
        b.salle.aller_sur(&LOCALE, "feat/x").await.unwrap();
        assert!(b.travail.join("d.txt").exists(), "déjà dessus");

        // Une autre se lit sans y aller : de quoi la fusionner sans réseau.
        autre(&["push", "-q", "origin", "feat/x:refs/heads/lue"]);
        b.salle.rapporter(&LOCALE, "lue").await.unwrap();
        assert_eq!(b.etat().await["branche"], "feat/x");
        let d = b.travail.clone();
        b.git_dans(
            &d,
            &["rev-parse", "--verify", "-q", "refs/remotes/origin/lue"],
        );
        assert!(b.salle.rapporter(&LOCALE, "../x").await.is_err());

        // Un fichier d'ici serait écrasé : rien ne bouge.
        b.salle.changer_branche("main", false).await.unwrap();
        autre(&["switch", "-qc", "feat/y"]);
        std::fs::write(clone.join("brouillon.txt"), "à elle").unwrap();
        autre(&["add", "."]);
        autre(&["commit", "-qm", "y"]);
        autre(&["push", "-q", "origin", "feat/y"]);
        assert!(b.salle.aller_sur(&LOCALE, "feat/y").await.is_err());
        assert_eq!(b.etat().await["branche"], "main");

        let absente = b.salle.aller_sur(&LOCALE, "nulle").await.unwrap_err();
        assert!(absente.contains("pas de branche « nulle »"), "{absente}");
        let faux = b.salle.aller_sur(&LOCALE, "-x").await.unwrap_err();
        assert_eq!(faux, "« -x » n'est pas un nom de branche.");
        assert_eq!(b.etat().await["branche"], "main");
    }
}

#[tokio::test]
async fn the_linked_access_serves_github_over_https_only() {
    let b = banc(false);
    let pc = b.salle.chat().git_du_pc();
    let a_le_jeton = async |adresse: &str| {
        let env = b.salle.acces_vers(&pc, &LOCALE, adresse).await;
        assert!(env.iter().any(|(k, _)| *k == "GIT_ALLOW_PROTOCOL"));
        env.contains(&("BINOME_GITHUB_JETON", "jeton-relie".into()))
    };
    let memoire = binome_store::coffre::TrousseauMemoire::default();
    b.etat.set_vault(Arc::new(memoire));
    assert!(!a_le_jeton("https://github.com/a/b").await, "rien de relié");
    let c = crate::connexions::Connexion {
        acces: "jeton-relie".into(),
        ..Default::default()
    };
    crate::connexions::poser(b.etat.coffre(), "github", &c)
        .await
        .unwrap();
    assert!(a_le_jeton("https://github.com/a/b").await);
    assert!(!a_le_jeton("git@github.com:a/b").await);
    assert!(!a_le_jeton("https://exemple.fr/a/b").await);
}
