//! Lire ce que Git écrit pour les machines (`status --porcelain=v2 -z`,
//! `diff-tree --raw --numstat -z`, `log -z`…). Un nom de fichier est une suite
//! d'octets : ses octets sont gardés à côté du texte que l'interface montre.

use binome_langue::tr;
use serde::Serialize;

/// Ce qui est arrivé à un fichier depuis le dernier commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Genre {
    Cree,
    Modifie,
    Supprime,
    Renomme,
    Conflit,
}

impl Genre {
    pub(super) fn mot(self) -> &'static str {
        match self {
            Genre::Cree => tr!("créé"),
            Genre::Modifie => tr!("modifié"),
            Genre::Supprime => tr!("supprimé"),
            Genre::Renomme => tr!("renommé"),
            Genre::Conflit => tr!("en conflit"),
        }
    }
}

/// Un fichier changé depuis le dernier commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Fichier {
    pub(crate) chemin: String,
    pub(crate) genre: Genre,
    /// Son ancien nom, s'il est renommé.
    pub(crate) de: Option<String>,
    /// Ses octets, et ceux de son ancien nom.
    #[serde(skip)]
    pub(super) brut: Vec<u8>,
    #[serde(skip)]
    pub(super) de_brut: Option<Vec<u8>>,
    /// Le contenu du dernier commit.
    #[serde(skip)]
    pub(super) avant: Option<String>,
    /// `git add` le trouve : il est sur le disque ou dans l'index.
    #[serde(skip)]
    pub(super) a_ajouter: bool,
}

impl Fichier {
    fn nouveau(brut: &[u8], genre: Genre) -> Self {
        Self {
            chemin: texte(brut),
            genre,
            de: None,
            brut: brut.to_vec(),
            de_brut: None,
            avant: None,
            a_ajouter: true,
        }
    }
}

/// `git status`, lu.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Statut {
    /// Le dernier commit ; `None` : le dépôt n'en a pas encore.
    pub(super) tete: Option<String>,
    /// `None` : aucune branche (« HEAD détachée »).
    pub(super) branche: Option<String>,
    /// En avance et en retard sur la branche distante suivie.
    pub(super) ecart: Option<(usize, usize)>,
    pub(super) fichiers: Vec<Fichier>,
}

fn texte(octets: &[u8]) -> String {
    String::from_utf8_lossy(octets).into_owned()
}

/// Les morceaux séparés par des NUL.
fn morceaux(octets: &[u8]) -> impl Iterator<Item = &[u8]> {
    octets.split(|b| *b == 0).filter(|m| !m.is_empty())
}

/// `n` champs séparés par une espace, puis le reste (un chemin).
fn champs(ligne: &[u8], n: usize) -> Option<(Vec<String>, &[u8])> {
    let mut parts = ligne.splitn(n + 1, |b| *b == b' ');
    let champs: Vec<String> = parts.by_ref().take(n).map(texte).collect();
    parts.next().map(|chemin| (champs, chemin))
}

fn absent(mode: &str) -> bool {
    mode.bytes().all(|b| b == b'0')
}

/// `git status --porcelain=v2 --branch -z`. Une ligne inconnue est sautée.
pub(super) fn statut(octets: &[u8]) -> Statut {
    let mut s = Statut::default();
    let mut suite = morceaux(octets);
    while let Some(ligne) = suite.next() {
        let Some((sorte, reste)) = ligne.split_at_checked(2) else {
            continue;
        };
        match sorte {
            b"# " => entete(&mut s, &texte(reste)),
            b"1 " => s.fichiers.extend(change(reste)),
            b"2 " => s
                .fichiers
                .extend(suite.next().and_then(|de| renomme(reste, de))),
            b"u " => {
                if let Some((_, chemin)) = champs(reste, 9) {
                    s.fichiers.push(Fichier::nouveau(chemin, Genre::Conflit));
                }
            }
            // Un dossier non suivi est un autre dépôt, posé dans celui-ci.
            b"? " if !reste.ends_with(b"/") => non_suivi(&mut s.fichiers, reste),
            _ => {}
        }
    }
    s.fichiers.sort_by(|a, b| a.brut.cmp(&b.brut));
    s
}

