//! Ce qui se calcule sans navigateur : la page en texte pour l'agent, les
//! références de ses éléments, les adresses, les touches et les tailles
//! d'écran. Voir `docs/navigateur.md`.

use std::collections::HashMap;

use serde_json::{Value, json};

/// Une ligne de la page est coupée à tant de caractères.
const LIGNE: usize = 500;
/// Au-delà, le reste de la branche n'est pas lu (une page hostile).
const PROFONDEUR: usize = 400;

/// Les rôles montrés même sans nom : ils disent la structure.
const STRUCTURE: [&str; 22] = [
    "alert",
    "alertdialog",
    "article",
    "banner",
    "cell",
    "columnheader",
    "contentinfo",
    "dialog",
    "form",
    "gridcell",
    "heading",
    "Iframe",
    "image",
    "list",
    "listitem",
    "main",
    "menu",
    "navigation",
    "row",
    "rowheader",
    "table",
    "tablist",
];
/// Les rôles sur lesquels on agit.
const ACTIFS: [&str; 17] = [
    "button",
    "checkbox",
    "combobox",
    "link",
    "listbox",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "radio",
    "searchbox",
    "slider",
    "spinbutton",
    "switch",
    "tab",
    "textbox",
    "treeitem",
];
/// Leur contenu est déjà dans leur valeur.
const CHAMPS: [&str; 3] = ["searchbox", "spinbutton", "textbox"];

/// Ce qui remplace les blancs d'un texte de page : une page ne peut pas
/// fabriquer de fausses lignes.
pub(super) fn propre(texte: &str) -> String {
    let t = texte.split_whitespace().collect::<Vec<_>>().join(" ");
    match t.char_indices().nth(LIGNE) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t,
    }
}

/// La référence d'un élément : le document où il est, et son nœud. Une autre
/// page change le document : une vieille référence ne désigne rien d'autre.
pub(super) fn reference(document: u64, noeud: i64) -> String {
    format!("{document}e{noeud}")
}

/// Le nœud d'une référence, si elle est de ce document.
pub(super) fn noeud(reference: &str, document: u64) -> Result<i64, String> {
    let (doc, noeud) = reference
        .trim()
        .trim_matches(['[', ']'])
        .split_once('e')
        .and_then(|(d, n)| Some((d.parse::<u64>().ok()?, n.parse::<i64>().ok()?)))
        .ok_or_else(|| {
            format!("« {reference} » n'est pas une référence (voir lire_page : [1e42]).")
        })?;
    if doc != document {
        return Err("La page a changé depuis : relis-la avec lire_page.".into());
    }
    Ok(noeud)
}

struct Arbre<'a> {
    noeuds: HashMap<&'a str, &'a Value>,
    document: u64,
}

enum Ligne {
    Texte(usize, String),
    Element(usize, String),
}

