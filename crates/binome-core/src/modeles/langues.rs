//! Les traductions des modèles livrés (`livres/<id>/en.json`, voir
//! `docs/langues.md` § 5) : les textes du modèle, et ceux de la carte, qui les
//! reçoit dans son manifeste.

use binome_langue::donnees::{self, ParLangue, Textes};
use serde_json::{Value, json};

use super::Modele;
use super::livres::francais;

/// `(modèle, langue, catalogue)`.
const TRADUCTIONS: [(&str, &str, &str); 30] = [
    ("apercu", "en", include_str!("../../livres/apercu/en.json")),
    (
        "appareil-electronique",
        "en",
        include_str!("../../livres/appareil-electronique/en.json"),
    ),
    ("code", "en", include_str!("../../livres/code/en.json")),
    (
        "connaissances",
        "en",
        include_str!("../../livres/connaissances/en.json"),
    ),
    (
        "croquis",
        "en",
        include_str!("../../livres/croquis/en.json"),
    ),
    ("debat", "en", include_str!("../../livres/debat/en.json")),
    (
        "diagramme",
        "en",
        include_str!("../../livres/diagramme/en.json"),
    ),
    (
        "electronique",
        "en",
        include_str!("../../livres/electronique/en.json"),
    ),
    ("equipe", "en", include_str!("../../livres/equipe/en.json")),
    (
        "fichier",
        "en",
        include_str!("../../livres/fichier/en.json"),
    ),
    (
        "file-de-taches",
        "en",
        include_str!("../../livres/file-de-taches/en.json"),
    ),
    ("flux", "en", include_str!("../../livres/flux/en.json")),
    (
        "graphique",
        "en",
        include_str!("../../livres/graphique/en.json"),
    ),
    ("hublot", "en", include_str!("../../livres/hublot/en.json")),
    ("idees", "en", include_str!("../../livres/idees/en.json")),
    ("image", "en", include_str!("../../livres/image/en.json")),
    ("kanban", "en", include_str!("../../livres/kanban/en.json")),
    (
        "methodes",
        "en",
        include_str!("../../livres/methodes/en.json"),
    ),
    (
        "navigateur",
        "en",
        include_str!("../../livres/navigateur/en.json"),
    ),
    (
        "predictions",
        "en",
        include_str!("../../livres/predictions/en.json"),
    ),
    (
        "qualite",
        "en",
        include_str!("../../livres/qualite/en.json"),
    ),
    ("quiz", "en", include_str!("../../livres/quiz/en.json")),
    (
        "recherche",
        "en",
        include_str!("../../livres/recherche/en.json"),
    ),
    ("rust", "en", include_str!("../../livres/rust/en.json")),
    (
        "tableau",
        "en",
        include_str!("../../livres/tableau/en.json"),
    ),
    (
        "terminal",
        "en",
        include_str!("../../livres/terminal/en.json"),
    ),
    (
        "thermique",
        "en",
        include_str!("../../livres/thermique/en.json"),
    ),
    (
        "tournoi",
        "en",
        include_str!("../../livres/tournoi/en.json"),
    ),
    ("vue-2d", "en", include_str!("../../livres/vue-2d/en.json")),
    ("vue-3d", "en", include_str!("../../livres/vue-3d/en.json")),
];

/// Le modèle dont celui-ci reprend la carte : il en reprend aussi les textes.
const MEME_CARTE: [(&str, &str); 1] = [("file-de-taches", "kanban")];

static LIVRES: ParLangue<Vec<Modele>> =
    ParLangue::new(|code| francais().into_iter().map(|m| traduit(m, code)).collect());

/// Les modèles livrés dans la langue de Binome.
pub fn livres() -> &'static [Modele] {
    LIVRES.lire()
}

/// Les mêmes dans la langue `code`.
pub fn livres_en(code: &str) -> &'static [Modele] {
    LIVRES.lire_en(code)
}

/// Le catalogue d'un modèle dans la langue `code`.
fn catalogue(id: &str, code: &str) -> Textes {
    TRADUCTIONS
        .iter()
        .find(|(i, c, _)| *i == id && *c == code)
        .map(|(_, _, json)| donnees::catalogue(json))
        .unwrap_or_default()
}

fn carte_de(id: &str) -> &str {
    MEME_CARTE
        .iter()
        .find(|(i, _)| *i == id)
        .map_or(id, |(_, c)| c)
}

