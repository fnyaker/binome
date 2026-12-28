//! Ce qu'un agent a le droit d'utiliser (voir `docs/securite.md` § 2) : les
//! familles d'outils de Binome qu'on lui retire, et les commandes interdites
//! ou toujours soumises à l'accord de l'humain.

use binome_langue::tr;
use serde::{Deserialize, Serialize};

use crate::heritage::{Effective, Overrides};
use crate::settings::Settings;

/// Une famille d'outils de Binome, telle que l'humain la coche. Parler, se
/// coordonner et finir une tâche restent toujours possibles ; le navigateur et
/// les options de projet ont leur propre réglage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Famille {
    Canevas,
    Cartes,
    Fichiers,
    Recettes,
    Flux,
    Git,
    Connaissances,
}

impl Famille {
    pub const TOUTES: [Famille; 7] = [
        Famille::Canevas,
        Famille::Cartes,
        Famille::Fichiers,
        Famille::Recettes,
        Famille::Flux,
        Famille::Git,
        Famille::Connaissances,
    ];

    /// Son nom, comme dans l'interface (`web/src/permissions.ts`).
    pub fn nom(self) -> &'static str {
        match self {
            Famille::Canevas => tr!("Canevas"),
            Famille::Cartes => tr!("Cartes"),
            Famille::Fichiers => tr!("Fichiers montrés et réservés"),
            Famille::Recettes => tr!("Recettes et aperçu"),
            Famille::Flux => tr!("Flux"),
            Famille::Git => tr!("Git"),
            Famille::Connaissances => tr!("Recherche et mémoire"),
        }
    }
}

/// Au plus tant de motifs par liste.
pub const MAX_MOTIFS: usize = 50;
/// Longueur d'un motif, en caractères.
pub const MAX_MOTIF: usize = 200;

/// Les commandes toujours demandées au départ : elles effacent, prennent tous
/// les droits ou publient. Sans effet tant que tout se demande.
pub fn demandees_d_office() -> Vec<String> {
    ["sudo", "rm", "git push"].map(String::from).to_vec()
}

/// Les mots d'une commande ou d'un motif : sans guillemets ni barres
/// inversées, coupés aux espaces et aux signes du shell.
fn mots(texte: &str) -> Vec<String> {
    let nu: String = texte
        .chars()
        .filter(|c| !matches!(c, '"' | '\'' | '\\'))
        .collect();
    nu.split(|c: char| c.is_whitespace() || ";&|()<>{}`$".contains(c))
        .filter(|m| !m.is_empty())
        .map(String::from)
        .collect()
}

/// `*` vaut n'importe quels caractères d'un mot.
fn mot_correspond(motif: &str, mot: &str) -> bool {
    let mut morceaux = motif.split('*');
    let debut = morceaux.next().unwrap_or_default();
    let Some(mut reste) = mot.strip_prefix(debut) else {
        return false;
    };
    let mut morceaux: Vec<&str> = morceaux.collect();
    let Some(fin) = morceaux.pop() else {
        return reste.is_empty();
    };
    for m in morceaux {
        match reste.find(m) {
            Some(i) => reste = &reste[i + m.len()..],
            None => return false,
        }
    }
    reste.ends_with(fin)
}

/// Le mot, ou le programme au bout de son chemin (`/bin/rm`).
fn mot_vise(motif: &str, mot: &str) -> bool {
    mot_correspond(motif, mot)
        || mot
            .rsplit_once('/')
            .is_some_and(|(_, nom)| mot_correspond(motif, nom))
}

/// Le motif se trouve-t-il dans la commande ? Ses mots se suivent, n'importe
/// où (`cd x && sudo git push`) ; un `*` seul saute autant de mots qu'il faut.
pub fn correspond(motif: &str, commande: &str) -> bool {
    let (motif, commande) = (mots(motif), mots(commande));
    if motif.is_empty() {
        return false;
    }
    let mut reste = commande.as_slice();
    for suite in motif.split(|m| m == "*").filter(|s| !s.is_empty()) {
        let trouve = reste
            .windows(suite.len())
            .position(|w| suite.iter().zip(w).all(|(m, mot)| mot_vise(m, mot)));
        match trouve {
            Some(i) => reste = &reste[i + suite.len()..],
            None => return false,
        }
    }
    true
}

/// Ce que les réglages disent d'une commande, et le motif qui le dit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Regle {
    Interdite(String),
    Demandee(String),
    Libre,
}