impl<'a> Arbre<'a> {
    fn propriete(n: &'a Value, nom: &str) -> Option<&'a Value> {
        n["properties"]
            .as_array()?
            .iter()
            .find(|p| p["name"] == nom)
            .map(|p| &p["value"]["value"])
    }

    /// Ce qu'il faut savoir d'un élément en plus de son nom.
    fn etats(n: &'a Value) -> Vec<String> {
        let vrai = |nom| Self::propriete(n, nom).is_some_and(|v| v == true || v == "true");
        let mut e = Vec::new();
        if let Some(niveau) = Self::propriete(n, "level") {
            e.push(format!("niveau {niveau}"));
        }
        for (nom, mot) in [
            ("disabled", "désactivé"),
            ("required", "obligatoire"),
            ("readonly", "lecture seule"),
            ("invalid", "invalide"),
            ("expanded", "ouvert"),
            ("selected", "choisi"),
            ("pressed", "enfoncé"),
            ("checked", "coché"),
            ("focused", "a le curseur"),
        ] {
            if vrai(nom) {
                e.push(mot.to_string());
            }
        }
        e
    }

    fn visiter(&self, id: &str, retrait: usize, nomme: &str, fond: usize, sortie: &mut Vec<Ligne>) {
        let Some(n) = self.noeuds.get(id).filter(|_| fond < PROFONDEUR) else {
            return;
        };
        let role = n["role"]["value"].as_str().unwrap_or_default();
        if role == "InlineTextBox" {
            return;
        }
        let nom = propre(n["name"]["value"].as_str().unwrap_or_default());
        let ignore = n["ignored"] == true;
        if role == "StaticText" && !ignore {
            // Le nom d'un bouton ou d'un titre est aussi son texte.
            if nom.is_empty() || nomme.contains(&nom) {
                return;
            }
            match sortie.last_mut() {
                Some(Ligne::Texte(r, t)) if *r == retrait => {
                    t.push(' ');
                    t.push_str(&nom);
                }
                _ => sortie.push(Ligne::Texte(retrait, nom)),
            }
            return;
        }
        let actif = ACTIFS.contains(&role) || Self::propriete(n, "focusable") == Some(&json!(true));
        let montre = !ignore
            && role != "RootWebArea"
            && (actif || STRUCTURE.contains(&role) || !(nom.is_empty() || role == "generic"));
        let enfants = n["childIds"].as_array().into_iter().flatten();
        let enfants = enfants.filter_map(Value::as_str);
        if !montre {
            for e in enfants {
                self.visiter(e, retrait, nomme, fond + 1, sortie);
            }
            return;
        }
        let mut ligne = role.to_string();
        if !nom.is_empty() {
            ligne.push_str(&format!(" \"{nom}\""));
        }
        if let (true, Some(b)) = (actif, n["backendDOMNodeId"].as_i64()) {
            ligne.push_str(&format!(" [{}]", reference(self.document, b)));
        }
        let valeur = match &n["value"]["value"] {
            Value::String(v) => propre(v),
            Value::Null => String::new(),
            v => v.to_string(),
        };
        if !valeur.is_empty() {
            ligne.push_str(&format!(" = \"{valeur}\""));
        }
        let etats = Self::etats(n);
        if !etats.is_empty() {
            ligne.push_str(&format!(" ({})", etats.join(", ")));
        }
        let mut dedans = Vec::new();
        if !CHAMPS.contains(&role) {
            for e in enfants {
                self.visiter(e, retrait + 1, &nom, fond + 1, &mut dedans);
            }
        }
        // Un seul texte dans l'élément : sur la même ligne.
        if let [Ligne::Texte(_, t)] = &dedans[..] {
            ligne.push_str(&format!(" : {t}"));
            dedans.clear();
        }
        sortie.push(Ligne::Element(retrait, ligne));
        sortie.append(&mut dedans);
    }
}

/// Le titre d'une page : le nom de sa racine.
pub(super) fn titre(noeuds: &[Value]) -> String {
    let racine = noeuds.first().map(|n| &n["name"]["value"]);
    propre(racine.and_then(Value::as_str).unwrap_or_default())
}

/// L'arbre d'accessibilité d'un cadre, une ligne par élément utile.
pub(super) fn lignes(noeuds: &[Value], document: u64) -> Vec<String> {
    let arbre = Arbre {
        noeuds: noeuds
            .iter()
            .filter_map(|n| Some((n["nodeId"].as_str()?, n)))
            .collect(),
        document,
    };
    let mut sortie = Vec::new();
    if let Some(racine) = noeuds.first().and_then(|n| n["nodeId"].as_str()) {
        arbre.visiter(racine, 0, "", 0, &mut sortie);
    }
    sortie
        .into_iter()
        .map(|l| match l {
            Ligne::Texte(r, t) => format!("{}{t}", "  ".repeat(r)),
            Ligne::Element(r, t) => format!("{}- {t}", "  ".repeat(r)),
        })
        .collect()
}

/// Un message de la console : son niveau et son texte ; `None` s'il n'apprend
/// rien.
pub(super) fn console(methode: &str, p: &Value) -> Option<String> {
    let (niveau, texte) = match methode {
        "Runtime.consoleAPICalled" => {
            let textes = p["args"].as_array()?.iter().map(|a| match &a["value"] {
                Value::String(t) => t.clone(),
                Value::Null => a["description"].as_str().unwrap_or("null").to_string(),
                v => v.to_string(),
            });
            (p["type"].as_str()?, textes.collect::<Vec<_>>().join(" "))
        }
        "Runtime.exceptionThrown" => {
            let d = &p["exceptionDetails"];
            let t = d["exception"]["description"]
                .as_str()
                .or(d["text"].as_str());
            ("exception", t?.to_string())
        }
        "Log.entryAdded" => {
            let e = &p["entry"];
            if e["level"] != "error" && e["level"] != "warning" {
                return None;
            }
            let adresse = e["url"].as_str().unwrap_or_default();
            (
                e["level"].as_str()?,
                format!("{} {adresse}", e["text"].as_str()?),
            )
        }
        _ => return None,
    };
    Some(format!("{niveau} : {}", propre(&texte)))
}

/// L'adresse que demande l'agent ou l'humain : `http` et `https` seulement.
/// Sans schéma, `https`, sauf pour le PC lui-même.
pub(super) fn adresse(texte: &str) -> Result<reqwest::Url, String> {
    let t = texte.trim();
    let complete = if t.contains("://") {
        t.to_string()
    } else if crate::security::is_local_authority(t.split('/').next().unwrap_or(t)) {
        format!("http://{t}")
    } else {
        format!("https://{t}")
    };
    reqwest::Url::parse(&complete)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .filter(|u| u.host_str().is_some() && u.username().is_empty() && u.password().is_none())
        .ok_or_else(|| {
            format!(
                "« {t} » n'est pas une adresse de site (http:// ou https://, sans mot de passe)."
            )
        })
}

/// Une taille d'écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Taille {
    pub(super) nom: &'static str,
    pub(super) largeur: u32,
    pub(super) hauteur: u32,
    /// Écran tactile, page mise à l'échelle comme sur un téléphone.
    pub(super) mobile: bool,
}

