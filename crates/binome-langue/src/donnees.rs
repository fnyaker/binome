//! Les textes livrés en données (voir `docs/langues.md` § 5) : un modèle de
//! carte, un flux, une liste sont du JSON écrit en français, avec à côté un
//! catalogue par langue, dont les clés sont ces textes. Les identifiants (noms
//! de paramètres, valeurs de choix, sujets, clés d'état) ne changent jamais.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde_json::{Map, Value};

use crate::{NOMBRE, langue, rang};

/// Le contenu d'un catalogue : le texte français et sa traduction.
pub type Textes = Map<String, Value>;

/// Une donnée préparée une fois par langue. `faire` reçoit le code d'une langue.
pub struct ParLangue<T: 'static> {
    cases: [OnceLock<T>; NOMBRE],
    faire: fn(&'static str) -> T,
}

impl<T> ParLangue<T> {
    pub const fn new(faire: fn(&'static str) -> T) -> Self {
        ParLangue {
            cases: [const { OnceLock::new() }; NOMBRE],
            faire,
        }
    }

    /// Dans la langue de Binome.
    pub fn lire(&'static self) -> &'static T {
        self.lire_en(langue().code)
    }

    /// Dans la langue `code` ; en français si elle est inconnue.
    pub fn lire_en(&'static self, code: &str) -> &'static T {
        let i = rang(code).unwrap_or(crate::FRANCAIS);
        self.cases[i].get_or_init(|| (self.faire)(crate::LANGUES[i].code))
    }
}

/// Lit un catalogue livré. Illisible, il ne traduit rien : les tests le disent.
pub fn catalogue(json: &str) -> Textes {
    serde_json::from_str(json).unwrap_or_default()
}

/// Le texte dans la langue `code`, parmi les traductions livrées à côté.
pub fn document(francais: &'static str, traductions: &[(&str, &'static str)]) -> &'static str {
    let code = langue().code;
    traductions
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(francais, |(_, t)| t)
}

/// Traduit les textes de `donnees`, écrites dans la liste `liste` (vide : un
/// objet seul).
pub fn traduire(donnees: &mut Value, liste: &str, textes: &Textes) {
    if textes.is_empty() {
        return;
    }
    visiter(donnees, "", liste, &mut |t, _| {
        if let Some(traduit) = textes.get(t.as_str()).and_then(Value::as_str) {
            *t = traduit.into();
        }
    });
}

/// Appelle `f` pour chaque texte ; `true` : il lui faut une traduction, même
/// identique ; `false` : un nom propre le plus souvent, traduit s'il l'est.
fn visiter(v: &mut Value, cle: &str, liste: &str, f: &mut dyn FnMut(&mut String, bool)) {
    match v {
        Value::String(t) => {
            if let Some(exige) = est_lu(cle, liste, t) {
                f(t, exige);
            }
        }
        Value::Array(l) => l
            .iter_mut()
            .for_each(|x| visiter(x, cle, cle_ou(cle, liste), f)),
        Value::Object(o) => {
            // Une ligne d'une table nomme ses colonnes, qui se lisent.
            if liste == "lignes" {
                *o = std::mem::take(o)
                    .into_iter()
                    .map(|(mut c, x)| {
                        f(&mut c, true);
                        (c, x)
                    })
                    .collect();
            }
            let dedans = cle_ou(cle, liste).to_string();
            // Un schéma JSON est à la machine.
            for (c, x) in o.iter_mut().filter(|(c, _)| *c != "schema") {
                visiter(x, c, &dedans, f);
            }
        }
        _ => {}
    }
}

/// Un tableau dans un tableau garde le nom du premier.
fn cle_ou<'a>(cle: &'a str, liste: &'a str) -> &'a str {
    if cle.is_empty() { liste } else { cle }
}

