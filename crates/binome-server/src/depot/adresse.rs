//! Où l'on pousse et sous quel nom, vérifiés sans Git : une adresse vient du
//! dépôt du projet, où un agent écrit. Une adresse de Git peut lancer un
//! programme (`ext::…`) ou passer pour une option (`-…`) : seules trois formes
//! sont admises (voir `docs/code.md`, § 4).

use std::sync::OnceLock;

use regex::Regex;

/// `https://…`, `ssh://…` ou `utilisateur@hôte:chemin`, et rien d'autre.
pub(super) fn admise(adresse: &str) -> bool {
    static FORMES: OnceLock<Regex> = OnceLock::new();
    let formes = FORMES.get_or_init(|| {
        const HOTE: &str = r"(?:[A-Za-z0-9_][A-Za-z0-9._-]*|\[[0-9A-Fa-f:.]+\])";
        const COMPTE: &str = r"[A-Za-z0-9_.][A-Za-z0-9_.+-]*";
        Regex::new(&format!(
            r"^(?:https://(?:[^/@]+@)?{HOTE}(?::\d+)?/.+|ssh://(?:{COMPTE}@)?{HOTE}(?::\d+)?/.+|{COMPTE}@{HOTE}:[^:].*)$"
        ))
        .expect("les formes sont une expression valide")
    });
    adresse.len() <= 2000
        && !adresse.contains(|c: char| c.is_control() || c.is_whitespace())
        && formes.is_match(adresse)
}

/// Un texte dont les adresses ne montrent plus leur mot de passe
/// (`https://nom:jeton@hôte` ou `https://jeton@hôte`).
pub(super) fn sans_secret(texte: &str) -> String {
    static COMPTE: OnceLock<Regex> = OnceLock::new();
    let compte = COMPTE.get_or_init(|| {
        Regex::new(r"(https?://)[^/@\s]+@").expect("le compte est une expression valide")
    });
    compte.replace_all(texte, "${1}***@").into_owned()
}

/// Un nom de branche que Git accepte (`git check-ref-format --branch`) et qui
/// ne peut passer ni pour une option, ni pour autre chose qu'une branche.
pub(super) fn branche_valide(nom: &str) -> bool {
    let interdit = |c: char| c.is_control() || " ~^:?*[\\".contains(c);
    !nom.is_empty()
        && nom.len() <= 200
        && !nom.starts_with('-')
        && nom != "HEAD"
        && nom != "@"
        && !nom.contains(interdit)
        && !nom.contains("..")
        && !nom.contains("@{")
        && !nom.ends_with('.')
        && nom
            .split('/')
            .all(|m| !m.is_empty() && !m.starts_with('.') && !m.ends_with(".lock"))
}

/// L'empreinte d'un commit, entière (SHA-1 ou SHA-256).
pub(super) fn empreinte_valide(id: &str) -> bool {
    [40, 64].contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Une empreinte telle que l'interface la donne : entière, ou son début.
pub(super) fn empreinte_lisible(id: &str) -> bool {
    (4..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_three_forms_of_address_are_pushed_to() {
        for a in [
            "https://github.com/a/b.git",
            "https://jeton@git.exemple.fr:8443/a/b",
            "https://nom:jeton@git.exemple.fr/a",
            "https://[2001:db8::1]:443/a",
            "ssh://git@exemple.fr:2222/a/b.git",
            "ssh://exemple.fr/a",
            "git@github.com:a/b.git",
            "ada.l@mon_pc:depots/a",
        ] {
            assert!(admise(a), "{a}");
        }
        for a in [
            "",
            "ext::sh -c touch% x",
            "ext::https://a/b",
            "file:///tmp/a",
            "/tmp/a",
            "../a",
            "http://exemple.fr/a",
            "git://exemple.fr/a",
            "HTTPS://exemple.fr/a",
            "-oProxyCommand=x@a:b",
            "--upload-pack=x",
            "ssh://-oProxyCommand=x/a",
            "ssh://-x@hote/a",
            "ssh://git@-hote/a",
            "git@-hote:a",
            "git@hote::a",
            "git@hote:",
            "hote:a",
            "https://-hote/a",
            "https:///a",
            "https://hote",
            "https://hote/",
            " https://hote/a",
            "https://hote/a b",
            "https://hote/a\nb",
            "x https://hote/a",
        ] {
            assert!(!admise(a), "{a}");
        }
        let longue = |n: usize| format!("https://h/{}", "a".repeat(n - 10));
        assert!(admise(&longue(2000)) && !admise(&longue(2001)));
    }

    #[test]
    fn an_address_is_shown_without_its_password() {
        assert_eq!(
            sans_secret("vers https://a:b@h/c et http://jeton@h/d."),
            "vers https://***@h/c et http://***@h/d."
        );
        for a in ["https://h/c", "git@h:c", "ssh://git@h/c", "https://h/a@b"] {
            assert_eq!(sans_secret(a), a);
        }
    }

    #[test]
    fn a_branch_name_is_one_git_accepts() {
        for b in [
            "main",
            "feat/été-2",
            "a.b",
            "a@b",
            "v1.lock2",
            &"a".repeat(200),
        ] {
            assert!(branche_valide(b), "{b}");
        }
        for b in [
            "",
            "-D",
            "HEAD",
            "@",
            "a b",
            "a~1",
            "a^",
            "a:b",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "a\nb",
            "a..b",
            "a@{1}",
            "a.",
            "a/",
            "/a",
            "a//b",
            ".a",
            "a/.b",
            "a.lock",
            "a.lock/b",
            &"a".repeat(201),
        ] {
            assert!(!branche_valide(b), "{b}");
        }
    }

    #[test]
    fn a_commit_id_is_hexadecimal() {
        assert!(empreinte_valide(&"a1".repeat(20)) && empreinte_valide(&"F0".repeat(32)));
        assert!(!empreinte_valide(&"a".repeat(41)) && !empreinte_valide(&"g".repeat(40)));
        assert!(empreinte_lisible("abcd") && empreinte_lisible(&"0".repeat(64)));
        for id in ["abc", "HEAD", "--all", "abcg", &"0".repeat(65)] {
            assert!(!empreinte_lisible(id), "{id}");
        }
    }
}