impl Effective {
    /// La règle d'une commande : interdite l'emporte.
    pub fn regle(&self, commande: &str) -> Regle {
        let trouve = |motifs: &[String]| motifs.iter().find(|m| correspond(m, commande)).cloned();
        if let Some(m) = trouve(&self.command_block) {
            return Regle::Interdite(m);
        }
        trouve(&self.command_ask).map_or(Regle::Libre, Regle::Demandee)
    }
}

/// Motifs rangés : espaces réduits, sans vide ni doublon.
fn ranger(motifs: &mut Vec<String>) -> Result<(), String> {
    let mut out: Vec<String> = Vec::new();
    for motif in motifs.iter() {
        let motif = motif.split_whitespace().collect::<Vec<_>>().join(" ");
        if motif.is_empty() || out.contains(&motif) {
            continue;
        }
        if motif.chars().count() > MAX_MOTIF {
            return Err(tr!(
                "un motif de commande fait {MAX_MOTIF} caractères au plus"
            ));
        }
        if mots(&motif).is_empty() {
            return Err(tr!("« {motif} » n'est pas un motif de commande"));
        }
        out.push(motif);
    }
    if out.len() > MAX_MOTIFS {
        return Err(tr!("{MAX_MOTIFS} motifs de commande au plus par liste"));
    }
    *motifs = out;
    Ok(())
}

/// Vérifie et range les motifs d'un projet ou d'un agent.
pub fn normalize_overrides(o: &mut Overrides) -> Result<(), String> {
    [&mut o.command_block, &mut o.command_ask]
        .into_iter()
        .flatten()
        .try_for_each(ranger)
}

