//! Heuristique simple : une carte écrit-elle ses propres couleurs au lieu des
//! jetons du thème ? Voir `docs/cartes.md`, § 9.

/// Au plus cinq couleurs signalées.
const MAX: usize = 5;

/// Les fonctions de couleur du CSS.
const FONCTIONS: [&str; 11] = [
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
];

/// Les attributs du HTML (et du SVG) qui prennent une couleur.
const ATTRIBUTS: [&str; 5] = ["fill", "stroke", "color", "bgcolor", "stop-color"];

/// Les noms de couleurs du CSS (sans `transparent` ni `currentcolor`).
const NOMS: [&str; 148] = [
    "aliceblue",
    "antiquewhite",
    "aqua",
    "aquamarine",
    "azure",
    "beige",
    "bisque",
    "black",
    "blanchedalmond",
    "blue",
    "blueviolet",
    "brown",
    "burlywood",
    "cadetblue",
    "chartreuse",
    "chocolate",
    "coral",
    "cornflowerblue",
    "cornsilk",
    "crimson",
    "cyan",
    "darkblue",
    "darkcyan",
    "darkgoldenrod",
    "darkgray",
    "darkgreen",
    "darkgrey",
    "darkkhaki",
    "darkmagenta",
    "darkolivegreen",
    "darkorange",
    "darkorchid",
    "darkred",
    "darksalmon",
    "darkseagreen",
    "darkslateblue",
    "darkslategray",
    "darkslategrey",
    "darkturquoise",
    "darkviolet",
    "deeppink",
    "deepskyblue",
    "dimgray",
    "dimgrey",
    "dodgerblue",
    "firebrick",
    "floralwhite",
    "forestgreen",
    "fuchsia",
    "gainsboro",
    "ghostwhite",
    "gold",
    "goldenrod",
    "gray",
    "green",
    "greenyellow",
    "grey",
    "honeydew",
    "hotpink",
    "indianred",
    "indigo",
    "ivory",
    "khaki",
    "lavender",
    "lavenderblush",
    "lawngreen",
    "lemonchiffon",
    "lightblue",
    "lightcoral",
    "lightcyan",
    "lightgoldenrodyellow",
    "lightgray",
    "lightgreen",
    "lightgrey",
    "lightpink",
    "lightsalmon",
    "lightseagreen",
    "lightskyblue",
    "lightslategray",
    "lightslategrey",
    "lightsteelblue",
    "lightyellow",
    "lime",
    "limegreen",
    "linen",
    "magenta",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumorchid",
    "mediumpurple",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "midnightblue",
    "mintcream",
    "mistyrose",
    "moccasin",
    "navajowhite",
    "navy",
    "oldlace",
    "olive",
    "olivedrab",
    "orange",
    "orangered",
    "orchid",
    "palegoldenrod",
    "palegreen",
    "paleturquoise",
    "palevioletred",
    "papayawhip",
    "peachpuff",
    "peru",
    "pink",
    "plum",
    "powderblue",
    "purple",
    "rebeccapurple",
    "red",
    "rosybrown",
    "royalblue",
    "saddlebrown",
    "salmon",
    "sandybrown",
    "seagreen",
    "seashell",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "slategray",
    "slategrey",
    "snow",
    "springgreen",
    "steelblue",
    "tan",
    "teal",
    "thistle",
    "tomato",
    "turquoise",
    "violet",
    "wheat",
    "white",
    "whitesmoke",
    "yellow",
    "yellowgreen",
];

/// Les couleurs écrites en dur, les cinq premières trouvées (CSS, puis HTML,
/// puis JavaScript), sans doublon.
pub fn couleurs_en_dur(html: &str, css: &str, js: &str) -> Vec<String> {
    let mut out = Vec::new();
    feuille(css, &mut out);
    document(html, &mut out);
    for chaine in chaines(js) {
        if est_hex(chaine.trim()) || NOMS.contains(&chaine.trim()) {
            ajouter(&mut out, chaine.trim());
        } else {
            fonctions(&chaine, &mut out);
        }
    }
    out.truncate(MAX);
    out
}

fn ajouter(out: &mut Vec<String>, trouvee: &str) {
    if !out.iter().any(|o| o == trouvee) {
        out.push(trouvee.to_string());
    }
}

