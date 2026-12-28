//! Ce que GitHub répond, en ce que montre la carte. Rien ici ne va sur le
//! réseau ; un champ absent ou inattendu ne fait jamais échouer la lecture.

use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

/// Un journal montre au plus tant de lignes avant l'erreur.
const LIGNES: usize = 150;
/// Une ligne plus longue est coupée.
const LIGNE_MAX: usize = 1000;

fn texte(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn nombre(v: &Value) -> u64 {
    v.as_u64().unwrap_or_default()
}

fn liste(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// Un compte supprimé n'a plus de nom.
fn compte(v: &Value) -> String {
    v["login"].as_str().unwrap_or("ghost").to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Etat {
    Ouverte,
    Fermee,
    Fusionnee,
}

/// Une demande dans la liste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Demande {
    pub(super) numero: u64,
    titre: String,
    pub(super) auteur: String,
    etat: Etat,
    pub(super) brouillon: bool,
    /// La branche qui apporte le changement.
    pub(super) de: String,
    /// Celle qui le reçoit.
    vers: String,
    /// Elle vient d'une copie du dépôt, chez quelqu'un d'autre.
    pub(super) ailleurs: bool,
    quand: String,
    adresse: String,
}

pub(super) fn demande(v: &Value) -> Demande {
    let etat = if v["merged_at"].is_string() {
        Etat::Fusionnee
    } else if v["state"] == "closed" {
        Etat::Fermee
    } else {
        Etat::Ouverte
    };
    Demande {
        numero: nombre(&v["number"]),
        titre: texte(&v["title"]),
        auteur: compte(&v["user"]),
        etat,
        brouillon: v["draft"] == true,
        de: texte(&v["head"]["ref"]),
        vers: texte(&v["base"]["ref"]),
        // Une copie supprimée depuis n'a plus de dépôt.
        ailleurs: v["head"]["repo"]["full_name"] != v["base"]["repo"]["full_name"],
        quand: texte(&v["updated_at"]),
        adresse: texte(&v["html_url"]),
    }
}

pub(super) fn demandes(v: &Value) -> Vec<Demande> {
    liste(v).map(demande).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Genre {
    Cree,
    Modifie,
    Supprime,
    Renomme,
}

/// Un fichier que la demande change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Fichier {
    chemin: String,
    genre: Genre,
    /// Son nom d'avant.
    de: Option<String>,
    plus: u64,
    moins: u64,
    /// Les lignes de l'après où GitHub accepte un commentaire.
    plages: Vec<[u64; 2]>,
}

pub(super) fn fichiers(v: &Value) -> Vec<Fichier> {
    let un = |f: &Value| Fichier {
        chemin: texte(&f["filename"]),
        genre: match f["status"].as_str() {
            Some("added" | "copied") => Genre::Cree,
            Some("removed") => Genre::Supprime,
            Some("renamed") => Genre::Renomme,
            _ => Genre::Modifie,
        },
        de: f["previous_filename"].as_str().map(String::from),
        plus: nombre(&f["additions"]),
        moins: nombre(&f["deletions"]),
        plages: plages(f["patch"].as_str().unwrap_or_default()),
    };
    liste(v).map(un).collect()
}

/// Les lignes de l'après que montre une différence : `@@ -1,4 +1,6 @@`.
fn plages(patch: &str) -> Vec<[u64; 2]> {
    static TETE: OnceLock<Regex> = OnceLock::new();
    let tete = TETE.get_or_init(|| {
        Regex::new(r"(?m)^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@")
            .expect("l'en-tête est une expression valide")
    });
    let mut out = Vec::new();
    for c in tete.captures_iter(patch) {
        let debut: u64 = c[1].parse().unwrap_or_default();
        let n: u64 = c
            .get(2)
            .map_or(1, |n| n.as_str().parse().unwrap_or_default());
        if n > 0 {
            out.push([debut, debut + n - 1]);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Issue {
    Attente,
    Reussi,
    Echoue,
    /// Sauté, ou sans avis : il ne retient rien.
    Ignore,
}

/// Un test, ou toute autre vérification du dernier commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Test {
    /// De quoi lire son journal ; `None` : GitHub ne le garde pas.
    id: Option<u64>,
    nom: String,
    issue: Issue,
    dit: String,
    adresse: String,
}

fn issue(etat: &Value, conclusion: &Value) -> Issue {
    if etat != "completed" {
        return Issue::Attente;
    }
    match conclusion.as_str() {
        Some("success") => Issue::Reussi,
        Some("neutral" | "skipped") => Issue::Ignore,
        _ => Issue::Echoue,
    }
}

/// Les vérifications (`check-runs`).
pub(super) fn verifications(v: &Value) -> Vec<Test> {
    let un = |c: &Value| Test {
        id: c["id"]
            .as_u64()
            .filter(|_| c["app"]["slug"] == "github-actions"),
        nom: texte(&c["name"]),
        issue: issue(&c["status"], &c["conclusion"]),
        dit: texte(&c["output"]["title"]),
        adresse: texte(&c["html_url"]),
    };
    liste(&v["check_runs"]).map(un).collect()
}

/// Les travaux d'une exécution de GitHub Actions : les mêmes, vus par un accès
/// qui n'a pas droit aux vérifications.
pub(super) fn travaux(v: &Value) -> Vec<Test> {
    let un = |c: &Value| Test {
        id: c["id"].as_u64(),
        nom: texte(&c["name"]),
        issue: issue(&c["status"], &c["conclusion"]),
        dit: String::new(),
        adresse: texte(&c["html_url"]),
    };
    liste(&v["jobs"]).map(un).collect()
}

/// Les états posés par d'autres services (`status`).
pub(super) fn etats(v: &Value) -> Vec<Test> {
    let un = |s: &Value| Test {
        id: None,
        nom: texte(&s["context"]),
        issue: match s["state"].as_str() {
            Some("pending") => Issue::Attente,
            Some("success") => Issue::Reussi,
            _ => Issue::Echoue,
        },
        dit: texte(&s["description"]),
        adresse: texte(&s["target_url"]),
    };
    liste(&v["statuses"]).map(un).collect()
}

/// Ce que quelqu'un a écrit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Mot {
    auteur: String,
    texte: String,
    quand: String,
    /// Avec quel avis : `approuve`, `changements`.
    avis: Option<&'static str>,
}

/// Des remarques sur des lignes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Fil {
    id: String,
    chemin: String,
    /// `None` : ces lignes ne sont plus dans la demande.
    ligne: Option<u64>,
    debut: Option<u64>,
    /// La ligne est celle d'avant le changement.
    avant: bool,
    regle: bool,
    mots: Vec<Mot>,
}

pub(super) fn fils(v: &Value) -> Vec<Fil> {
    let mot = |c: &Value| Mot {
        auteur: compte(&c["author"]),
        texte: texte(&c["body"]),
        quand: texte(&c["createdAt"]),
        avis: None,
    };
    let un = |f: &Value| Fil {
        id: texte(&f["id"]),
        chemin: texte(&f["path"]),
        ligne: f["line"].as_u64(),
        debut: f["startLine"].as_u64(),
        avant: f["diffSide"] == "LEFT",
        regle: f["isResolved"] == true,
        mots: liste(&f["comments"]["nodes"]).map(mot).collect(),
    };
    liste(v).map(un).collect()
}

/// La conversation : les commentaires et les avis, dans l'ordre.
pub(super) fn conversation(commentaires: &Value, avis: &Value) -> Vec<Mot> {
    let commentaire = |c: &Value| Mot {
        auteur: compte(&c["user"]),
        texte: texte(&c["body"]),
        quand: texte(&c["created_at"]),
        avis: None,
    };
    let relecture = |r: &Value| Mot {
        auteur: compte(&r["user"]),
        texte: texte(&r["body"]),
        quand: texte(&r["submitted_at"]),
        avis: match r["state"].as_str() {
            Some("APPROVED") => Some("approuve"),
            Some("CHANGES_REQUESTED") => Some("changements"),
            _ => None,
        },
    };
    // Un avis sans mot ni verdict n'a fait que porter des remarques.
    let parle = |m: &Mot| !m.texte.is_empty() || m.avis.is_some();
    let mut out: Vec<Mot> = liste(commentaires)
        .map(commentaire)
        .chain(liste(avis).map(relecture).filter(parle))
        .collect();
    out.sort_by(|a, b| a.quand.cmp(&b.quand));
    out
}

/// Les façons de fusionner que le dépôt permet. Un accès qui ne les voit pas
/// les propose toutes : GitHub tranchera.
pub(super) fn methodes(depot: &Value) -> Vec<&'static str> {
    [
        ("merge", "allow_merge_commit"),
        ("squash", "allow_squash_merge"),
        ("rebase", "allow_rebase_merge"),
    ]
    .into_iter()
    .filter(|(_, cle)| depot[cle] != false)
    .map(|(m, _)| m)
    .collect()
}

/// La partie d'un journal qui dit ce qui a échoué : ce qui précède la dernière
/// erreur, sans les heures, les couleurs ni les marques de GitHub.
pub(super) fn utile(journal: &[u8]) -> String {
    static BRUIT: OnceLock<Regex> = OnceLock::new();
    let bruit = BRUIT.get_or_init(|| {
        Regex::new(r"^\u{feff}?\d{4}-\d\d-\d\dT[\d:.]+Z |\x1b\[[0-9;]*[A-Za-z]|##\[[a-z]+\]")
            .expect("le bruit est une expression valide")
    });
    let journal = String::from_utf8_lossy(journal);
    let lignes: Vec<&str> = journal.lines().collect();
    let erreur = lignes.iter().rposition(|l| l.contains("##[error]"));
    let fin = erreur.map_or(lignes.len(), |i| i + 1);
    let debut = fin.saturating_sub(LIGNES);
    let propre = |l: &&str| {
        let l = bruit.replace_all(l, "");
        let coupe = l.floor_char_boundary(LIGNE_MAX);
        l[..coupe].trim_end().to_string()
    };
    let montrees: Vec<String> = lignes[debut..fin].iter().map(propre).collect();
    montrees.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vu(v: impl Serialize) -> Value {
        serde_json::to_value(v).unwrap()
    }

    #[test]
    fn a_request_is_read_whatever_its_state() {
        let mut v = json!({
            "number": 7, "title": "Titre", "user": { "login": "ada" }, "state": "open",
            "draft": true, "merged_at": null, "updated_at": "2026-12-01T00:00:00Z",
            "html_url": "https://github.com/a/b/pull/7",
            "head": { "ref": "feat", "repo": { "full_name": "a/b" } },
            "base": { "ref": "main", "repo": { "full_name": "a/b" } },
        });
        assert_eq!(
            vu(demandes(&json!([v]))),
            json!([{
                "numero": 7, "titre": "Titre", "auteur": "ada", "etat": "ouverte",
                "brouillon": true, "de": "feat", "vers": "main", "ailleurs": false,
                "quand": "2026-12-01T00:00:00Z", "adresse": "https://github.com/a/b/pull/7",
            }])
        );
        v["state"] = json!("closed");
        assert_eq!(demande(&v).etat, Etat::Fermee);
        v["merged_at"] = json!("2026-12-02T00:00:00Z");
        assert_eq!(demande(&v).etat, Etat::Fusionnee);
        v["head"]["repo"] = Value::Null;
        v["user"] = Value::Null;
        let d = demande(&v);
        assert!(d.ailleurs);
        assert_eq!(d.auteur, "ghost");
        assert!(demandes(&json!({ "message": "?" })).is_empty());
    }

    #[test]
    fn a_file_says_where_it_can_be_commented() {
        let patch = "@@ -1,4 +1,6 @@ fn a()\n+@@ -9 +9 @@\n x\n@@ -20 +22 @@\n-a\n+b\n@@ -30,2 +31,0 @@\n-c";
        let l = json!([
            { "filename": "a.rs", "status": "modified", "additions": 3, "deletions": 1, "patch": patch },
            { "filename": "b.rs", "status": "renamed", "previous_filename": "c.rs" },
            { "filename": "d.rs", "status": "added" },
            { "filename": "e.rs", "status": "copied" },
            { "filename": "f.rs", "status": "removed" },
        ]);
        let f = fichiers(&l);
        assert_eq!(
            vu(&f[0]),
            json!({ "chemin": "a.rs", "genre": "modifie", "de": null, "plus": 3, "moins": 1, "plages": [[1, 6], [22, 22]] })
        );
        assert_eq!(
            vu(&f[1]),
            json!({ "chemin": "b.rs", "genre": "renomme", "de": "c.rs", "plus": 0, "moins": 0, "plages": [] })
        );
        let genres: Vec<_> = f[2..].iter().map(|f| f.genre).collect();
        assert_eq!(genres, [Genre::Cree, Genre::Cree, Genre::Supprime]);
    }

    #[test]
    fn a_check_waits_passes_fails_or_does_not_count() {
        let c = |etat: &str, fin: Value| json!({ "check_runs": [{ "id": 3, "name": "essais", "status": etat, "conclusion": fin, "html_url": "u", "output": { "title": "2 ratés" }, "app": { "slug": "github-actions" } }] });
        assert_eq!(
            vu(verifications(&c("completed", json!("failure")))),
            json!([{ "id": 3, "nom": "essais", "issue": "echoue", "dit": "2 ratés", "adresse": "u" }])
        );
        for (etat, fin, attendu) in [
            ("queued", Value::Null, Issue::Attente),
            ("in_progress", Value::Null, Issue::Attente),
            ("completed", json!("success"), Issue::Reussi),
            ("completed", json!("neutral"), Issue::Ignore),
            ("completed", json!("skipped"), Issue::Ignore),
            ("completed", json!("cancelled"), Issue::Echoue),
            ("completed", json!("timed_out"), Issue::Echoue),
        ] {
            assert_eq!(verifications(&c(etat, fin))[0].issue, attendu);
        }
        let mut autre = c("completed", json!("success"));
        autre["check_runs"][0]["app"]["slug"] = json!("autre");
        assert_eq!(
            verifications(&autre)[0].id,
            None,
            "son journal est ailleurs"
        );
        let jobs = json!({ "jobs": [{ "id": 4, "name": "lint", "status": "completed", "conclusion": "success", "html_url": "v" }] });
        assert_eq!(
            vu(travaux(&jobs)),
            json!([{ "id": 4, "nom": "lint", "issue": "reussi", "dit": "", "adresse": "v" }])
        );
        let s = |e: &str| json!({ "context": "ci/x", "state": e, "description": "d", "target_url": null });
        let l =
            etats(&json!({ "statuses": [s("pending"), s("success"), s("failure"), s("error")] }));
        assert_eq!(
            vu(&l[0]),
            json!({ "id": null, "nom": "ci/x", "issue": "attente", "dit": "d", "adresse": "" })
        );
        let issues: Vec<_> = l[1..].iter().map(|t| t.issue).collect();
        assert_eq!(issues, [Issue::Reussi, Issue::Echoue, Issue::Echoue]);
    }

    #[test]
    fn remarks_and_reviews_are_read_in_order() {
        let f = json!([{
            "id": "F1", "path": "a.rs", "line": 12, "startLine": 10, "diffSide": "RIGHT", "isResolved": true,
            "comments": { "nodes": [{ "author": { "login": "lou" }, "body": "Pourquoi ?", "createdAt": "2026-12-01" }] },
        }, { "id": "F2", "path": "b.rs", "line": null, "diffSide": "LEFT", "isResolved": false, "comments": { "nodes": [] } }]);
        assert_eq!(
            vu(fils(&f)),
            json!([{
                "id": "F1", "chemin": "a.rs", "ligne": 12, "debut": 10, "avant": false, "regle": true,
                "mots": [{ "auteur": "lou", "texte": "Pourquoi ?", "quand": "2026-12-01", "avis": null }],
            }, { "id": "F2", "chemin": "b.rs", "ligne": null, "debut": null, "avant": true, "regle": false, "mots": [] }])
        );
        let c =
            json!([{ "user": { "login": "ada" }, "body": "Merci", "created_at": "2026-12-03" }]);
        let a = |etat: &str, mot: &str, jour: &str| json!({ "user": { "login": "lou" }, "body": mot, "state": etat, "submitted_at": jour });
        let r = json!([
            a("COMMENTED", "", "2026-12-01"),
            a("COMMENTED", "À voir", "2026-12-02"),
            a("CHANGES_REQUESTED", "", "2026-12-04"),
            a("APPROVED", "", "2026-12-05"),
        ]);
        let l = conversation(&c, &r);
        let vus: Vec<_> = l.iter().map(|m| (&*m.texte, m.avis)).collect();
        assert_eq!(
            vus,
            [
                ("À voir", None),
                ("Merci", None),
                ("", Some("changements")),
                ("", Some("approuve"))
            ]
        );
        assert_eq!((&*l[0].auteur, &*l[1].auteur), ("lou", "ada"));
    }

    #[test]
    fn only_the_allowed_ways_to_merge_are_offered() {
        let d = json!({ "allow_merge_commit": false, "allow_squash_merge": true, "allow_rebase_merge": false });
        assert_eq!(methodes(&d), ["squash"]);
        assert_eq!(methodes(&json!({})), ["merge", "squash", "rebase"]);
    }

    #[test]
    fn a_log_is_cut_around_its_last_error() {
        let j = "\u{feff}2026-12-28T10:00:00.1234567Z ##[group]Essais\n2026-12-28T10:00:01.0Z \u{1b}[31;1mrouge\u{1b}[0m fin  \n2026-12-28T10:00:02.0Z ##[error]Process completed with exit code 1.\n2026-12-28T10:00:03.0Z Ménage\n";
        assert_eq!(
            utile(j.as_bytes()),
            "Essais\nrouge fin\nProcess completed with exit code 1."
        );
        let long: String = (1..=200).map(|i| format!("l{i}\n")).collect();
        let vu = utile(long.as_bytes());
        assert!(vu.starts_with("l51\n") && vu.ends_with("\nl200"), "{vu}");
        assert_eq!(utile("é".repeat(600).as_bytes()).len(), 1000);
        assert_eq!(utile(b""), "");
    }
}
