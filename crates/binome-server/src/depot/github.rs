//! Ce que Git apporte aux demandes de fusion (voir `docs/code.md`, § 7) : le
//! dépôt GitHub derrière une adresse, l'accès que le PC a déjà, et la branche
//! d'une demande amenée dans le projet.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use binome_agents::detect;
use binome_langue::tr;
use regex::Regex;

use super::lancer::{Commande, Pc, SORTIE_MAX, executer};
use super::recuperer::Source;
use super::{Regle, Room, adresse, annoncer_git, lire, reussie};
use crate::connexions;

/// Le PC a un délai pour donner son accès, et le trousseau pour s'ouvrir.
const DELAI_ACCES: Duration = Duration::from_secs(20);

/// Le propriétaire et le nom d'un dépôt de github.com, d'après son adresse.
pub(crate) fn depot_github(adresse: &str) -> Option<(String, String)> {
    static FORMES: OnceLock<Regex> = OnceLock::new();
    let formes = FORMES.get_or_init(|| {
        Regex::new(concat!(
            r"^(?i:https://(?:[^/@]+@)?(?:www\.)?github\.com/",
            r"|(?:[^/@:]+@)?github\.com:",
            r"|ssh://(?:[^/@]+@)?(?:ssh\.)?github\.com(?::\d+)?/)",
            r"/?([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(?:\.git)?/?$"
        ))
        .expect("les formes sont une expression valide")
    });
    let c = formes.captures(adresse)?;
    let (proprietaire, nom) = (&c[1], &c[2]);
    (nom_valide(proprietaire) && nom_valide(nom)).then(|| (proprietaire.into(), nom.into()))
}

/// Le nom d'un compte ou d'un dépôt, sans rien qui change une adresse.
pub(crate) fn nom_valide(nom: &str) -> bool {
    let permis = |b: u8| b.is_ascii_alphanumeric() || b"_.-".contains(&b);
    (1..=100).contains(&nom.len()) && nom.bytes().all(permis) && nom != "." && nom != ".."
}

/// L'accès à GitHub que ce PC a déjà : celui de `gh`, sinon celui que Git a
/// retenu. `None` : il n'en a pas.
pub(crate) async fn jeton_du_pc(dossiers: &[PathBuf], home: Option<PathBuf>) -> Option<String> {
    if let Some(gh) = detect::find_command("gh", dossiers) {
        let mut c = tokio::process::Command::new(gh);
        if let Some(home) = &home {
            c.env("HOME", home);
        }
        c.args(["auth", "token", "--hostname", "github.com"])
            .current_dir("/");
        let lu = executer(c, &[], None, SORTIE_MAX, DELAI_ACCES).await;
        let jeton = lu.ok().filter(|s| s.bonne()).map(|s| s.texte());
        if let Some(j) = jeton.and_then(|j| propre(&j)) {
            return Some(j);
        }
    }
    let mut c = Pc { home }.commande(Path::new("/"));
    // Ni fenêtre, ni question : ce qui n'est pas retenu n'existe pas.
    c.env("GCM_INTERACTIVE", "never")
        .args(["credential", "fill"]);
    let demande = b"protocol=https\nhost=github.com\n\n";
    let lu = executer(c, demande, None, SORTIE_MAX, DELAI_ACCES).await;
    let lu = lu.ok().filter(|s| s.bonne())?.texte();
    lu.lines()
        .find_map(|l| l.strip_prefix("password="))
        .and_then(propre)
}

/// Un jeton tel qu'il entre dans un en-tête : une seule suite de signes.
pub(crate) fn propre(jeton: &str) -> Option<String> {
    let j = jeton.trim();
    let bon = (8..=1000).contains(&j.len()) && j.bytes().all(|b| b.is_ascii_graphic());
    bon.then(|| j.to_string())
}

