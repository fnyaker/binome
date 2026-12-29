//! Les essais de l'outil, sur de petits bouts de source.

use serde_json::json;

use super::catalogue::{defaut, ecrit};
use super::cles::cles;
use super::constantes::{Portee, modules_de_test, usages};
use super::reperer::{remplacer, reperer};

/// Les textes d'un corps de fonction, et si l'outil sait les remplacer.
fn vus(corps: &str) -> Vec<(String, bool)> {
    dans(&format!("fn f() {{\n{corps}\n}}"))
}

fn dans(source: &str) -> Vec<(String, bool)> {
    let l = reperer(source).unwrap();
    l.into_iter()
        .map(|r| (r.texte.clone(), r.pourquoi.is_none()))
        .collect()
}

fn attendus(l: &[(&str, bool)]) -> Vec<(String, bool)> {
    l.iter().map(|(t, a)| (t.to_string(), *a)).collect()
}

/// Le corps d'une fonction après remplacement.
fn neuf(corps: &str) -> String {
    let r = remplacer(&format!("fn f() {{ {corps} }}")).unwrap();
    let debut = r.find("fn f() { ").unwrap() + "fn f() { ".len();
    r[debut..r.len() - 2].to_string()
}

fn a_la_main(corps: &str) {
    let source = format!("fn f() {{ {corps} }}");
    let l = dans(&source);
    assert!(!l.is_empty(), "rien vu : {corps}");
    assert!(l.iter().all(|(_, a)| !a), "automatique : {corps} {l:?}");
    assert_eq!(remplacer(&source).unwrap(), source);
}

// ————— Repérer —————

#[test]
fn voit_les_textes_pas_les_mots_de_la_machine() {
    assert_eq!(
        vus(
            r#"let a = "Rien à lire"; let b = "encre"; let c = "fil-de-fer"; let d = "Aucun fichier."; let e = "Content-Type";"#
        ),
        attendus(&[("Rien à lire", true), ("Aucun fichier.", true)])
    );
    for machine in [
        "https://exemple.org/Un",
        "/données/projets",
        "réglages.json",
        "SELECT le FROM la WHERE un = ?",
        "text/html; charset=utf-8",
        "%Y-%m-%d",
        "<p>Un été</p>",
        "Bearer {x}",
        "{x}/{y}",
        "a_la_main",
        "during a merge",
        "{x} data: blob:",
        "function (v) { return 'désactivé'; }",
        "(v) => { return 'désactivé'; }",
        "Option::is_none",
        "Page.navigate",
        "Bad gateway",
        "projet = ? AND agent = ?",
    ] {
        assert_eq!(vus(&format!("g({machine:?});")), [], "{machine}");
    }
}

#[test]
fn ne_lit_ni_docs_ni_journal_ni_tests() {
    assert_eq!(
        dans(
            r#"
//! Un été.
/// Un été.
#[serde(rename = "été")]
struct A;
fn f() {
    tracing::warn!("été raté : {e}");
    info!("Un été", x = "été");
    panic!("Un été");
    assert!(x, "Un été");
    x.expect("un été");
    unreachable!("l'été");
    Command::new("été").arg("Un été");
}
#[cfg(test)]
mod tests { fn g() { h("Un été"); } }
#[cfg(all(test, unix))]
fn g() { h("Un été"); }
#[test]
fn h() { h("Un été"); }
"#
        ),
        []
    );
}

#[test]
fn voit_une_phrase_courte_sans_accent() {
    let textes: Vec<String> = vus(
        r#"format!("ligne {n}"); format!("illisibles : {l}"); format!("chip {x}"); format!("{n} lignes"); format!("{x} {y}");"#,
    )
    .into_iter()
    .map(|t| t.0)
    .collect();
    assert_eq!(textes, ["ligne {n}", "illisibles : {l}", "{n} lignes"]);
}