/// Un texte sans ses commentaires `/* … */` (un commentaire non fermé va
/// jusqu'au bout).
fn sans_commentaires(texte: &str) -> String {
    let mut morceaux = texte.split("/*");
    let mut out = morceaux.next().unwrap_or_default().to_string();
    for m in morceaux {
        if let Some((_, apres)) = m.split_once("*/") {
            out.push_str(apres);
        }
    }
    out
}

/// Une feuille de style : les valeurs des déclarations, dans les blocs.
fn feuille(css: &str, out: &mut Vec<String>) {
    let css = sans_commentaires(css);
    // Ce qui suit une accolade ouvrante, jusqu'à la prochaine accolade : des
    // déclarations (ce qui précède une accolade est un sélecteur).
    for bloc in css.split('{').skip(1) {
        let bloc = bloc.split(['{', '}']).next().unwrap_or("");
        declarations(bloc, out);
    }
}

/// `propriété: valeur; …` : chaque valeur est examinée.
fn declarations(texte: &str, out: &mut Vec<String>) {
    for declaration in texte.split(';') {
        if let Some((_, valeur)) = declaration.split_once(':') {
            valeur_css(valeur, out);
        }
    }
}

/// Une valeur CSS : couleurs hexadécimales, fonctions, noms.
fn valeur_css(valeur: &str, out: &mut Vec<String>) {
    for mot in valeur.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '#')) {
        if est_hex(mot) || NOMS.contains(&mot.to_lowercase().as_str()) {
            ajouter(out, mot);
        }
    }
    fonctions(valeur, out);
}

/// `#rgb`, `#rgba`, `#rrggbb` ou `#rrggbbaa`.
fn est_hex(mot: &str) -> bool {
    mot.strip_prefix('#').is_some_and(|h| {
        [3, 4, 6, 8].contains(&h.len()) && h.chars().all(|c| c.is_ascii_hexdigit())
    })
}

/// Les fonctions de couleur d'un texte, jusqu'à leur parenthèse fermante.
fn fonctions(texte: &str, out: &mut Vec<String>) {
    // Des minuscules ASCII : les positions restent celles du texte.
    let bas = texte.to_ascii_lowercase();
    for (at, _) in bas.match_indices('(') {
        let nom = bas[..at]
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .next()
            .unwrap_or_default();
        if FONCTIONS.contains(&nom)
            && let Some(fin) = texte[at..].find(')')
        {
            let trouvee = &texte[at - nom.len()..=at + fin];
            // Un mélange fait d'un jeton suit le thème : ce n'est pas une
            // couleur à elle (`color-mix(in srgb, var(--accent) 20%, …)`).
            let derivee = trouvee.contains("var(--") || trouvee.contains("${");
            if nom != "color-mix" || !derivee {
                ajouter(out, trouvee);
            }
        }
    }
}

/// Le HTML : blocs `<style>`, attributs `style` et attributs de couleur.
fn document(html: &str, out: &mut Vec<String>) {
    let bas = html.to_ascii_lowercase();
    for (debut, _) in bas.match_indices("<style") {
        // La balise elle-même n'a pas d'accolade : la feuille l'ignore.
        let bloc = &html[debut..];
        let fin = bas[debut..].find("</style").unwrap_or(bloc.len());
        feuille(&bloc[..fin], out);
    }
    for (nom, valeur) in attributs(html) {
        if nom == "style" {
            declarations(&valeur, out);
        } else if ATTRIBUTS.contains(&nom.as_str()) {
            valeur_css(&valeur, out);
        }
    }
}

/// Les attributs des balises du HTML : `(nom en minuscules, valeur)`, la
/// valeur entre guillemets ou jusqu'au prochain blanc.
fn attributs(html: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for balise in html.split('<').skip(1) {
        let balise = balise.split('>').next().unwrap_or_default();
        // Le nom de la balise précède le premier attribut : il est ignoré.
        let mut reste = balise;
        while let Some((avant, apres)) = reste.split_once('=') {
            let nom = avant.split_whitespace().last().unwrap_or_default();
            let apres = apres.trim_start();
            let (valeur, suite) = match apres.chars().next() {
                Some(q @ ('"' | '\'')) => apres[1..].split_once(q).unwrap_or((&apres[1..], "")),
                _ => apres.split_once(char::is_whitespace).unwrap_or((apres, "")),
            };
            out.push((nom.to_ascii_lowercase(), valeur.to_string()));
            reste = suite;
        }
    }
    out
}