/// Ce qui donne à Git l'accès relié, après ceux que le PC connaît. Le jeton
/// passe par une variable : ni la commande ni la configuration ne le montrent.
fn aide(jeton: &str) -> [(&'static str, String); 4] {
    const PROGRAMME: &str = r#"!f() { test "$1" = get && printf 'username=x-access-token\npassword=%s\n' "$BINOME_GITHUB_JETON"; }; f"#;
    [
        ("GIT_CONFIG_COUNT", "1".into()),
        (
            "GIT_CONFIG_KEY_0",
            "credential.https://github.com.helper".into(),
        ),
        ("GIT_CONFIG_VALUE_0", PROGRAMME.into()),
        ("BINOME_GITHUB_JETON", jeton.into()),
    ]
}

fn valider(nom: &str) -> Result<(), String> {
    if adresse::branche_valide(nom) {
        return Ok(());
    }
    Err(tr!("« {nom} » n'est pas un nom de branche."))
}

impl Room {
    /// Ce qu'il faut à Git pour joindre `adresse` : les accès du PC et, pour
    /// GitHub en HTTPS, celui que l'humain a relié à Binome.
    pub(super) async fn acces_vers(
        &self,
        pc: &Pc,
        regle: &Regle,
        adresse: &str,
    ) -> Vec<(&'static str, String)> {
        let mut env = super::pousser::acces(pc, regle).await;
        if adresse.starts_with("https://") && depot_github(adresse).is_some() {
            let lue = connexions::lire(self.chat().coffre(), crate::github::SERVICE);
            // Un trousseau fermé n'empêche pas les autres accès.
            if let Ok(Ok(Some(c))) = tokio::time::timeout(DELAI_ACCES, lue).await {
                env.extend(aide(&c.acces));
            }
        }
        env
    }

    /// L'adresse du distant, telle que l'agent ou l'humain l'a écrite ;
    /// `None` : pas de dépôt, ou nulle part où pousser.
    pub(crate) async fn adresse_du_distant(&self) -> Result<Option<String>, String> {
        if !self.a_un_depot()? {
            return Ok(None);
        }
        Ok(lire(&self.git_du_depot().await?).await?.source)
    }

    /// Lit la branche `nom` du distant, sans toucher à rien d'autre : un agent
    /// la fusionne ensuite sans réseau.
    pub(crate) async fn rapporter(&self, regle: &Regle, nom: &str) -> Result<(), String> {
        valider(nom)?;
        self.lire_branche(regle, nom).await.map(|_| ())
    }

    async fn lire_branche(&self, regle: &Regle, nom: &str) -> Result<Source, String> {
        let mut source = self.preparer_retrait(regle).await?;
        source.amont = nom.into();
        source.a_suivre = false;
        self.recuperer(regle, &source, false).await?;
        Ok(source)
    }

    /// Met le projet sur la branche `nom` du distant, à jour. Les fichiers pas
    /// encore commités restent, ou Git refuse et rien ne change.
    pub(crate) async fn aller_sur(&self, regle: &Regle, nom: &str) -> Result<(), String> {
        valider(nom)?;
        let lu = lire(&self.git_du_depot().await?).await?;
        let ici = lu.etat.branches.iter().any(|b| b == nom);
        if lu.etat.branche.as_deref() != Some(nom) && ici {
            self.changer_branche(nom, false).await?;
        }
        if ici {
            return self.retirer_a_la_main(regle, false).await.map(|_| ());
        }
        let source = self.lire_branche(regle, nom).await?;
        let _tour = self.depot.verrou.lock().await;
        let suivie = format!("refs/remotes/{}", source.suivie());
        let creer = [
            "switch",
            "-q",
            "--no-recurse-submodules",
            "--no-track",
            "--create",
            nom,
            &suivie,
        ];
        let regler = |cle: String, valeur: &str| {
            Commande::nouvelle(["config", "--local", "--replace-all", &cle, valeur])
        };
        let suite = [
            Commande::nouvelle(creer),
            regler(format!("branch.{nom}.remote"), source.distant()),
            regler(format!("branch.{nom}.merge"), &format!("refs/heads/{nom}")),
        ];
        let fait = self.git_du_depot().await?.suite(&suite).await?;
        annoncer_git(self);
        reussie(fait).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::super::lancer::DELAI;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_github_repository_is_read_from_its_address() {
        for a in [
            "https://github.com/ada/ma.chine.git",
            "https://github.com/ada/ma.chine",
            "https://www.GitHub.com/ada/ma.chine/",
            "https://jeton@github.com/ada/ma.chine.git",
            "git@github.com:ada/ma.chine.git",
            "github.com:ada/ma.chine",
            "ssh://git@github.com/ada/ma.chine.git",
            "ssh://git@ssh.github.com:443/ada/ma.chine.git",
        ] {
            let attendu = Some(("ada".into(), "ma.chine".into()));
            assert_eq!(depot_github(a), attendu, "{a}");
        }
        for a in [
            "https://gitlab.com/ada/x",
            "https://github.com.mechant.fr/ada/x",
            "https://mechant.fr/github.com/ada/x",
            "https://mechant.fr/@github.com/ada/x",
            "git@mechant.fr:github.com/ada/x",
            "https://github.com/ada",
            "https://github.com/ada/x/y",
            "https://github.com/ada/..",
            "https://github.com/../x",
            "https://github.com/ada/x?y",
        ] {
            assert_eq!(depot_github(a), None, "{a}");
        }
    }

    #[test]
    fn a_name_cannot_change_an_address() {
        assert!(nom_valide("a") && nom_valide("A_b.c-9") && nom_valide(&"a".repeat(100)));
        for non in ["", ".", "..", "a/b", "a b", "é", "a?", &"a".repeat(101)] {
            assert!(!nom_valide(non), "{non}");
        }
    }

    #[test]
    fn a_token_is_one_word() {
        assert_eq!(propre(" ghp_1234\n").as_deref(), Some("ghp_1234"));
        assert_eq!(propre(&"a".repeat(1000)).map(|j| j.len()), Some(1000));
        for non in [
            "",
            "court12",
            "deux mots",
            "a\nb345678",
            "é1234567",
            &"a".repeat(1001),
        ] {
            assert_eq!(propre(non), None, "{non:?}");
        }
    }

    #[tokio::test]
    async fn the_access_of_the_pc_is_the_one_of_gh_then_the_one_of_git() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().to_path_buf();
        let dossiers = [d.path().join("bin")];
        std::fs::create_dir(&dossiers[0]).unwrap();
        let lire = || jeton_du_pc(&dossiers, Some(home.clone()));
        assert_eq!(lire().await, None, "rien n'est retenu, rien n'est demandé");

        let retenu = "https://ada:jeton-de-git@github.com\n";
        std::fs::write(home.join(".git-credentials"), retenu).unwrap();
        std::fs::write(home.join(".gitconfig"), "[credential]\n\thelper = store\n").unwrap();
        assert_eq!(lire().await.as_deref(), Some("jeton-de-git"));

        let gh = dossiers[0].join("gh");
        let poser = |texte: &str| {
            std::fs::write(&gh, format!("#!/bin/sh\n{texte}\n")).unwrap();
            std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        poser("echo pas-connecte; exit 1");
        assert_eq!(lire().await.as_deref(), Some("jeton-de-git"));
        poser(r#"test "$*" = "auth token --hostname github.com" && echo "gh-$(basename "$HOME")""#);
        let nom = home.file_name().unwrap().to_str().unwrap();
        assert_eq!(lire().await, Some(format!("gh-{nom}")));
    }

    #[tokio::test]
    async fn git_uses_the_linked_access_after_those_of_the_pc() {
        let d = tempfile::tempdir().unwrap();
        let demander = async |hote: &str| {
            let pc = Pc {
                home: Some(d.path().into()),
            };
            let mut c = pc.commande(Path::new("/"));
            c.envs(aide("jeton-relie")).args(["credential", "fill"]);
            let demande = format!("protocol=https\nhost={hote}\n\n");
            let s = executer(c, demande.as_bytes(), None, SORTIE_MAX, DELAI);
            s.await.unwrap().texte()
        };
        let dit = demander("github.com").await;
        assert!(dit.contains("username=x-access-token\npassword=jeton-relie\n"));
        assert!(!demander("exemple.fr").await.contains("jeton-relie"));
        assert!(!aide("jeton-relie")[2].1.contains("jeton-relie"));

        let retenu = "https://ada:jeton-de-git@github.com\n";
        std::fs::write(d.path().join(".git-credentials"), retenu).unwrap();
        let config = "[credential]\n\thelper = store\n";
        std::fs::write(d.path().join(".gitconfig"), config).unwrap();
        let dit = demander("github.com").await;
        assert!(dit.contains("password=jeton-de-git\n"), "{dit}");
    }
}