#[test]
fn voit_les_mots_courants_de_l_interface() {
    for texte in [
        "Projet introuvable.",
        "Premier message inattendu.",
        "Canevas principal",
        "Canevas",
        "adresse attendue",
        "(canevas vide)",
    ] {
        assert_eq!(
            vus(&format!("g({texte:?});")),
            attendus(&[(texte, true)]),
            "{texte}"
        );
    }
    // Un seul de ces mots, en minuscules, est plus souvent une clé.
    assert_eq!(vus(r#"g("canevas"); g("carte");"#), []);
}

#[test]
fn voit_un_mot_seul_a_cote_d_un_texte() {
    assert_eq!(
        vus(r#"match x { A => "Terminal", B => "Git", C => "Recherche et mémoire" }"#),
        attendus(&[
            ("Terminal", true),
            ("Git", true),
            ("Recherche et mémoire", true)
        ])
    );
    assert_eq!(
        vus(r#"let a = if ok { "Déjà fait" } else { "fini" };"#),
        attendus(&[("Déjà fait", true), ("fini", true)])
    );
    assert_eq!(
        vus(r#"match x { A => "prêt", B => "arrêté", C => "ouvert", _ => "" }"#),
        attendus(&[("prêt", true), ("arrêté", true), ("ouvert", true)])
    );
    // Dans une table, chaque colonne se juge à part.
    assert_eq!(
        dans(
            r#"const A: [(&str, &str); 3] = [("lire", "Lit un été"), ("poser", "Déposé"), ("ouvrir", "Terminal")];"#
        ),
        attendus(&[("Lit un été", true), ("Déposé", true), ("Terminal", true)])
    );
}

#[test]
fn les_cles_json_ne_sont_pas_des_textes() {
    assert_eq!(
        vus(
            r#"json!({ "été": x, "type": "string", "a": { "description": "Un été" }, "b": [null, "Un hiver est là", format!("Au plus {n} étés.")] });"#
        ),
        attendus(&[
            ("Un été", true),
            ("Un hiver est là", true),
            ("Au plus {n} étés.", true)
        ])
    );
}

#[test]
fn un_texte_compare_se_reprend_a_la_main() {
    for corps in [
        r#"if nom == "Mémoire" {}"#,
        r#"nom.starts_with("Un été");"#,
        r#"match x { "Un été" => 1, _ => 2 }"#,
        r#"matches!(x, "Un été" | "Mémoire");"#,
        r#"["Un été", "Déjà", "là"].contains(&x);"#,
        // Le même texte, écrit ici et comparé là.
        r#"g("Mémoire"); if nom == "Mémoire" {}"#,
    ] {
        a_la_main(corps);
    }
}

#[test]
fn ne_voit_plus_ce_qui_est_traduit() {
    assert_eq!(
        vus(
            r#"tr!("Aucun été"); trn!(n, "{n} été", "{n} étés", x = "Un été."); tr!("Il a {}", h("Été")); dire(texte!("Été"));"#
        ),
        attendus(&[("Un été.", true), ("Été", true)])
    );
}

#[test]
fn laisse_ce_qui_est_marque_avec_sa_raison() {
    assert_eq!(
        vus("// pas-un-texte : un nom,\n// donné par Git\ng(\"Été\");\ng(\"Déjà\");"),
        attendus(&[("Déjà", true)])
    );
    assert_eq!(
        vus("// pas-un-texte :\ng(\"Déjà\");"),
        attendus(&[("Déjà", true)])
    );
    // Devant une constante ou une fonction, il la couvre entière.
    assert_eq!(
        dans(
            "/// Doc.\n// pas-un-texte : des mots du français\nconst A: [&str; 2] = [\n    \"été\",\n    \"là\",\n];\nconst B: &str = \"été\";"
        ),
        attendus(&[("été", true)])
    );
}

#[test]
fn les_erreurs_de_thiserror_et_les_macros_d_ecriture_sont_a_la_main() {
    assert_eq!(
        dans(
            r#"enum E { #[error("projet introuvable : {0}")] A(String), #[error("{0}")] B(String) }"#
        ),
        attendus(&[("projet introuvable : {0}", false)])
    );
    for corps in [
        r#"bail!("Un été {x}.");"#,
        r#"println!("Un été.");"#,
        r#"write!(f, "Un été.")?;"#,
        r#"g(concat!("Un été ", "là."));"#,
        r#"return Err(anyhow!("Un été."));"#,
    ] {
        a_la_main(corps);
    }
}

#[test]
fn laisse_a_la_main_un_accord_ou_un_bout_de_phrase() {
    for corps in [
        r#"format!("{n} fichier{s} à lire");"#,
        r#"format!("{n} été{}", if n > 1 { "s" } else { "" });"#,
        r#"format!("Il est {}.", if x { "là" } else { "parti" });"#,
        r#"if n == 1 { "Un été".into() } else { format!("{n} étés") };"#,
        r#"match n { 0 => "Aucun été", 1 => "Un été", _ => "Des étés" };"#,
        r#"g(", créé");"#,
        r#"g("à lire par ");"#,
        r#"t.push_str("un été");"#,
        r#"t += "un été";"#,
        r#"format!("Un été de {:>l$}", x);"#,
        r#"format!("Un été ou || un hiver {x}");"#,
        r#"static A: LazyLock<String> = LazyLock::new(|| "Un été.".into());"#,
        r#"const fn g() -> &'static str { "Un été." }"#,
        r#"return &["Un été", "Un hiver là"];"#,
    ] {
        a_la_main(corps);
    }
    // Une phrase entière se traduit, collée à d'autres ou non.
    assert_eq!(
        vus(r#"t.push_str(" Un été est là."); t.push_str(&format!("\n\nEt {n} étés :\n"));"#),
        attendus(&[(" Un été est là.", true), ("\n\nEt {n} étés :\n", true)])
    );
}

// ————— Remplacer —————

#[test]
fn met_chaque_texte_dans_tr() {
    assert_eq!(neuf(r#"g("Rien à lire")"#), r#"g(tr!("Rien à lire"))"#);
    assert_eq!(
        neuf(r#"Err("Rien à lire".into())"#),
        r#"Err(tr!("Rien à lire").into())"#
    );
    assert_eq!(
        neuf(r#"Err(format!("Au plus {MAX} étés, {:.1}.", x))"#),
        r#"Err(tr!("Au plus {MAX} étés, {:.1}.", x))"#
    );
    // Sans valeur, `tr!` rend un `&str`.
    assert_eq!(neuf(r#"format!("Un été")"#), r#"tr!("Un été").to_string()"#);
    assert_eq!(
        neuf(r#"g(x.unwrap_or("Déjà là"), &["Un été"])"#),
        r#"g(x.unwrap_or(tr!("Déjà là")), &[tr!("Un été")])"#
    );
    assert_eq!(
        neuf(r##"json!({ "d": r#"Dis « été » ou "hiver"."# })"##),
        r##"json!({ "d": tr!(r#"Dis « été » ou "hiver"."#) })"##
    );
}

#[test]
fn double_les_accolades_d_un_texte_simple() {
    assert_eq!(
        neuf(r#"g("Écris {nom} ici\u{a0}!")"#),
        r#"g(tr!("Écris {{nom}} ici\u{a0}!"))"#
    );
    // Une constante garde son texte tel quel.
    assert!(
        remplacer(r#"const A: &str = "Écris {nom} ici";"#)
            .unwrap()
            .contains(r#"= texte!("Écris {nom} ici");"#)
    );
}

#[test]
fn un_dire_du_fichier_n_est_pas_le_notre() {
    assert_eq!(
        vus(r#"dire("Un été là");"#),
        attendus(&[("Un été là", true)])
    );
}

#[test]
fn ajoute_l_import_a_sa_place() {
    let r = |s: &str| remplacer(s).unwrap();
    assert_eq!(
        r(
            "use std::fs;\n\nuse axum::Json;\nuse binome_store::X;\n\nuse crate::a;\n\nfn f() { g(\"Été\") }\n"
        ),
        "use std::fs;\n\nuse axum::Json;\nuse binome_langue::tr;\nuse binome_store::X;\n\nuse crate::a;\n\nfn f() { g(tr!(\"Été\")) }\n"
    );
    assert_eq!(
        r("//! Doc.\n\nuse std::fs;\n\nuse super::a;\n\nconst A: &str = \"Été\";\n"),
        "//! Doc.\n\nuse std::fs;\n\nuse binome_langue::texte;\n\nuse super::a;\n\nconst A: &str = texte!(\"Été\");\n"
    );
    assert_eq!(
        r("//! Doc.\n\n/// F.\nfn f() { g(\"Été\") }\n"),
        "//! Doc.\n\nuse binome_langue::tr;\n\n/// F.\nfn f() { g(tr!(\"Été\")) }\n"
    );
    assert_eq!(
        r("use binome_langue::{dire, trn};\nconst A: &str = \"Été\";\nfn f() { g(\"Été\") }\n"),
        "use binome_langue::{dire, texte, tr, trn};\nconst A: &str = texte!(\"Été\");\nfn f() { g(tr!(\"Été\")) }\n"
    );
    assert_eq!(r("fn f() { g(1) }\n"), "fn f() { g(1) }\n");
    // Un module écrit dans le fichier ne voit pas l'import.
    assert_eq!(
        r("mod a { fn f() { g(\"Été\") } }\n"),
        "mod a { fn f() { g(binome_langue::tr!(\"Été\")) } }\n"
    );
    // Sous condition, il ne servirait pas toujours.
    assert_eq!(
        r("fn f() {\n    #[cfg(unix)]\n    g(\"Été\");\n    #[cfg(test)]\n    g(\"Été\");\n}\n"),
        "fn f() {\n    #[cfg(unix)]\n    g(binome_langue::tr!(\"Été\"));\n    #[cfg(test)]\n    g(\"Été\");\n}\n"
    );
    assert_eq!(
        r("#[cfg(feature = \"a\")]\nfn f() { g(\"Été\") }\n"),
        "#[cfg(feature = \"a\")]\nfn f() { g(binome_langue::tr!(\"Été\")) }\n"
    );
}

#[test]
fn remplacer_deux_fois_ne_change_plus_rien() {
    let source =
        "use a::b;\nconst A: &str = \"Été\";\nfn f() { g(\"Été\", format!(\"Un été {x}\")) }\n";
    let une = remplacer(source).unwrap();
    assert_eq!(remplacer(&une).unwrap(), une);
}

#[test]
fn dit_ou_une_constante_se_lit() {
    let source = "const AIDE: &str = texte!(\"Été\");\n// AIDE\nfn f() {\n    g(AIDE);\n    g(dire(AIDE));\n    g(AIDES);\n    format!(\"{AIDE}\");\n}\n#[cfg(test)]\nmod tests { fn f() { g(AIDE) } }\n";
    assert_eq!(
        usages(source).unwrap(),
        [("AIDE".to_string(), Portee::Module, vec![4, 7])]
    );
    let vues =
        usages("pub const A: &str = texte!(\"Été\");\npub(crate) static B: &str = texte!(\"Là\");");
    let vues: Vec<Portee> = vues.unwrap().into_iter().map(|u| u.1).collect();
    assert_eq!(vues, [Portee::Partout, Portee::Crate]);
}

#[test]
fn connait_les_fichiers_de_test_d_un_module() {
    assert_eq!(
        modules_de_test(
            "#[cfg(test)]\nmod tests;\nmod a;\n#[cfg(test)]\n#[path = \"b_tests.rs\"]\nmod b;"
        )
        .unwrap(),
        [
            ("tests".to_string(), None),
            ("b".to_string(), Some("b_tests.rs".to_string()))
        ]
    );
}

// ————— Les catalogues —————

#[test]
fn rend_les_cles_des_trois_macros() {
    let c = cles(
        r#"
const A: &str = texte!("Écris {nom:?}");
fn f() {
    tr!("Au plus {:.1} Mo {x:?} {{y}}.", g(tr!("Été||saison")));
    json!({ "a": trn!(l.len(), "{n} été", "{n} étés", x = tr!("Là")) });
    a.tr(1);
}
#[cfg(test)]
mod tests { fn f() { tr!("Pas là"); } }
"#,
    )
    .unwrap();
    let simples: Vec<&str> = c.simples.iter().map(String::as_str).collect();
    assert_eq!(
        simples,
        [
            "Au plus {0} Mo {x} {y}.",
            "Là",
            "Écris {nom:?}",
            "Été||saison"
        ]
    );
    assert_eq!(
        c.accordes.into_iter().collect::<Vec<_>>(),
        [("{n} été".to_string(), "{n} étés".to_string())]
    );
}

#[test]
fn une_traduction_garde_les_noms_et_les_bords() {
    assert_eq!(defaut("De {0} à {nom}", &json!("{nom} from {0}")), None);
    assert_eq!(defaut("Été||saison", &json!("Summer")), None);
    for (cle, traduit, dit) in [
        ("Il a {n}", json!("He has {m}"), "noms différents"),
        ("Fini", json!(" "), "traduction vide"),
        ("Fini", json!(3), "traduction vide"),
        ("Fini", json!({}), "traduction vide"),
        (" Fini.\n", json!("Done."), "blancs"),
        ("{n} été", json!({ "one": "{n} summer" }), "« other »"),
        (
            "{n} été de {x}",
            json!({ "one": "One summer", "other": "{n} of {x}" }),
            "noms différents",
        ),
    ] {
        let d = defaut(cle, &traduit).unwrap_or_default();
        assert!(d.contains(dit), "{cle} : {d}");
    }
    let formes = json!({ "one": "One summer of {x}", "other": "{n} summers of {x}" });
    assert_eq!(defaut("{n} été de {x}", &formes), None);
}

#[test]
fn un_catalogue_s_ecrit_une_ligne_par_cle_triee() {
    let c = [
        ("b".to_string(), json!({ "other": "Bs", "one": "B" })),
        ("a \"é\"\n".to_string(), json!("A")),
    ];
    assert_eq!(
        ecrit(&c.into_iter().collect()),
        "{\n  \"a \\\"é\\\"\\n\": \"A\",\n  \"b\": { \"one\": \"B\", \"other\": \"Bs\" }\n}\n"
    );
    assert_eq!(ecrit(&Default::default()), "{}\n");
}