/// Le contenu des chaînes d'un JavaScript (`'…'`, `"…"`, `` `…` ``), hors
/// commentaires.
fn chaines(js: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut car = js.chars().peekable();
    while let Some(c) = car.next() {
        match c {
            '/' if car.peek() == Some(&'/') => {
                for d in car.by_ref() {
                    if d == '\n' {
                        break;
                    }
                }
            }
            '/' if car.peek() == Some(&'*') => {
                car.next();
                let mut etoile = false;
                for d in car.by_ref() {
                    if etoile && d == '/' {
                        break;
                    }
                    etoile = d == '*';
                }
            }
            '\'' | '"' | '`' => {
                let mut contenu = String::new();
                while let Some(d) = car.next() {
                    match d {
                        '\\' => {
                            car.next();
                        }
                        d if d == c => break,
                        d => contenu.push(d),
                    }
                }
                out.push(contenu);
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn css(c: &str) -> Vec<String> {
        couleurs_en_dur("", c, "")
    }

    #[test]
    fn tokens_and_keywords_pass() {
        assert!(css("p { color: var(--text); background: transparent; border-color: currentColor; fill: inherit }").is_empty());
        assert!(
            css("a { color: var(--red) }").is_empty(),
            "un nom de jeton n'est pas une couleur"
        );
        assert!(
            couleurs_en_dur("<p>Le ciel est bleu, la mer est red.</p>", "", "").is_empty(),
            "le texte n'est pas du style"
        );
        assert!(couleurs_en_dur("", "", "").is_empty());
    }

    #[test]
    fn a_mix_made_from_a_token_follows_the_theme() {
        assert!(css("p { color: color-mix(in srgb, var(--accent) 20%, transparent) }").is_empty());
        assert!(
            couleurs_en_dur(
                "",
                "",
                "a = `color-mix(in srgb, ${teinte} 20%, transparent)`"
            )
            .is_empty()
        );
        assert_eq!(
            css("p { color: color-mix(in srgb, gold 20%, transparent) }")
                .first()
                .unwrap(),
            "gold"
        );
        assert_eq!(
            couleurs_en_dur("", "", "a = 'color-mix(in srgb, gold 20%, transparent)'"),
            ["color-mix(in srgb, gold 20%, transparent)"]
        );
        assert_eq!(
            couleurs_en_dur("", "", "a = `rgba(255, 0, 0, ${part})`"),
            ["rgba(255, 0, 0, ${part})"]
        );
    }

    #[test]
    fn css_declarations_with_colors_are_found() {
        assert_eq!(css("p { color: #FF0000 }"), ["#FF0000"]);
        assert_eq!(
            css("p{background:#abc;border:1px solid #abcd}"),
            ["#abc", "#abcd"]
        );
        assert_eq!(
            css("p { color: #11223344; outline-color: #112233 }"),
            ["#11223344", "#112233"]
        );
        assert_eq!(css("p { color: rgb(0, 0, 0) }"), ["rgb(0, 0, 0)"]);
        assert_eq!(css("p { color: RGBA(1,2,3,.5) }"), ["RGBA(1,2,3,.5)"]);
        assert_eq!(
            css(
                "p { color: hsl(0 0% 0%); background: oklch(70% 0.1 120); border-color: color(srgb 1 0 0) }"
            ),
            ["hsl(0 0% 0%)", "oklch(70% 0.1 120)", "color(srgb 1 0 0)"]
        );
        assert_eq!(
            css("p { color: White; background: rebeccapurple }"),
            ["White", "rebeccapurple"]
        );
        assert_eq!(
            css("@media (min-width: 10px) { a:hover { color: red } }"),
            ["red"]
        );
        assert_eq!(
            css("p { color: red } q { color: red }"),
            ["red"],
            "sans doublon"
        );
    }

    #[test]
    fn selectors_comments_and_odd_hex_are_not_colors() {
        // Un sélecteur d'id qui ressemble à de l'hexadécimal.
        assert!(css("#face, #add { margin: 0 }").is_empty());
        assert!(css("/* color: red */ p { margin: 0 }").is_empty());
        assert_eq!(
            css("a { color: red } /* b { color: blue } */ i { color: lime } /* u { color: navy }"),
            ["red", "lime"]
        );
        assert_eq!(css("/**/a{color:red}"), ["red"]);
        assert!(
            css("p { content: '#12' ; width: #12345 }").is_empty(),
            "ni 2 ni 5 chiffres"
        );
        assert!(css("p { grid-area: #abcg }").is_empty());
        assert!(css("p { color: rgbx(1) ; margin: hsl }").is_empty());
    }

    #[test]
    fn html_style_attributes_blocks_and_paint_attributes_are_read() {
        assert_eq!(
            couleurs_en_dur(r##"<p style="color: #000; margin: 0">x</p>"##, "", ""),
            ["#000"]
        );
        assert_eq!(
            couleurs_en_dur("<p style='background:navy'>x</p>", "", ""),
            ["navy"]
        );
        assert_eq!(
            couleurs_en_dur("<style>b { color: teal }</style><b>x</b>", "", ""),
            ["teal"]
        );
        assert_eq!(
            couleurs_en_dur(
                r##"<svg><circle fill="#f00" stroke='blue'/><rect fill="none" stroke="url(#g)"/></svg>"##,
                "",
                ""
            ),
            ["#f00", "blue"]
        );
        assert_eq!(
            couleurs_en_dur(
                r##"<font color="red">x</font><td bgcolor=#fff class=a>"##,
                "",
                ""
            ),
            ["red", "#fff"]
        );
        assert_eq!(
            couleurs_en_dur(r##"<p title="a=b" stop-color = 'gold'>"##, "", ""),
            ["gold"]
        );
        assert_eq!(
            couleurs_en_dur(r##"<p fill="red"##, "", ""),
            ["red"],
            "guillemet non fermé"
        );
        assert_eq!(
            couleurs_en_dur("<b>gras</b> et <p style=\"x\">", "", ""),
            Vec::<String>::new()
        );
        assert_eq!(
            couleurs_en_dur(r##"<a href="#abc" data-fill="red">x</a>"##, "", ""),
            Vec::<String>::new()
        );
        assert_eq!(
            couleurs_en_dur(r##"<rect FILL="currentColor"/>"##, "", ""),
            Vec::<String>::new()
        );
    }

    #[test]
    fn javascript_strings_that_are_colors_are_found() {
        let js = |c: &str| couleurs_en_dur("", "", c);
        assert_eq!(js("ctx.fillStyle = '#ff8800';"), ["#ff8800"]);
        assert_eq!(js(r##"el.style.color = "red"; titre = "Rouge""##), ["red"]);
        assert_eq!(js("const c = `rgb(${r}, 0, 0)`;"), ["rgb(${r}, 0, 0)"]);
        assert_eq!(js(r##"x = "fond: hsl(1 2% 3%) ici""##), ["hsl(1 2% 3%)"]);
        assert!(
            js("// c'est 'red'\nlet a = 1; /* \"blue\" */").is_empty(),
            "commentaires ignorés"
        );
        assert!(
            js(r##"let s = "l'écran \" red "; let t = 'n\'est pas'"##).is_empty(),
            "échappements"
        );
        assert!(js("let id = '#titre';").is_empty());
        // Une division n'est pas un commentaire.
        assert_eq!(js("a = b / 2; c = 'red'"), ["red"]);
        assert_eq!(js("a = b / 2 * 3; c = 'red' */"), ["red"]);
        assert_eq!(js("// 'blue'\nc = 'red'"), ["red"]);
        assert_eq!(js("/* * 'blue' */ c = 'red'"), ["red"]);
        assert_eq!(js("/* a/'blue' */ c = 'red'"), ["red"]);
        assert_eq!(js("/* fin '*/ 'red'"), ["red"]);
        assert_eq!(js("a = 'var(--accent-surface)'; b = 'black'"), ["black"]);
    }

    #[test]
    fn at_most_five_are_kept_in_order() {
        let trouvees = couleurs_en_dur(
            "<b style='color: blue'>x</b>",
            "a { color: red } b { color: lime } i { color: #000 } u { color: #111 } s { color: #222 }",
            "'#333'",
        );
        assert_eq!(trouvees, ["red", "lime", "#000", "#111", "#222"]);
    }
}