/// Le modèle dans la langue `code`. Son code et son manifeste sont les mêmes
/// partout : une carte garde ainsi son empreinte et suit la langue.
fn traduit(m: Modele, code: &str) -> Modele {
    let mut v = json!(m);
    donnees::traduire(&mut v, "", &catalogue(&m.id, code));
    let mut m: Modele = serde_json::from_value(v).unwrap_or(m);
    for (id, langue, json) in TRADUCTIONS {
        if id != carte_de(&m.id) {
            continue;
        }
        let mut textes = donnees::catalogue(json);
        // Un saut de ligne s'écrit autrement dans le code.
        textes.retain(|t, _| {
            m.js.contains(&t.replace('\n', "\\n")) || m.html.contains(&t.replace('\n', "&#10;"))
        });
        if !textes.is_empty() {
            if m.manifeste.is_null() {
                m.manifeste = json!({});
            }
            m.manifeste["textes"][langue] = Value::Object(textes);
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les textes qu'une carte fait traduire : ceux de `binome.texte("…")` et
    /// `binome.accord(n, "…")`, et ce que le pont traduit dans sa page.
    fn textes_du_code(html: &str, js: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (appel, rang) in [("binome.texte(", 0), ("binome.accord(", 1)] {
            for (i, _) in js.match_indices(appel) {
                let texte = argument(&js[i + appel.len()..], rang)
                    .unwrap_or_else(|| panic!("un texte écrit sur place après {}", &js[i..i + 60]));
                out.push(texte);
            }
        }
        for morceau in html.split('<').skip(1) {
            let (balise, texte) = morceau.split_once('>').expect("une balise fermée");
            for a in ["title=\"", "aria-label=\"", "placeholder=\""] {
                if let Some((_, v)) = balise.split_once(a) {
                    out.push(v[..v.find('"').unwrap()].replace("&#10;", "\n"));
                }
            }
            out.push(texte.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        out.retain(|t| t.chars().any(char::is_alphabetic));
        out
    }

    /// Le texte entre guillemets de l'argument `rang` d'un appel.
    fn argument(suite: &str, rang: usize) -> Option<String> {
        let (mut niveau, mut vus, mut debut) = (0, 0, 0);
        for (i, c) in suite.char_indices() {
            if vus == rang {
                break;
            }
            match c {
                '(' | '[' => niveau += 1,
                ')' | ']' => niveau -= 1,
                ',' if niveau == 0 => {
                    vus += 1;
                    debut = i + 1;
                }
                _ => {}
            }
        }
        let texte = suite[debut..].trim_start().strip_prefix('"')?;
        Some(texte[..texte.find('"')?].replace("\\n", "\n"))
    }

    #[test]
    fn the_texts_of_a_card_are_found_in_its_code() {
        assert_eq!(
            textes_du_code(
                "<p title=\"Ici&#10;là\">Bon <b>jour\n  toi</b></p><i>×</i>",
                "binome.texte(\"a\\nb\"); binome.accord(f(a, [b]),\n \"{n} mot\", \"{n} mots\")"
            ),
            ["a\nb", "{n} mot", "Ici\nlà", "Bon", "jour toi"]
        );
    }

    #[test]
    fn every_shipped_text_has_its_translation() {
        let mut fautes = Vec::new();
        for m in francais() {
            let aussi = if carte_de(&m.id) == m.id {
                textes_du_code(&m.html, &m.js)
            } else {
                Vec::new()
            };
            for (_, langue, json) in TRADUCTIONS.iter().filter(|t| t.0 == m.id) {
                let fichier = format!("crates/binome-core/livres/{}/{langue}.json", m.id);
                let textes: Textes = serde_json::from_str(json).expect(&fichier);
                fautes.extend(donnees::fautes(&json!(m), "", &aussi, &textes, &fichier));
            }
            assert!(TRADUCTIONS.iter().any(|t| t.0 == m.id), "{}", m.id);
        }
        assert!(fautes.is_empty(), "{}", fautes.join("\n"));
    }

    #[test]
    fn a_shipped_card_is_the_same_in_every_language() {
        let mut traduits = 0;
        for (a, b) in livres_en("fr").iter().zip(livres_en("en")) {
            assert_eq!(a.code(), b.code(), "{}", a.id);
            assert_eq!(a.manifeste, b.manifeste, "{}", a.id);
            assert_eq!((&a.id, a.version), (&b.id, b.version));
            assert_eq!(&Modele::lire(&json!(b)).unwrap(), b);
            traduits += usize::from(a.description != b.description);
            // Une carte qui a du code a ses textes.
            assert_eq!(
                a.js.is_empty(),
                a.manifeste.get("textes").is_none(),
                "{}",
                a.id
            );
        }
        assert_eq!(traduits, livres().len());
        // Ces textes sont les siens, tous ceux que son code fait traduire.
        for m in livres_en("en").iter().filter(|m| !m.js.is_empty()) {
            let siens = catalogue(carte_de(&m.id), "en");
            for t in textes_du_code(&m.html, &m.js) {
                assert_eq!(
                    m.manifeste["textes"]["en"].get(&t),
                    siens.get(&t),
                    "{} : {t}",
                    m.id
                );
            }
        }
        let nom = |code, id: &str| {
            let m = livres_en(code).iter().find(|m| m.id == id).unwrap();
            m.nom.clone()
        };
        assert_eq!(nom("fr", "file-de-taches"), "File de tâches");
        assert_eq!(nom("en", "file-de-taches"), "Task queue");
    }
}