fn entete(s: &mut Statut, ligne: &str) {
    let Some((nom, valeur)) = ligne.split_once(' ') else {
        return;
    };
    match nom {
        "branch.oid" => s.tete = Some(valeur.to_string()).filter(|v| v != "(initial)"),
        "branch.head" => s.branche = Some(valeur.to_string()).filter(|v| v != "(detached)"),
        "branch.ab" => {
            s.ecart = valeur.split_once(' ').and_then(|(avance, retard)| {
                let avance = avance.strip_prefix('+')?.parse().ok()?;
                Some((avance, retard.strip_prefix('-')?.parse().ok()?))
            })
        }
        _ => {}
    }
}

/// `XY sub mH mI mW hH hI chemin` : modes dans le commit, l'index et le disque.
fn change(reste: &[u8]) -> Option<Fichier> {
    let (c, chemin) = champs(reste, 7)?;
    let (commit, index, disque) = (absent(&c[2]), absent(&c[3]), absent(&c[4]));
    let genre = match (commit, disque) {
        // Ajouté puis effacé : rien n'a changé depuis le commit.
        (true, true) => return None,
        (true, false) => Genre::Cree,
        (false, true) => Genre::Supprime,
        (false, false) => Genre::Modifie,
    };
    Some(Fichier {
        avant: (!commit).then(|| c[5].clone()),
        a_ajouter: !(index && disque),
        ..Fichier::nouveau(chemin, genre)
    })
}

/// `XY sub mH mI mW hH hI Xscore chemin`, puis l'ancien chemin.
fn renomme(reste: &[u8], de: &[u8]) -> Option<Fichier> {
    let (c, chemin) = champs(reste, 8)?;
    let nouveau = Fichier {
        avant: Some(c[5].clone()),
        ..Fichier::nouveau(chemin, Genre::Renomme)
    };
    let (copie, efface) = (c[7].starts_with('C'), absent(&c[4]));
    if copie {
        return (!efface).then(|| Fichier::nouveau(chemin, Genre::Cree));
    }
    if efface {
        // Renommé puis effacé : il ne reste que l'ancien, supprimé.
        return Some(Fichier {
            avant: nouveau.avant,
            a_ajouter: false,
            ..Fichier::nouveau(de, Genre::Supprime)
        });
    }
    Some(Fichier {
        de: Some(texte(de)),
        de_brut: Some(de.to_vec()),
        ..nouveau
    })
}

/// Un fichier hors de l'index : neuf, ou retiré de l'index mais encore là.
fn non_suivi(fichiers: &mut Vec<Fichier>, chemin: &[u8]) {
    match fichiers.iter_mut().find(|f| f.brut == chemin) {
        Some(f) => {
            f.genre = Genre::Modifie;
            f.a_ajouter = true;
        }
        None => fichiers.push(Fichier::nouveau(chemin, Genre::Cree)),
    }
}

/// Un commit de la liste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Commit {
    pub(crate) id: String,
    pub(crate) titre: String,
    pub(crate) auteur: String,
    pub(crate) quand: String,
    pub(crate) pousse: bool,
}

/// Le format de `git log` que lit [`commits`].
pub(super) const FORMAT: &str = "--format=%H%x1f%cI%x1f%an%x1f%s";

/// `git log -z` au format [`FORMAT`] ; `restent` : ceux que le distant n'a pas.
pub(super) fn commits(octets: &[u8], restent: &str) -> Vec<Commit> {
    let restent: std::collections::HashSet<&str> = restent.lines().collect();
    morceaux(octets)
        .filter_map(|m| {
            let m = texte(m);
            let mut parts = m.splitn(4, '\x1f').map(String::from);
            let (id, quand, auteur) = (parts.next()?, parts.next()?, parts.next()?);
            Some(Commit {
                titre: parts.next()?,
                pousse: !restent.contains(id.as_str()),
                id,
                auteur,
                quand,
            })
        })
        .collect()
}

/// Un fichier d'un commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Changement {
    pub(crate) chemin: String,
    pub(crate) genre: Genre,
    pub(crate) plus: usize,
    pub(crate) moins: usize,
    /// Un texte, dont la différence se montre.
    pub(crate) garde: bool,
    /// Les contenus d'avant et d'après.
    #[serde(skip)]
    pub(super) ids: (Option<String>, Option<String>),
}