/// Les tailles de la carte Aperçu.
pub(super) const TAILLES: [Taille; 3] = [
    Taille {
        nom: "pc",
        largeur: 1280,
        hauteur: 800,
        mobile: false,
    },
    Taille {
        nom: "tablette",
        largeur: 820,
        hauteur: 1180,
        mobile: true,
    },
    Taille {
        nom: "telephone",
        largeur: 390,
        hauteur: 844,
        mobile: true,
    },
];

pub(super) fn taille(nom: &str) -> Result<Taille, String> {
    TAILLES
        .into_iter()
        .find(|t| t.nom == nom)
        .ok_or_else(|| "« taille » vaut pc, tablette ou telephone.".into())
}

/// Les touches qui ont un nom : leur code Windows, que Chromium attend.
const TOUCHES: [(&str, u32); 14] = [
    ("Backspace", 8),
    ("Tab", 9),
    ("Enter", 13),
    ("Escape", 27),
    ("Space", 32),
    ("PageUp", 33),
    ("PageDown", 34),
    ("End", 35),
    ("Home", 36),
    ("ArrowLeft", 37),
    ("ArrowUp", 38),
    ("ArrowRight", 39),
    ("ArrowDown", 40),
    ("Delete", 46),
];
const MODIFICATEURS: [(&str, u32); 4] = [("Alt", 1), ("Control", 2), ("Meta", 4), ("Shift", 8)];

