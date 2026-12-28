//! La page HTML d'une carte, telle que l'origine des cartes la sert.

use serde_json::{Map, Value, json};

/// Ce qu'il faut pour construire la page d'une carte.
pub struct Page<'a> {
    pub id: &'a str,
    pub titre: &'a str,
    pub html: &'a str,
    pub css: &'a str,
    pub js: &'a str,
    pub etat: &'a Value,
    /// Les valeurs des paramètres de son modèle (docs/modeles.md).
    pub parametres: &'a Value,
    /// `encre` ou `papier` ; `None` : le système décide.
    pub theme: Option<&'a str>,
    /// Les fichiers des bibliothèques à charger (`chart.js`, `d3.js`).
    pub bibliotheques: &'a [&'a str],
    /// Son module Rust (docs/rust.md) : `{ "module": base64 }`, ou
    /// `{ "raison": … }` quand il n'y en a pas, `{ "attente": true }` quand il
    /// se compile.
    pub rust: Option<&'a Value>,
    /// Ses textes dans la langue de Binome, si elle en a.
    pub textes: Option<&'a Map<String, Value>>,
    /// Son plugin : `{ "nom", "base" }`, où `base` mène à ses fichiers
    /// (docs/plugins.md § 3).
    pub plugin: Option<&'a Value>,
}

pub fn page(p: &Page) -> String {
    let theme_attr = p.theme.map_or(String::new(), |t| {
        format!(" data-theme=\"{}\"", echapper(t))
    });
    let mut tete = format!(
        "<!doctype html>\n<html lang=\"{}\" data-carte{theme_attr}>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<link rel=\"stylesheet\" href=\"/binome.css\">\n",
        binome_langue::langue().code,
        echapper(p.titre)
    );
    let mut scripts = String::from("<script src=\"/pont.js\"></script>\n");
    for b in p.bibliotheques {
        scripts.push_str(&format!("<script src=\"/bibliotheques/{b}\"></script>\n"));
    }
    let style = format!(
        "<style>\n{}\n</style>\n</head>\n<body>\n",
        neutraliser(p.css, "</style")
    );
    // Le script initial tient sur une ligne : les lignes se comptent sans lui.
    let avant_html = lignes(&tete) + 1 + lignes(&scripts) + lignes(&style) + 1;
    // Le pont traduit la page jusqu'au code de la carte, qui se signale.
    let marque = p.textes.map_or("", |_| " data-code");
    let corps = format!("{}\n<script{marque}>\n", p.html);
    let avant_js = avant_html + lignes(&corps);
    let mut init = json!({
        "carte": p.id,
        "etat": p.etat,
        "parametres": p.parametres,
        "lignes": { "html": avant_html, "js": avant_js },
        "theme": p.theme.unwrap_or("systeme"),
        "titre": p.titre,
    });
    if let Some(rust) = p.rust {
        init["rust"] = rust.clone();
    }
    if let Some(textes) = p.textes {
        init["textes"] = json!(textes);
    }
    if let Some(plugin) = p.plugin {
        init["plugin"] = plugin.clone();
    }
    // `<` ne peut plus fermer le script.
    let init = init.to_string().replace('<', "\\u003c");
    tete.push_str(&format!("<script>window.__binome = {init};</script>\n"));
    format!(
        "{tete}{scripts}{style}{corps}{}\n</script>\n</body>\n</html>\n",
        neutraliser(p.js, "</script")
    )
}

/// Le nombre de fins de ligne d'un texte.
fn lignes(texte: &str) -> usize {
    texte.matches('\n').count()
}