/// `git diff-tree --raw --numstat -z` : d'abord `:modes empreintes genre`, NUL,
/// chemin ; puis `plus⇥moins⇥chemin` (`-` : un binaire).
pub(super) fn changements(octets: &[u8]) -> Vec<Changement> {
    let mut liste: Vec<(Vec<u8>, Changement)> = Vec::new();
    let mut suite = morceaux(octets);
    while let Some(m) = suite.next() {
        if m.starts_with(b":") {
            let Some(chemin) = suite.next() else { break };
            let tete = texte(m);
            let c: Vec<&str> = tete.split(' ').collect();
            let [_, _, avant, apres, sorte] = c[..] else {
                continue;
            };
            let id = |h: &str| (!absent(h)).then(|| h.to_string());
            let changement = Changement {
                chemin: texte(chemin),
                genre: match sorte {
                    "A" => Genre::Cree,
                    "D" => Genre::Supprime,
                    _ => Genre::Modifie,
                },
                plus: 0,
                moins: 0,
                garde: false,
                ids: (id(avant), id(apres)),
            };
            liste.push((chemin.to_vec(), changement));
            continue;
        }
        let mut c = m.splitn(3, |b| *b == b'\t');
        let (Some(plus), Some(moins), Some(chemin)) = (c.next(), c.next(), c.next()) else {
            continue;
        };
        if let Some((_, f)) = liste.iter_mut().find(|(brut, _)| brut == chemin)
            && let (Ok(plus), Ok(moins)) = (texte(plus).parse(), texte(moins).parse())
        {
            (f.plus, f.moins, f.garde) = (plus, moins, true);
        }
    }
    liste.into_iter().map(|(_, c)| c).collect()
}

/// `git config -z --get-regexp` : des paires clé, valeur.
pub(super) fn config(octets: &[u8]) -> Vec<(String, String)> {
    morceaux(octets)
        .map(texte)
        .map(|m| match m.split_once('\n') {
            Some((cle, valeur)) => (cle.to_string(), valeur.to_string()),
            // Une clé sans valeur.
            None => (m, String::new()),
        })
        .collect()
}

/// Où l'on pousse : l'adresse d'envoi prime.
pub(super) const ENVOI: [&str; 2] = ["pushurl", "url"];
/// D'où l'on récupère.
pub(super) const LECTURE: [&str; 2] = ["url", "pushurl"];

/// La branche du distant que suit `branche`, si le dépôt le dit.
pub(super) fn amont(config: &[(String, String)], branche: &str) -> Option<String> {
    let cle = format!("branch.{branche}.merge");
    let (_, v) = config.iter().rfind(|(k, _)| *k == cle)?;
    v.strip_prefix("refs/heads/").map(String::from)
}

