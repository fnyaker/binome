//! Les paramètres d'un modèle : leur schéma, la vérification des valeurs
//! données et leur report dans le manifeste (voir `docs/modeles.md`, § 2).

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Au plus 100 lignes dans un paramètre « liste ».
const MAX_LIGNES: usize = 100;
/// Longueur maximale d'un texte.
const MAX_TEXTE: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sorte {
    Texte,
    Nombre,
    Case,
    Choix,
    /// Un chemin (ou un motif) de fichier du projet.
    Fichier,
    /// Un sujet du bus.
    Sujet,
    /// Le nom d'un agent du projet ; vide : le créateur de la carte.
    Agent,
    /// Le nom d'un rôle des réglages ; vide : tous.
    Role,
    /// Des lignes, chacune avec les mêmes `champs` et un `id` stable.
    Liste,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choix {
    pub valeur: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parametre {
    pub nom: String,
    pub libelle: String,
    pub sorte: Sorte,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defaut: Option<Value>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub aide: String,
    /// Pour un fichier : le motif de ceux que l'interface propose
    /// (`**/*.csv`) ; vide, elle ne propose rien.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub motif: String,
    /// Dans une liste : le champ ne se montre que si un autre a cette valeur
    /// (`regle=file`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub si: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choix: Vec<Choix>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub champs: Vec<Parametre>,
}

impl Parametre {
    /// Sa valeur quand rien n'est donné.
    fn defaut(&self) -> Value {
        self.defaut.clone().unwrap_or_else(|| match self.sorte {
            Sorte::Nombre => json!(0),
            Sorte::Case => json!(false),
            Sorte::Liste => json!([]),
            Sorte::Choix => json!(self.choix.first().map(|c| &c.valeur)),
            _ => json!(""),
        })
    }

    fn verifier(&self, valeur: &Value, chemin: &str) -> Result<Value, String> {
        let faux = |attendu: &str| tr!("Paramètre « {chemin} » invalide ({attendu} attendu).");
        match self.sorte {
            Sorte::Nombre => valeur
                .is_number()
                .then(|| valeur.clone())
                .ok_or_else(|| faux("nombre")),
            Sorte::Case => valeur
                .is_boolean()
                .then(|| valeur.clone())
                .ok_or_else(|| faux(tr!("vrai ou faux"))),
            Sorte::Choix => {
                let connu = |v: &str| self.choix.iter().any(|c| c.valeur == v);
                if valeur.as_str().is_some_and(connu) {
                    return Ok(valeur.clone());
                }
                let choix: Vec<&str> = self.choix.iter().map(|c| c.valeur.as_str()).collect();
                Err(faux(&choix.join(", ")))
            }
            Sorte::Liste => self.lignes(valeur.as_array().ok_or_else(|| faux("liste"))?, chemin),
            Sorte::Texte | Sorte::Fichier | Sorte::Sujet | Sorte::Agent | Sorte::Role => {
                let t = valeur.as_str().ok_or_else(|| faux("texte"))?.trim();
                if t.chars().count() > MAX_TEXTE {
                    return Err(faux(&tr!("texte de {MAX_TEXTE} caractères au plus")));
                }
                Ok(json!(t))
            }
        }
    }

    /// Les lignes d'une liste, chacune avec un `id` unique : le sien, sinon
    /// tiré de son premier texte.
    fn lignes(&self, lignes: &[Value], chemin: &str) -> Result<Value, String> {
        if lignes.len() > MAX_LIGNES {
            return Err(tr!(
                "Paramètre « {chemin} » trop long ({MAX_LIGNES} lignes au plus)."
            ));
        }
        let mut pris: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for (i, ligne) in lignes.iter().enumerate() {
            let chemin = format!("{chemin}, ligne {}", i + 1);
            let objet = ligne
                .as_object()
                .ok_or_else(|| tr!("Paramètre « {chemin} » invalide (objet attendu)."))?;
            let mut champs = objet.clone();
            let id = champs.remove("id");
            let mut propre = verifier_dans(&self.champs, &champs, &chemin)?;
            let base = id
                .as_ref()
                .and_then(Value::as_str)
                .filter(|i| !i.trim().is_empty())
                .map(|i| i.trim().to_string())
                .or_else(|| {
                    let premier = self.champs.first()?;
                    Some(identifiant(propre[&premier.nom].as_str()?))
                })
                .filter(|i| !i.is_empty())
                .unwrap_or_else(|| "ligne".into());
            let id = libre(&base, &pris);
            pris.push(id.clone());
            propre.insert("id".into(), json!(id));
            out.push(Value::Object(propre));
        }
        Ok(Value::Array(out))
    }
}

/// `base`, sinon `base-2`, `base-3`… : le premier qui n'est pas pris.
fn libre(base: &str, pris: &[String]) -> String {
    let suivants = (2..pris.len() + 2).map(|n| format!("{base}-{n}"));
    std::iter::once(base.to_string())
        .chain(suivants)
        .find(|c| !pris.contains(c))
        .unwrap_or_default() // jamais : il y a un candidat de plus que d'ids pris
}

/// Un identifiant lisible : minuscules sans accent, chiffres et tirets.
pub fn identifiant(nom: &str) -> String {
    let mut out = String::new();
    for c in nom.to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.chars()
        .take(40)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

fn verifier_dans(
    schema: &[Parametre],
    donnes: &Map<String, Value>,
    chemin: &str,
) -> Result<Map<String, Value>, String> {
    if let Some(inconnu) = donnes.keys().find(|c| !schema.iter().any(|p| &p.nom == *c)) {
        let connus: Vec<&str> = schema.iter().map(|p| p.nom.as_str()).collect();
        let faute = if chemin.is_empty() {
            tr!("Paramètre inconnu : « {inconnu} ».")
        } else {
            tr!("Paramètre inconnu : « {inconnu} » (« {chemin} »).")
        };
        return Err(if connus.is_empty() {
            tr!("{faute} Paramètres possibles : aucun.")
        } else {
            tr!("{faute} Paramètres possibles : {}.", connus.join(", "))
        });
    }
    schema
        .iter()
        .map(|p| {
            let nom = if chemin.is_empty() {
                p.nom.clone()
            } else {
                format!("{chemin}, {}", p.nom)
            };
            let valeur = match donnes.get(&p.nom) {
                None | Some(Value::Null) => p.defaut(),
                Some(v) => v.clone(),
            };
            Ok((p.nom.clone(), p.verifier(&valeur, &nom)?))
        })
        .collect()
}

/// Vérifie des valeurs : chaque paramètre du schéma en a une à la fin (celle
/// donnée, sinon celle d'avant, sinon le défaut). `null` remet le défaut.
pub fn verifier(
    schema: &[Parametre],
    avant: &Map<String, Value>,
    donnes: &Map<String, Value>,
) -> Result<Map<String, Value>, String> {
    // Une valeur d'avant que le schéma n'a plus est oubliée.
    let mut tout: Map<String, Value> = avant
        .iter()
        .filter(|(c, _)| schema.iter().any(|p| &p.nom == *c))
        .map(|(c, v)| (c.clone(), v.clone()))
        .collect();
    tout.extend(donnes.clone());
    verifier_dans(schema, &tout, "")
}

/// Les valeurs d'avant qui conviennent encore à un schéma qui a changé ; les
/// autres reprennent leur défaut.
pub fn reprendre(schema: &[Parametre], avant: &Map<String, Value>) -> Map<String, Value> {
    schema
        .iter()
        .map(|p| {
            let valeur = avant
                .get(&p.nom)
                .and_then(|v| p.verifier(v, &p.nom).ok())
                .unwrap_or_else(|| p.defaut());
            (p.nom.clone(), valeur)
        })
        .collect()
}

/// Remplace `{{parametre}}` dans tous les textes de `modele`, clés des objets
/// comprises. Dans une liste, ou pour une clé, un texte qui ne contient que des paramètres vides disparaît : un fichier
/// ou un sujet facultatif ne laisse rien dans le manifeste.
pub fn reporter(modele: &Value, valeurs: &Map<String, Value>) -> Value {
    match modele {
        Value::String(t) => json!(remplacer(t, valeurs)),
        Value::Array(l) => l
            .iter()
            .map(|v| reporter(v, valeurs))
            .filter(|v| v.as_str() != Some(""))
            .collect(),
        Value::Object(o) => o
            .iter()
            .map(|(c, v)| (remplacer(c, valeurs), reporter(v, valeurs)))
            .filter(|(c, _)| !c.is_empty())
            .collect(),
        autre => autre.clone(),
    }
}

fn remplacer(texte: &str, valeurs: &Map<String, Value>) -> String {
    let mut out = texte.to_string();
    for (nom, valeur) in valeurs {
        let v = match valeur {
            Value::String(t) => t.clone(),
            autre => autre.to_string(),
        };
        out = out.replace(&format!("{{{{{nom}}}}}"), &v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Vec<Parametre> {
        serde_json::from_value(json!([
            { "nom": "titre", "libelle": "Titre", "sorte": "texte" },
            { "nom": "n", "libelle": "N", "sorte": "nombre", "defaut": 3 },
            { "nom": "total", "libelle": "Total", "sorte": "case" },
            { "nom": "mode", "libelle": "Mode", "sorte": "choix",
              "choix": [{ "valeur": "a", "libelle": "A" }, { "valeur": "b", "libelle": "B" }] },
            { "nom": "fichier", "libelle": "Fichier", "sorte": "fichier" },
            { "nom": "colonnes", "libelle": "Colonnes", "sorte": "liste", "champs": [
                { "nom": "nom", "libelle": "Nom", "sorte": "texte", "defaut": "Sans nom" },
                { "nom": "large", "libelle": "Large", "sorte": "case" } ] }
        ]))
        .unwrap()
    }

    fn objet(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn v(donnes: Value) -> Result<Value, String> {
        verifier(&schema(), &Map::new(), &objet(donnes)).map(Value::Object)
    }

    #[test]
    fn missing_values_take_their_default() {
        assert_eq!(
            v(json!({ "titre": null })).unwrap(),
            json!({ "titre": "", "n": 3, "total": false, "mode": "a", "fichier": "", "colonnes": [] })
        );
        let nombre: Parametre =
            serde_json::from_value(json!({ "nom": "x", "libelle": "X", "sorte": "nombre" }))
                .unwrap();
        assert_eq!(nombre.defaut(), json!(0));
    }

    #[test]
    fn given_values_win_over_the_ones_before() {
        let avant = objet(json!({ "titre": "Avant", "n": 5, "disparu": 1 }));
        let r = verifier(
            &schema(),
            &avant,
            &objet(json!({ "n": 7, "titre": "  Après " })),
        )
        .unwrap();
        assert_eq!(
            (r["titre"].clone(), r["n"].clone()),
            (json!("Après"), json!(7))
        );
        let r = verifier(&schema(), &avant, &Map::new()).unwrap();
        assert_eq!(
            (r["titre"].clone(), r["n"].clone()),
            (json!("Avant"), json!(5))
        );
        assert!(!r.contains_key("disparu"));
        let r = verifier(&schema(), &avant, &objet(json!({ "n": null }))).unwrap();
        assert_eq!(r["n"], 3, "null remet le défaut");
    }

    #[test]
    fn wrong_values_are_refused_with_the_expected_kind() {
        for (donnes, erreur) in [
            (
                json!({ "titre": 3 }),
                "Paramètre « titre » invalide (texte attendu).",
            ),
            (
                json!({ "fichier": 3 }),
                "Paramètre « fichier » invalide (texte attendu).",
            ),
            (
                json!({ "n": "3" }),
                "Paramètre « n » invalide (nombre attendu).",
            ),
            (
                json!({ "total": 1 }),
                "Paramètre « total » invalide (vrai ou faux attendu).",
            ),
            (
                json!({ "mode": "c" }),
                "Paramètre « mode » invalide (a, b attendu).",
            ),
            (
                json!({ "colonnes": {} }),
                "Paramètre « colonnes » invalide (liste attendu).",
            ),
            (
                json!({ "colonnes": [3] }),
                "Paramètre « colonnes, ligne 1 » invalide (objet attendu).",
            ),
            (
                json!({ "colonnes": [{}, { "large": 3 }] }),
                "Paramètre « colonnes, ligne 2, large » invalide (vrai ou faux attendu).",
            ),
            (
                json!({ "colonnes": [{ "x": 3 }] }),
                "Paramètre inconnu : « x » (« colonnes, ligne 1 »). Paramètres possibles : nom, large.",
            ),
            (
                json!({ "x": 3 }),
                "Paramètre inconnu : « x ». Paramètres possibles : titre, n, total, mode, fichier, colonnes.",
            ),
        ] {
            assert_eq!(v(donnes).unwrap_err(), erreur);
        }
        assert_eq!(
            verifier(&[], &Map::new(), &objet(json!({ "x": 1 }))).unwrap_err(),
            "Paramètre inconnu : « x ». Paramètres possibles : aucun."
        );
    }

    #[test]
    fn sizes_are_bounded() {
        assert!(v(json!({ "titre": "é".repeat(4000) })).is_ok());
        assert!(
            v(json!({ "titre": "é".repeat(4001) }))
                .unwrap_err()
                .contains("4000")
        );
        assert!(v(json!({ "colonnes": vec![json!({}); 100] })).is_ok());
        assert_eq!(
            v(json!({ "colonnes": vec![json!({}); 101] })).unwrap_err(),
            "Paramètre « colonnes » trop long (100 lignes au plus)."
        );
    }

    #[test]
    fn each_line_has_a_stable_and_unique_id() {
        let r = v(json!({ "colonnes": [
            { "nom": "À faire" }, { "nom": "à faire" }, { "id": " garde ", "nom": "Fait" },
            { "id": "", "nom": "!!" }, { "id": 3 }
        ] }))
        .unwrap();
        let ids: Vec<&str> = r["colonnes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["a-faire", "a-faire-2", "garde", "ligne", "sans-nom"]);
        assert_eq!(
            r["colonnes"][0],
            json!({ "id": "a-faire", "nom": "À faire", "large": false })
        );
    }

    #[test]
    fn an_identifier_is_readable() {
        assert_eq!(identifiant("  Été : l'île (âgée) ÇÀ "), "ete-l-ile-agee-ca");
        assert_eq!(identifiant("îïôöùûüèëä"), "iioouuueea");
        assert_eq!(identifiant("???"), "");
        assert_eq!(identifiant(&"a".repeat(50)).len(), 40);
        assert_eq!(
            identifiant(&format!("{} b", "a".repeat(39))),
            "a".repeat(39)
        );
    }

    #[test]
    fn a_changed_schema_keeps_what_still_fits() {
        let avant = objet(json!({ "titre": "T", "n": "faux", "disparu": 1 }));
        let r = reprendre(&schema(), &avant);
        assert_eq!((r["titre"].clone(), r["n"].clone()), (json!("T"), json!(3)));
        assert_eq!(r.len(), 6);
    }

    #[test]
    fn values_are_written_into_the_manifest() {
        let valeurs = objet(json!({ "f": "a.csv", "vide": "", "n": 3 }));
        assert_eq!(
            reporter(
                &json!({ "fichiers": ["{{f}}", "{{vide}}", "x/{{n}}/{{vide}}"], "o": { "k": "{{f}}", "{{vide}}": 1, "{{f}}": "table" }, "b": true }),
                &valeurs
            ),
            json!({ "fichiers": ["a.csv", "x/3/"], "o": { "k": "a.csv", "a.csv": "table" }, "b": true })
        );
    }

    #[test]
    fn a_free_name_skips_every_taken_one() {
        let pris = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(libre("a", &[]), "a");
        assert_eq!(libre("a", &pris(&["b"])), "a");
        assert_eq!(libre("a", &pris(&["a"])), "a-2");
        assert_eq!(libre("a", &pris(&["a", "a-2"])), "a-3");
        assert_eq!(libre("a", &pris(&["a", "a-3"])), "a-2");
    }
}