/// Échappe un texte pour le HTML (contenu ou attribut).
fn echapper(texte: &str) -> String {
    texte
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `</script` (ou `</style`), dans n'importe quelle casse, devient
/// `<\/script` : le code ne ferme pas sa propre balise.
fn neutraliser(code: &str, balise: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut reste = code;
    while let Some(c) = reste.chars().next() {
        if reste
            .get(..balise.len())
            .is_some_and(|debut| debut.eq_ignore_ascii_case(balise))
        {
            out.push_str("<\\");
        } else {
            out.push(c);
        }
        reste = &reste[c.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn exemple<'a>(etat: &'a Value, bibliotheques: &'a [&'a str]) -> Page<'a> {
        Page {
            id: "c1",
            titre: "Météo <ici>",
            html: "<p>Bonjour</p>\n<p>deux</p>",
            css: "p { margin: 0 }",
            js: "binome.etat.lire();\nconsole.log(1);",
            etat,
            parametres: &Value::Null,
            theme: Some("encre"),
            bibliotheques,
            rust: None,
            textes: None,
            plugin: None,
        }
    }

    #[test]
    fn the_page_tells_the_card_where_its_plugin_is() {
        let etat = json!({});
        let plugin = json!({ "nom": "meteo", "base": "/p/j/e/" });
        let mut e = exemple(&etat, &[]);
        assert!(!page(&e).contains("meteo"));
        e.plugin = Some(&plugin);
        assert!(page(&e).contains(r#""plugin":{"base":"/p/j/e/","nom":"meteo"}"#));
    }

    #[test]
    fn the_page_loads_the_theme_the_bridge_and_the_code_in_order() {
        let etat = json!({ "ville": "Lyon" });
        let p = page(&exemple(&etat, &["chart.js", "d3.js"]));
        let attendu = "<!doctype html>\n<html lang=\"fr\" data-carte data-theme=\"encre\">\n<head>\n<meta charset=\"utf-8\">\n<title>Météo &lt;ici&gt;</title>\n<link rel=\"stylesheet\" href=\"/binome.css\">\n<script>window.__binome = {\"carte\":\"c1\",\"etat\":{\"ville\":\"Lyon\"},\"lignes\":{\"html\":16,\"js\":19},\"parametres\":null,\"theme\":\"encre\",\"titre\":\"Météo \\u003cici>\"};</script>\n<script src=\"/pont.js\"></script>\n<script src=\"/bibliotheques/chart.js\"></script>\n<script src=\"/bibliotheques/d3.js\"></script>\n<style>\np { margin: 0 }\n</style>\n</head>\n<body>\n<p>Bonjour</p>\n<p>deux</p>\n<script>\nbinome.etat.lire();\nconsole.log(1);\n</script>\n</body>\n</html>\n";
        assert_eq!(p, attendu);
        // Les lignes annoncées sont bien celles du HTML et du JavaScript.
        let lignes: Vec<&str> = p.lines().collect();
        assert_eq!(lignes[16 - 1], "<p>Bonjour</p>");
        assert_eq!(lignes[19 - 1], "binome.etat.lire();");
    }

    #[test]
    fn without_a_theme_the_system_decides() {
        let etat = json!({});
        let mut e = exemple(&etat, &[]);
        e.theme = None;
        let p = page(&e);
        assert!(p.contains("<html lang=\"fr\" data-carte>\n"), "{p}");
        assert!(p.contains("\"theme\":\"systeme\""), "{p}");
        // Sans bibliothèque, le code commence deux lignes plus haut.
        assert!(p.contains("\"lignes\":{\"html\":14,\"js\":17}"), "{p}");
        assert_eq!(p.lines().nth(13), Some("<p>Bonjour</p>"));
    }

    #[test]
    fn the_texts_of_the_language_go_with_the_page() {
        let etat = json!({});
        let textes = json!({ "Bonjour": "Hello" });
        let mut e = exemple(&etat, &[]);
        e.textes = textes.as_object();
        let p = page(&e);
        assert!(p.contains("\"textes\":{\"Bonjour\":\"Hello\"}"), "{p}");
        assert!(p.contains("</p>\n<script data-code>\nbinome.etat"), "{p}");
    }

    #[test]
    fn the_code_cannot_close_its_own_tags() {
        let etat = json!({ "x": "</script><script>alert(1)</script>" });
        let e = Page {
            id: "c\"1",
            titre: "a & \"b\"",
            html: "",
            css: "p::after { content: '</STYLE>' }",
            js: "let s = 'été</Script>';",
            etat: &etat,
            parametres: &json!({ "colonnes": [1] }),
            theme: Some("papier"),
            bibliotheques: &[],
            rust: Some(&json!({ "module": "AGFzbQ==" })),
            textes: None,
            plugin: None,
        };
        let p = page(&e);
        assert!(p.contains("<title>a &amp; &quot;b&quot;</title>"), "{p}");
        assert!(p.contains("content: '<\\/STYLE>'"), "{p}");
        assert!(p.contains("\"parametres\":{\"colonnes\":[1]}"), "{p}");
        assert!(p.contains("let s = 'été<\\/Script>';"), "{p}");
        assert!(
            !p.contains("</script><script>alert"),
            "l'état est écrit sans <"
        );
        assert!(p.contains("\"carte\":\"c\\\"1\""), "{p}");
        assert!(p.contains("data-theme=\"papier\""));
        assert!(p.contains("\"rust\":{\"module\":\"AGFzbQ==\"}"), "{p}");
        assert_eq!(p.matches("</style>").count(), 1);
        assert_eq!(p.to_lowercase().matches("</script>").count(), 3);
    }
}