/// Vérifie et range les motifs de l'application.
pub fn normalize_settings(s: &mut Settings) -> Result<(), String> {
    ranger(&mut s.command_block)?;
    ranger(&mut s.command_ask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_is_found_anywhere_in_the_command() {
        for commande in [
            "git push",
            "git push origin main",
            "cd depot && git push",
            "cd depot;git push",
            "FOO=1 sudo /usr/bin/git push",
            "bash -c 'git push --force'",
            "echo $(git push)",
            "echo `git push`",
            "g\\it \"push\"",
            "git\npush",
        ] {
            assert!(correspond("git push", commande), "{commande}");
        }
        for commande in [
            "git pull",
            "git",
            "",
            "git commit push",
            "git pushed",
            "agit push",
        ] {
            assert!(!correspond("git push", commande), "{commande}");
        }
        assert!(correspond("rm", "find . | xargs rm -f"));
        assert!(!correspond("rm", "docker run --rm image"));
        assert!(!correspond("", "rm"));
        assert!(!correspond(" ; ", "rm"));
    }

    #[test]
    fn a_star_stands_for_letters_or_for_words() {
        assert!(correspond("git * push", "git -C ailleurs push"));
        assert!(correspond("git * push", "git push"));
        assert!(!correspond("git * push", "push git"));
        assert!(!correspond("git * push", "git -C ailleurs pull"));
        assert!(correspond("npm * --force", "npm install x --force"));
        assert!(correspond("*", "ls"));
        assert!(correspond("mkfs*", "mkfs.ext4 /dev/sda"));
        assert!(correspond("*.sh", "sh ./a.sh"));
        assert!(correspond("a*b*c", "a1b2c"));
        assert!(correspond("a*c", "ac"));
        assert!(!correspond("a*b*c", "a1c2b"));
        assert!(!correspond("ab*ba", "aba"));
        // Ce qu'un morceau a pris ne sert pas au suivant.
        assert!(!correspond("*ab*b", "ab"));
        assert!(!correspond("*ab*b", "xab"));
        assert!(correspond("*ab*b", "xabb"));
        assert!(!correspond("a*c", "acd"));
        // Le mot déjà pris ne compte pas deux fois, où qu'il soit.
        assert!(!correspond("git * git", "sudo git"));
        assert!(correspond("git * git", "sudo git git"));
        assert!(correspond("/opt/x", "/opt/x --y"));
        assert!(!correspond("/opt/x", "/usr/x"));
    }

    fn effectif(bloque: &[&str], demande: &[&str]) -> Effective {
        let liste = |l: &[&str]| l.iter().map(|m| m.to_string()).collect();
        Settings {
            command_block: liste(bloque),
            command_ask: liste(demande),
            ..Default::default()
        }
        .effective(&Overrides::default(), None)
    }

    #[test]
    fn a_forbidden_command_wins_over_one_to_ask() {
        let e = effectif(&["git push"], &["ls", "git"]);
        assert_eq!(e.regle("git push"), Regle::Interdite("git push".into()));
        assert_eq!(e.regle("git status"), Regle::Demandee("git".into()));
        assert_eq!(e.regle("cat a"), Regle::Libre);
    }

    #[test]
    fn what_deletes_or_publishes_is_asked_from_the_start() {
        let e = Settings::default().effective(&Overrides::default(), None);
        for c in ["sudo ls", "rm a", "git push"] {
            assert!(matches!(e.regle(c), Regle::Demandee(_)), "{c}");
        }
        assert_eq!(e.regle("ls"), Regle::Libre);
        assert!(e.tools_off.is_empty() && e.command_block.is_empty());
        // Des réglages d'avant ces champs reçoivent les mêmes.
        let anciens: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(anciens.command_ask, demandees_d_office());
    }

    #[test]
    fn each_level_replaces_the_whole_list() {
        let app = Settings {
            tools_off: vec![Famille::Git],
            ..Default::default()
        };
        let projet = Overrides {
            tools_off: Some(vec![Famille::Flux]),
            command_block: Some(vec!["curl".into()]),
            ..Default::default()
        };
        let agent = Overrides {
            tools_off: Some(vec![]),
            command_ask: Some(vec!["ls".into()]),
            ..Default::default()
        };
        let e = app.effective(&projet, None);
        assert_eq!(e.tools_off, [Famille::Flux]);
        assert_eq!(e.command_block, ["curl"]);
        let e = app.effective(&projet, Some(&agent));
        assert!(e.tools_off.is_empty());
        assert_eq!(
            (e.command_block, e.command_ask),
            (vec!["curl".to_string()], vec!["ls".to_string()])
        );
        assert_eq!(
            app.effective(&Overrides::default(), None).tools_off,
            [Famille::Git]
        );
        assert_eq!(
            serde_json::to_value(&projet).unwrap(),
            serde_json::json!({ "toolsOff": ["flux"], "commandBlock": ["curl"] })
        );
    }

    #[test]
    fn patterns_are_tidied_and_bounded() {
        let range = |motifs: &[&str]| {
            let mut v: Vec<String> = motifs.iter().map(|m| m.to_string()).collect();
            ranger(&mut v).map(|()| v)
        };
        assert_eq!(
            range(&[" git   push ", "", "rm", "git push"]).unwrap(),
            ["git push", "rm"]
        );
        assert!(range(&["a", "&&"]).unwrap_err().contains("« && »"));
        assert!(range(&[&"é".repeat(MAX_MOTIF)]).is_ok());
        assert!(
            range(&[&"é".repeat(MAX_MOTIF + 1)])
                .unwrap_err()
                .contains("200")
        );
        let n = |n: usize| {
            let v: Vec<String> = (0..n).map(|i| format!("c{i}")).collect();
            range(&v.iter().map(String::as_str).collect::<Vec<_>>())
        };
        assert!(n(MAX_MOTIFS).is_ok());
        assert!(n(MAX_MOTIFS + 1).unwrap_err().contains("50 motifs"));

        let mut o = Overrides {
            command_block: Some(vec![" a ".into()]),
            command_ask: Some(vec![";".into()]),
            ..Default::default()
        };
        assert!(normalize_overrides(&mut o).is_err());
        assert_eq!(o.command_block, Some(vec!["a".to_string()]));
        o.command_ask = None;
        assert_eq!(normalize_overrides(&mut o), Ok(()));
        let mut s = Settings {
            command_block: vec!["b ".into()],
            command_ask: vec!["c ".into()],
            ..Default::default()
        };
        assert_eq!(normalize_settings(&mut s), Ok(()));
        assert_eq!(
            (s.command_block[0].as_str(), s.command_ask[0].as_str()),
            ("b", "c")
        );
        s.command_block = vec!["|".into()];
        assert!(normalize_settings(&mut s).is_err());
    }

    #[test]
    fn families_have_a_name_and_a_stable_word() {
        let json = serde_json::to_value(Famille::TOUTES).unwrap();
        assert_eq!(
            json,
            serde_json::json!([
                "canevas",
                "cartes",
                "fichiers",
                "recettes",
                "flux",
                "git",
                "connaissances"
            ])
        );
        let mut noms: Vec<&str> = Famille::TOUTES.map(Famille::nom).to_vec();
        noms.dedup();
        assert_eq!(noms.len(), 7);
        assert_eq!(Famille::Git.nom(), "Git");
    }
}