/// Le distant où pousse `branche` et son adresse : celui qu'elle suit, sinon
/// `origin`, sinon le seul qui existe. `champs` : l'adresse cherchée, par ordre
/// de préférence ([`ENVOI`] ou [`LECTURE`]).
pub(super) fn distant(
    config: &[(String, String)],
    branche: &str,
    champs: [&str; 2],
) -> Option<(String, String)> {
    let adresse = |nom: &str| {
        champs.iter().find_map(|champ| {
            let cle = format!("remote.{nom}.{champ}");
            config.iter().find(|(k, _)| *k == cle).map(|(_, v)| v)
        })
    };
    let suivi = format!("branch.{branche}.remote");
    let suivi = config
        .iter()
        .rfind(|(k, _)| *k == suivi)
        .map(|(_, v)| v.as_str());
    let premier = config.iter().find_map(|(k, _)| {
        let nom = k.strip_prefix("remote.")?;
        nom.strip_suffix(".pushurl").or(nom.strip_suffix(".url"))
    });
    [suivi, Some("origin"), premier]
        .into_iter()
        .flatten()
        .find_map(|nom| Some((nom.to_string(), adresse(nom)?.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(lignes: &[&str]) -> Vec<u8> {
        lignes
            .iter()
            .flat_map(|l| [l.as_bytes(), b"\0"].concat())
            .collect()
    }

    const H: &str = "1111111111111111111111111111111111111111";
    const Z: &str = "0000000000000000000000000000000000000000";

    fn genres(s: &Statut) -> Vec<(&str, Genre, bool)> {
        s.fichiers
            .iter()
            .map(|f| (f.chemin.as_str(), f.genre, f.a_ajouter))
            .collect()
    }

    #[test]
    fn a_status_says_where_the_branch_is() {
        let s = statut(&z(&[
            &format!("# branch.oid {H}"),
            "# branch.head feat/a",
            "# branch.upstream origin/feat/a",
            "# branch.ab +2 -13",
        ]));
        assert_eq!(s.tete.as_deref(), Some(H));
        assert_eq!(s.branche.as_deref(), Some("feat/a"));
        assert_eq!(s.ecart, Some((2, 13)));
        let s = statut(&z(&[
            "# branch.oid (initial)",
            "# branch.head (detached)",
            "#",
        ]));
        assert_eq!(s, Statut::default());
        // Rien n'est supposé juste.
        assert_eq!(
            statut(&z(&[
                "# branch.ab x",
                "# branch.ab +a -b",
                "1 .M",
                "2 R.",
                "u "
            ])),
            Statut::default()
        );
    }

    #[test]
    fn each_file_says_what_happened_since_the_commit() {
        let l = |xy: &str, mh: &str, mi: &str, mw: &str, nom: &str| {
            format!("1 {xy} N... {mh} {mi} {mw} {H} {H} {nom}")
        };
        let s = statut(&z(&[
            &l(".M", "100644", "100644", "100644", "z modifié"),
            &l("A.", "000000", "100644", "100644", "a"),
            &l("AD", "000000", "100644", "000000", "ajouté puis effacé"),
            &l(".D", "100644", "100644", "000000", "b"),
            &l("D.", "100644", "000000", "000000", "c"),
            &l("D.", "100644", "000000", "000000", "encore là"),
            "? encore là",
            "? neuf\nbizarre",
            "? autre-depot/",
            "! ignoré",
            &format!("u UU N... 100644 100644 100644 100644 {H} {H} {H} en conflit"),
        ]));
        assert_eq!(
            genres(&s),
            [
                ("a", Genre::Cree, true),
                ("b", Genre::Supprime, true),
                ("c", Genre::Supprime, false),
                ("en conflit", Genre::Conflit, true),
                ("encore là", Genre::Modifie, true),
                ("neuf\nbizarre", Genre::Cree, true),
                ("z modifié", Genre::Modifie, true),
            ]
        );
        let avant: Vec<bool> = s.fichiers.iter().map(|f| f.avant.is_some()).collect();
        assert_eq!(avant, [false, true, true, false, true, false, true]);
        assert_eq!(s.fichiers[1].avant.as_deref(), Some(H));
    }

    #[test]
    fn a_renamed_file_keeps_its_old_name() {
        let l = |xy: &str, mw: &str, score: &str, nom: &str| {
            format!("2 {xy} N... 100644 100644 {mw} {H} {H} {score} {nom}")
        };
        let s = statut(&z(&[
            &l("R.", "100644", "R100", "neuf"),
            "vieux",
            &l("RD", "000000", "R100", "effacé"),
            "avant",
            &l("C.", "100644", "C075", "copie"),
            "source",
            &l("CD", "000000", "C075", "rien"),
            "source",
        ]));
        assert_eq!(
            genres(&s),
            [
                ("avant", Genre::Supprime, false),
                ("copie", Genre::Cree, true),
                ("neuf", Genre::Renomme, true),
            ]
        );
        assert_eq!(s.fichiers[0].avant.as_deref(), Some(H));
        assert_eq!((&s.fichiers[1].de, &s.fichiers[1].avant), (&None, &None));
        assert_eq!(s.fichiers[2].de.as_deref(), Some("vieux"));
        assert_eq!(s.fichiers[2].de_brut.as_deref(), Some(&b"vieux"[..]));
        assert_eq!(s.fichiers[2].avant.as_deref(), Some(H));
        let json = serde_json::to_value(&s.fichiers[2]).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "chemin": "neuf", "genre": "renomme", "de": "vieux" })
        );
    }

    #[test]
    fn a_name_keeps_its_bytes() {
        let s = statut(b"? a\xff\0");
        assert_eq!(s.fichiers[0].chemin, "a\u{fffd}");
        assert_eq!(s.fichiers[0].brut, b"a\xff");
    }

    #[test]
    fn commits_say_if_they_are_pushed() {
        let log = z(&[
            "aa\x1f2026-12-25T10:00:00+01:00\x1fAda\x1fTitre \x1f bizarre",
            "bb\x1f2026-12-24T10:00:00+01:00\x1fBob\x1f",
            "illisible",
        ]);
        let lus = commits(&log, "aa\ncc\n");
        assert_eq!(lus.len(), 2);
        assert_eq!(
            lus[0],
            Commit {
                id: "aa".into(),
                titre: "Titre \x1f bizarre".into(),
                auteur: "Ada".into(),
                quand: "2026-12-25T10:00:00+01:00".into(),
                pousse: false,
            }
        );
        assert_eq!((&*lus[1].titre, lus[1].pousse), ("", true));
    }

    #[test]
    fn a_commit_lists_its_files_and_their_lines() {
        let l = |a: &str, b: &str, sorte: &str| format!(":100644 100644 {a} {b} {sorte}");
        let lus = changements(&z(&[
            &l(Z, H, "A"),
            "neuf",
            &l(H, Z, "D"),
            "vieux",
            &l(H, H, "M"),
            "image",
            "3\t0\tneuf",
            "0\t2\tvieux",
            "-\t-\timage",
            "1\t1\tinconnu",
            "1\t1",
        ]));
        let vus: Vec<_> = lus
            .iter()
            .map(|c| (&*c.chemin, c.genre, c.plus, c.moins, c.garde))
            .collect();
        assert_eq!(
            vus,
            [
                ("neuf", Genre::Cree, 3, 0, true),
                ("vieux", Genre::Supprime, 0, 2, true),
                ("image", Genre::Modifie, 0, 0, false),
            ]
        );
        assert_eq!(lus[0].ids, (None, Some(H.to_string())));
        assert_eq!(lus[1].ids, (Some(H.to_string()), None));
        assert_eq!(changements(&z(&[":x", "a", ":y"])), []);
    }

    #[test]
    fn the_remote_is_the_one_the_branch_follows() {
        let c = |lignes: &[&str]| config(&z(lignes));
        let deux = c(&[
            "remote.amont.url\nhttps://a/1",
            "remote.origin.url\nhttps://a/2",
            "branch.main.remote\namont",
            "core.bare",
        ]);
        assert_eq!(deux[3], ("core.bare".to_string(), String::new()));
        let vers = |c: &[(String, String)], b: &str| {
            distant(c, b, ENVOI).map(|(nom, adresse)| format!("{nom} {adresse}"))
        };
        assert_eq!(vers(&deux, "main").as_deref(), Some("amont https://a/1"));
        assert_eq!(vers(&deux, "autre").as_deref(), Some("origin https://a/2"));
        assert_eq!(
            vers(&deux[..1], "autre").as_deref(),
            Some("amont https://a/1")
        );
        let envoi = c(&["remote.x.url\nhttps://a/1", "remote.x.pushurl\nhttps://a/3"]);
        assert_eq!(vers(&envoi, "main").as_deref(), Some("x https://a/3"));
        assert_eq!(vers(&envoi[1..], "main").as_deref(), Some("x https://a/3"));
        assert_eq!(vers(&[], "main"), None);
        // Lire et pousser peuvent avoir deux adresses.
        let lue = |c| distant(c, "main", LECTURE).unwrap().1;
        assert_eq!(
            (lue(&envoi), lue(&envoi[1..])),
            ("https://a/1".into(), "https://a/3".into())
        );
        let suivie = c(&[
            "branch.b.merge\nrefs/heads/tronc",
            "branch.c.merge\nrefs/tags/x",
        ]);
        assert_eq!(amont(&suivie, "b").as_deref(), Some("tronc"));
        assert_eq!((amont(&suivie, "c"), amont(&suivie, "d")), (None, None));
    }

    #[test]
    fn each_change_has_a_word() {
        let mots = [
            Genre::Cree,
            Genre::Modifie,
            Genre::Supprime,
            Genre::Renomme,
            Genre::Conflit,
        ]
        .map(Genre::mot);
        assert_eq!(
            mots,
            ["créé", "modifié", "supprimé", "renommé", "en conflit"]
        );
    }
}