/// Les événements d'une touche enfoncée puis relâchée : `Enter`, `a`,
/// `Control+A`, `Shift+Tab`.
pub(super) fn touche(texte: &str) -> Result<[Value; 2], String> {
    let refus = || {
        let noms: Vec<&str> = TOUCHES.iter().map(|(n, _)| *n).collect();
        format!(
            "Touche inconnue : « {texte} ». Un caractère, ou {}, avec Control+, Shift+, Alt+ ou Meta+ devant.",
            noms.join(", ")
        )
    };
    let (mut reste, mut modificateurs) = (texte, 0);
    while let Some((m, suite)) = reste
        .split_once('+')
        .filter(|(m, s)| !m.is_empty() && !s.is_empty())
    {
        let (_, bit) = MODIFICATEURS
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(m))
            .ok_or_else(refus)?;
        modificateurs |= bit;
        reste = suite;
    }
    let nommee = TOUCHES.iter().find(|(n, _)| n.eq_ignore_ascii_case(reste));
    let (cle, code, vk) = match nommee {
        Some(("Space", vk)) => (" ".to_string(), "Space".to_string(), *vk),
        Some((nom, vk)) => (nom.to_string(), nom.to_string(), *vk),
        None => {
            let mut lettres = reste.chars();
            let (Some(c), None) = (lettres.next(), lettres.next()) else {
                return Err(refus());
            };
            let grande = c.to_ascii_uppercase();
            let code = match grande {
                'A'..='Z' => format!("Key{grande}"),
                '0'..='9' => format!("Digit{grande}"),
                _ => String::new(),
            };
            let vk = if grande.is_ascii_alphanumeric() {
                u32::from(grande)
            } else {
                0
            };
            (c.to_string(), code, vk)
        }
    };
    let commande = modificateurs & (2 | 4) != 0;
    // Une touche avec Control n'écrit rien.
    let ecrit = match cle.as_str() {
        _ if commande || modificateurs & 1 != 0 => None,
        "Enter" => Some("\r".to_string()),
        c if c.chars().count() == 1 => Some(c.to_string()),
        _ => None,
    };
    let evenement = |sorte: &str| {
        json!({
            "type": sorte, "key": cle, "code": code, "modifiers": modificateurs,
            "windowsVirtualKeyCode": vk,
        })
    };
    let mut bas = evenement(if ecrit.is_some() {
        "keyDown"
    } else {
        "rawKeyDown"
    });
    if let Some(t) = ecrit {
        bas["text"] = json!(t);
    }
    // Sans fenêtre, les raccourcis d'édition n'ont pas de menu qui les fasse.
    let edition = match cle.to_ascii_lowercase().as_str() {
        "a" if commande => Some("selectAll"),
        "z" if commande && modificateurs & 8 != 0 => Some("redo"),
        "z" if commande => Some("undo"),
        _ => None,
    };
    if let Some(c) = edition {
        bas["commands"] = json!([c]);
    }
    Ok([bas, evenement("keyUp")])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un nœud de l'arbre : son id, son rôle, son nom, ses enfants.
    fn n(id: &str, role: &str, nom: &str, enfants: &[&str]) -> Value {
        json!({
            "nodeId": id, "ignored": false, "role": { "value": role }, "name": { "value": nom },
            "childIds": enfants, "backendDOMNodeId": id.parse::<i64>().unwrap(),
        })
    }

    fn avec(mut v: Value, proprietes: Value, valeur: Value) -> Value {
        let p: Vec<Value> = proprietes
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| json!({ "name": k, "value": { "value": v } }))
            .collect();
        v["properties"] = json!(p);
        v["value"] = json!({ "value": valeur });
        v
    }

    #[test]
    fn a_page_is_read_as_short_lines_with_references() {
        let mut ignore = n("3", "none", "caché", &["4", "20"]);
        ignore["ignored"] = json!(true);
        let mut vide = n("30", "StaticText", "ignoré", &[]);
        vide["ignored"] = json!(true);
        let page = [
            n(
                "1",
                "RootWebArea",
                "Titre",
                &["2", "3", "5", "9", "12", "16", "17", "30", "404"],
            ),
            avec(
                n("2", "heading", "Bon\n  jour", &["21"]),
                json!({ "level": 1 }),
                Value::Null,
            ),
            n("21", "StaticText", "Bon jour", &["22"]),
            n("22", "InlineTextBox", "Bon jour", &[]),
            ignore,
            n("4", "paragraph", "", &["41", "42", "43"]),
            n("41", "StaticText", "Un ", &[]),
            n("42", "strong", "", &["44"]),
            n("43", "StaticText", " ", &[]),
            n("44", "StaticText", "mot", &[]),
            n("20", "generic", "sans intérêt", &[]),
            n("5", "list", "", &["6", "7"]),
            n("6", "listitem", "", &["61"]),
            n("61", "StaticText", "seul", &[]),
            n("7", "listitem", "", &["8", "81"]),
            n("8", "link", "Suite", &["82"]),
            n("82", "StaticText", "Suite", &[]),
            n("81", "StaticText", "après", &[]),
            avec(
                n("9", "textbox", "Nom", &["91"]),
                json!({ "required": true, "invalid": "true", "disabled": false, "focusable": true }),
                json!("Ada"),
            ),
            n("91", "StaticText", "Ada", &[]),
            avec(
                n("12", "combobox", "Choix", &["13"]),
                json!({ "expanded": false }),
                json!("un"),
            ),
            n("13", "MenuListPopup", "", &["14"]),
            avec(
                n("14", "option", "un", &[]),
                json!({ "selected": true }),
                Value::Null,
            ),
            avec(
                n("16", "generic", "", &[]),
                json!({ "focusable": true }),
                Value::Null,
            ),
            avec(n("17", "progressbar", "Avance", &[]), json!({}), json!(3)),
            vide,
        ];
        assert_eq!(
            lignes(&page, 7),
            [
                "- heading \"Bon jour\" (niveau 1)",
                "Un mot",
                "- list",
                "  - listitem : seul",
                "  - listitem",
                "    - link \"Suite\" [7e8]",
                "    après",
                "- textbox \"Nom\" [7e9] = \"Ada\" (obligatoire, invalide)",
                "- combobox \"Choix\" [7e12] = \"un\"",
                "  - option \"un\" [7e14] (choisi)",
                "- generic [7e16]",
                "- progressbar \"Avance\" = \"3\"",
            ]
        );
        assert!(lignes(&[], 1).is_empty());
    }

    #[test]
    fn a_hostile_page_cannot_exhaust_the_reader() {
        // Un arbre très profond, et un nœud qui est son propre enfant.
        let page: Vec<Value> = (1..2000)
            .map(|i| n(&i.to_string(), "list", "", &[&(i + 1).to_string()]))
            .collect();
        assert_eq!(lignes(&page, 1).len(), PROFONDEUR);
        assert_eq!(lignes(&[n("1", "list", "", &["1"])], 1).len(), PROFONDEUR);
        // De même sous des éléments qui ne se montrent pas.
        let muets: Vec<Value> = (1..PROFONDEUR as i64)
            .map(|i| n(&i.to_string(), "generic", "", &[&(i + 1).to_string()]))
            .chain([n(&PROFONDEUR.to_string(), "list", "", &[])])
            .collect();
        assert_eq!(lignes(&muets, 1), ["- list"]);
        assert!(lignes(&[&[n("0", "generic", "", &["1"])], &muets[..]].concat(), 1).is_empty());
        let long = "é".repeat(LIGNE + 1);
        assert_eq!(propre(&long), format!("{}…", "é".repeat(LIGNE)));
        assert_eq!(propre(&long[2..]), long[2..]);
    }

    #[test]
    fn a_text_after_an_element_is_not_taken_for_its_own() {
        let page = [
            n("1", "list", "", &["2", "5"]),
            n("2", "listitem", "", &["3", "4"]),
            n("3", "link", "Suite", &[]),
            n("4", "StaticText", "dedans", &[]),
            n("5", "StaticText", "dehors", &[]),
        ];
        assert_eq!(
            lignes(&page, 1),
            [
                "- list",
                "  - listitem",
                "    - link \"Suite\" [1e3]",
                "    dedans",
                "  dehors"
            ]
        );
    }

    #[test]
    fn the_title_is_the_name_of_the_root() {
        let racine = json!({ "nodeId": "1", "name": { "value": "Ma\npage" } });
        assert_eq!(
            titre(&[racine, json!({ "name": { "value": "x" } })]),
            "Ma page"
        );
        assert_eq!(titre(&[json!({ "nodeId": "1" })]), "");
        assert_eq!(titre(&[]), "");
    }

    #[test]
    fn a_reference_only_names_an_element_of_its_page() {
        assert_eq!(reference(3, 42), "3e42");
        assert_eq!(noeud("3e42", 3), Ok(42));
        assert_eq!(noeud(" [3e42] ", 3), Ok(42));
        assert!(noeud("3e42", 4).unwrap_err().contains("relis-la"));
        for faux in ["", "42", "e", "3e", "xe4"] {
            assert!(noeud(faux, 3).unwrap_err().contains("référence"), "{faux}");
        }
    }

    #[test]
    fn the_console_keeps_what_helps() {
        let c = |m: &str, p: Value| console(m, &p);
        assert_eq!(
            c(
                "Runtime.consoleAPICalled",
                json!({ "type": "log", "args": [
                    { "value": "a\nb" }, { "value": 2 }, { "description": "Object" }, {}
                ] })
            ),
            Some("log : a b 2 Object null".into())
        );
        assert_eq!(
            c(
                "Runtime.exceptionThrown",
                json!({ "exceptionDetails": { "text": "Uncaught", "exception": { "description": "Error: x\n at y" } } })
            ),
            Some("exception : Error: x at y".into())
        );
        assert_eq!(
            c(
                "Runtime.exceptionThrown",
                json!({ "exceptionDetails": { "text": "Uncaught 3" } })
            ),
            Some("exception : Uncaught 3".into())
        );
        let journal =
            |niveau: &str| json!({ "entry": { "level": niveau, "text": "t", "url": "u" } });
        assert_eq!(
            c("Log.entryAdded", journal("error")),
            Some("error : t u".into())
        );
        assert_eq!(
            c("Log.entryAdded", journal("warning")),
            Some("warning : t u".into())
        );
        assert_eq!(c("Log.entryAdded", journal("verbose")), None);
        assert_eq!(c("Page.loadEventFired", json!({})), None);
    }

    #[test]
    fn only_a_web_address_is_accepted() {
        for (texte, attendu) in [
            ("exemple.fr/a?b", "https://exemple.fr/a?b"),
            (" http://exemple.fr ", "http://exemple.fr/"),
            ("localhost:5173/x", "http://localhost:5173/x"),
            ("127.0.0.1:80", "http://127.0.0.1/"),
        ] {
            assert_eq!(adresse(texte).unwrap().as_str(), attendu);
        }
        for faux in [
            "",
            "file:///etc/passwd",
            "chrome://settings",
            "https://moi@x.fr",
            "https://:mdp@x.fr",
            "javascript:alert(1)",
            "data:text/html,x",
        ] {
            assert!(adresse(faux).is_err(), "{faux}");
        }
    }

    #[test]
    fn sizes_have_the_names_of_the_preview_card() {
        assert_eq!(taille("telephone").unwrap().largeur, 390);
        assert!(taille("montre").is_err());
    }

    #[test]
    fn keys_are_named_like_on_a_keyboard() {
        assert_eq!(touche("Control+Control+a"), touche("Control+a"));
        let [bas, haut] = touche("Enter").unwrap();
        assert_eq!(
            bas,
            json!({ "type": "keyDown", "key": "Enter", "code": "Enter", "modifiers": 0,
                    "windowsVirtualKeyCode": 13, "text": "\r" })
        );
        assert_eq!(
            haut,
            json!({ "type": "keyUp", "key": "Enter", "code": "Enter", "modifiers": 0,
                    "windowsVirtualKeyCode": 13 })
        );
        let bas = |t: &str| touche(t).unwrap()[0].clone();
        assert_eq!(bas("a")["text"], "a");
        assert_eq!(bas("a")["code"], "KeyA");
        assert_eq!(bas("a")["windowsVirtualKeyCode"], 65);
        assert_eq!(bas("5")["code"], "Digit5");
        assert_eq!(bas("é")["text"], "é");
        assert_eq!(bas("é")["windowsVirtualKeyCode"], 0);
        assert_eq!(bas("+")["text"], "+");
        assert_eq!(bas("space")["text"], " ");
        assert_eq!(bas("space")["code"], "Space");
        assert_eq!(bas("Shift+Tab")["modifiers"], 8);
        assert_eq!(bas("Shift+Tab")["type"], "rawKeyDown");
        assert_eq!(bas("Shift+B")["text"], "B");
        assert_eq!(bas("Alt+b").get("text"), None);
        let tout = bas("control+A");
        assert_eq!(tout["modifiers"], 2);
        assert_eq!(tout["commands"], json!(["selectAll"]));
        assert_eq!(tout.get("text"), None);
        assert_eq!(bas("Meta+a")["commands"], json!(["selectAll"]));
        assert_eq!(bas("Control+z")["commands"], json!(["undo"]));
        assert_eq!(bas("Control+Shift+z")["commands"], json!(["redo"]));
        assert_eq!(bas("Control+Shift+z")["modifiers"], 10);
        assert_eq!(bas("z").get("commands"), None);
        assert_eq!(bas("a").get("commands"), None);
        for faux in ["", "Entrée", "Hyper+a", "ab"] {
            assert!(touche(faux).unwrap_err().contains("inconnue"), "{faux}");
        }
    }
}