/// Ce texte sera-t-il lu par quelqu'un ? `None` : la machine seule s'en sert.
fn est_lu(cle: &str, liste: &str, texte: &str) -> Option<bool> {
    if !sans_gabarits(texte).chars().any(char::is_alphabetic) {
        return None;
    }
    let lu = match cle {
        "description" | "aide" | "libelle" | "titre" | "notes" | "consigne" | "texte"
        | "source" | "series" | "role" | "code" | "languages" | "why" | "group" | "colonnes" => {
            true
        }
        "name" => return Some(false),
        // Le nom d'un paramètre ou d'un champ l'identifie ; les autres se lisent.
        "nom" => !["parametres", "champs"].contains(&liste),
        "valeur" => liste != "choix",
        "de" | "vers" => liste == "liens",
        "defaut" => texte.starts_with(char::is_uppercase),
        "unite" => false,
        _ => liste == "valeurs",
    };
    lu.then_some(true)
}

/// Le texte sans ses gabarits `{{ … }}`.
fn sans_gabarits(texte: &str) -> String {
    let mut morceaux = texte.split("{{");
    let mut out = morceaux.next().unwrap_or_default().to_string();
    for m in morceaux {
        out.push_str(m.split_once("}}").map_or(m, |(_, suite)| suite));
    }
    out
}

/// Ce qui doit se retrouver tel quel dans une traduction : `{nom}`,
/// `{{ gabarit }}`, `binome.fonction` et les noms d'outils (`lire_carte`).
fn intouchables(texte: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (i, _) in texte.match_indices('{') {
        let ouvert = &texte[i..];
        let gabarit = ouvert.strip_prefix("{{");
        let suite = gabarit.unwrap_or(&ouvert[1..]);
        let dedans = &suite[..suite.find('}').unwrap_or(0)];
        let nom = !dedans.is_empty() && dedans.chars().all(|c| c.is_alphanumeric() || c == '_');
        if gabarit.is_some() || nom {
            out.insert(format!("{{{}}}", dedans.trim()));
        }
    }
    for mot in texte.split(|c: char| !(c.is_alphanumeric() || "_.".contains(c))) {
        let mot = mot.trim_matches('.');
        if mot.starts_with("binome.") || (mot.contains('_') && mot == mot.to_lowercase()) {
            out.insert(mot.into());
        }
    }
    out
}

/// Ce qui cloche entre des données et leur catalogue `fichier`, en phrases qui
/// disent quoi faire. `aussi` : d'autres textes que le catalogue traduit (ceux
/// du code d'une carte).
pub fn fautes(
    donnees: &Value,
    liste: &str,
    aussi: &[String],
    textes: &Textes,
    fichier: &str,
) -> Vec<String> {
    let mut voulus: BTreeSet<String> = aussi.iter().cloned().collect();
    let mut permis = voulus.clone();
    visiter(&mut donnees.clone(), "", liste, &mut |t, exige| {
        permis.insert(t.clone());
        if exige {
            voulus.insert(t.clone());
        }
    });
    let mut out = Vec::new();
    for t in &voulus {
        if !textes.contains_key(t) {
            out.push(format!(
                "{fichier} : traduction manquante, ajoute la clé {t:?} (la même valeur si le texte ne change pas)."
            ));
        }
    }
    for (cle, valeur) in textes {
        if !permis.contains(cle) {
            out.push(format!(
                "{fichier} : la clé {cle:?} ne sert plus. Retire-la, ou reprends-la si son texte français a changé."
            ));
        }
        let formes: Vec<&str> = match valeur {
            Value::String(t) => vec![t],
            Value::Object(o) if o.contains_key("other") => {
                o.values().filter_map(Value::as_str).collect()
            }
            _ => Vec::new(),
        };
        if formes.is_empty() || formes.iter().any(|t| t.trim().is_empty()) {
            out.push(format!(
                "{fichier} : {cle:?} vaut un texte, ou ses formes {{ \"one\", \"other\" }}."
            ));
        }
        for t in formes {
            let (avant, apres) = (intouchables(cle), intouchables(t));
            // « {n} » se tait parfois au singulier : « a line ».
            if avant != apres && !(valeur.is_object() && apres.is_subset(&avant)) {
                let ecart: Vec<&String> = avant.symmetric_difference(&apres).collect();
                out.push(format!(
                    "{fichier} : {cle:?} ne garde pas les mêmes noms que sa traduction ({ecart:?}). Remets-les tels quels."
                ));
            }
        }
    }
    out
}

/// Ce qui cloche entre un document et sa traduction : mêmes paragraphes, mêmes
/// noms d'outils et de fonctions.
pub fn fautes_document(francais: &str, traduit: &str, fichier: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lignes = |t: &str| t.lines().filter(|l| !l.trim().is_empty()).count();
    let (a, b) = (lignes(francais), lignes(traduit));
    if a != b {
        out.push(format!(
            "{fichier} : {b} lignes pour {a} en français. Reprends ce qui a changé."
        ));
    }
    let (avant, apres) = (intouchables(francais), intouchables(traduit));
    if avant != apres {
        let ecart: Vec<&String> = avant.symmetric_difference(&apres).collect();
        out.push(format!(
            "{fichier} : ces noms ne sont pas des deux côtés : {ecart:?}. Remets-les tels quels."
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn une_donnee_se_prepare_une_fois_par_langue() {
        static NOMS: ParLangue<String> = ParLangue::new(|code| format!("<{code}>"));
        assert_eq!(NOMS.lire(), "<fr>");
        assert_eq!(NOMS.lire_en("en"), "<en>");
        assert_eq!(NOMS.lire_en("tlh"), "<fr>");
        assert!(std::ptr::eq(NOMS.lire(), NOMS.lire_en("fr")));
        assert_eq!(document("Bonjour", &[("en", "Hello")]), "Bonjour");
        assert_eq!(document("Bonjour", &[("fr", "Salut")]), "Salut");
        assert!(catalogue("pas du JSON").is_empty());
        assert_eq!(catalogue(r#"{"Un":"One"}"#)["Un"], "One");
    }

    fn textes(v: Value) -> Textes {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn seuls_les_textes_se_traduisent() {
        let mut v = json!({
            "id": "texte", "nom": "Table", "motif": "Table",
            "parametres": [
                { "nom": "Table", "libelle": "texte", "sorte": "texte", "defaut": "texte" },
                { "nom": "c", "sorte": "liste", "defaut": [{ "nom": "Table" }],
                  "champs": [{ "nom": "Table", "defaut": "Table" }] },
                { "nom": "s", "choix": [{ "valeur": "texte", "libelle": "texte" }] }
            ],
            "canevas": { "notes": ["Table"], "cartes": [{ "modele": "texte", "etat": {
                "ligne:1": { "valeurs": { "texte": "Table", "unite": "Table", "autre": "Table" } } } }] },
            "liens": [{ "de": "Table", "vers": "Table", "sortie": "texte" }],
            "exemple": { "colonnes": ["Table"], "lignes": [{ "Table": "texte" }], "valeur": "texte" }
        });
        let t = textes(json!({ "Table": "TABLE", "texte": "TEXTE" }));
        traduire(&mut v, "", &t);
        assert_eq!(
            v,
            json!({
                "id": "texte", "nom": "TABLE", "motif": "Table",
                "parametres": [
                    { "nom": "Table", "libelle": "TEXTE", "sorte": "texte", "defaut": "texte" },
                    { "nom": "c", "sorte": "liste", "defaut": [{ "nom": "TABLE" }],
                      "champs": [{ "nom": "Table", "defaut": "TABLE" }] },
                    { "nom": "s", "choix": [{ "valeur": "texte", "libelle": "TEXTE" }] }
                ],
                "canevas": { "notes": ["TABLE"], "cartes": [{ "modele": "texte", "etat": {
                    "ligne:1": { "valeurs": { "texte": "TABLE", "unite": "Table", "autre": "TABLE" } } } }] },
                "liens": [{ "de": "TABLE", "vers": "TABLE", "sortie": "texte" }],
                "exemple": { "colonnes": ["TABLE"], "lignes": [{ "TABLE": "texte" }], "valeur": "TEXTE" }
            })
        );
        // Une liste nue : le nom de ses types est un identifiant.
        let mut l = json!([{ "nom": "Table", "role": "Table" }]);
        traduire(&mut l, "champs", &t);
        assert_eq!(l, json!([{ "nom": "Table", "role": "TABLE" }]));
    }

    #[test]
    fn un_gabarit_seul_n_est_pas_un_texte() {
        assert_eq!(est_lu("texte", "", "{{ a.b }}\n{{ c }}"), None);
        assert_eq!(est_lu("texte", "", "{{ a.b }} : x"), Some(true));
        assert_eq!(est_lu("texte", "", "12, 3"), None);
        assert_eq!(est_lu("name", "", "npm"), Some(false));
        assert_eq!(est_lu("sorte", "", "npm"), None);
    }

    #[test]
    fn les_noms_a_garder_se_reconnaissent() {
        let vus = |t: &str| intouchables(t).into_iter().collect::<Vec<_>>();
        assert_eq!(
            vus("{n} de {nom_2}, {{ a.b }}"),
            ["nom_2", "{a.b}", "{nom_2}", "{n}"]
        );
        // Ni du JSON, ni une accolade seule.
        assert_eq!(vus("{ \"a\": 1 }, {} et {fin"), Vec::<String>::new());
        assert_eq!(
            vus("binome.etat.lire(), lire_carte. Un_Nom, fin."),
            ["binome.etat.lire", "lire_carte"]
        );
    }

    #[test]
    fn un_texte_seul_garde_tous_ses_noms() {
        let v = json!({ "nom": "Ouvre {a} et {b}" });
        let t = textes(json!({ "Ouvre {a} et {b}": "Open {a}" }));
        assert_eq!(fautes(&v, "", &[], &t, "f").len(), 1);
    }

    #[test]
    fn chaque_faute_dit_quoi_faire() {
        let v = json!({ "nom": "Un", "aide": "Lis {n} avec lire_carte", "name": "npm" });
        let juste = textes(json!({
            "Un": "One", "Lis {n} avec lire_carte": "Read {n} with lire_carte",
            "npm": "npm", "{n} mot": { "one": "a word", "other": "{n} words" }
        }));
        let aussi = ["{n} mot".to_string()];
        assert_eq!(fautes(&v, "", &aussi, &juste, "f"), Vec::<String>::new());
        let mut faux = juste.clone();
        faux.remove("Un");
        faux.insert("Deux".into(), json!("Two"));
        faux.insert("npm".into(), json!(" "));
        faux.insert("{n} mot".into(), json!({ "one": "{m} word" }));
        faux.insert(
            "Lis {n} avec lire_carte".into(),
            json!("Read {m} with read_card"),
        );
        let dites = fautes(&v, "", &aussi, &faux, "f").join("\n");
        for d in [
            "ajoute la clé \"Un\"",
            "la clé \"Deux\" ne sert plus",
            "\"npm\" vaut un texte",
            "\"{n} mot\" vaut un texte",
            "[\"lire_carte\", \"read_card\", \"{m}\", \"{n}\"]",
        ] {
            assert!(dites.contains(d), "{d}\n{dites}");
        }
        assert_eq!(dites.lines().count(), 5, "{dites}");
    }

    #[test]
    fn un_document_garde_ses_noms_et_ses_paragraphes() {
        let f = "Va, {humain}.\n\nPuis binome.etat.lire() et lister_agents.";
        assert_eq!(
            fautes_document(
                f,
                "Go, {humain}.\nThen binome.etat.lire() and lister_agents.",
                "g"
            ),
            Vec::<String>::new()
        );
        let dites = fautes_document(f, "Go. binome.etat.read", "g");
        assert_eq!(dites.len(), 2);
        assert!(dites[0].contains("1 lignes pour 2"));
        assert!(dites[1].contains("lister_agents") && dites[1].contains("{humain}"));
    }
}
