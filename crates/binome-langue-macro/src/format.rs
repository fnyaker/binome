//! Un texte écrit pour `format!` : ce qu'il montre et les valeurs qu'il cite.

#[derive(Debug, PartialEq)]
pub struct Valeur {
    /// Son nom, ou son rang.
    pub nom: String,
    /// Ce qui suit le nom dans les accolades : `:.1`, `:?`…
    pub forme: String,
}

#[derive(Debug, PartialEq)]
pub struct Texte {
    /// Le texte tel que `format!` le lit, sans la précision après `||`.
    pub source: String,
    /// La clé du catalogue : accolades simples, chaque valeur par son nom seul.
    pub cle: String,
    pub valeurs: Vec<Valeur>,
}

impl Texte {
    pub fn lire(texte: &str) -> Result<Self, String> {
        let mut cle = String::new();
        let mut valeurs: Vec<Valeur> = Vec::new();
        let mut rang = 0;
        let mut reste = texte;
        while let Some(i) = reste.find(['{', '}']) {
            cle.push_str(&reste[..i]);
            let suite = &reste[i..];
            if suite.starts_with("{{") || suite.starts_with("}}") {
                cle.push_str(&suite[..1]);
                reste = &suite[2..];
                continue;
            }
            // Sans calcul de place : une boucle sans fin bloquerait le compilateur.
            let (dedans, apres) = suite
                .split_once('}')
                .ok_or("une accolade n'est pas fermée")?;
            let dedans = dedans
                .strip_prefix('{')
                .ok_or("une accolade se ferme sans s'ouvrir")?;
            let (nom, forme) = dedans.split_at(dedans.find(':').unwrap_or(dedans.len()));
            if forme.contains(['$', '*']) {
                return Err("une largeur ou une précision variable ne se traduit pas : écris la valeur avant".into());
            }
            let nom = if nom.is_empty() {
                rang += 1;
                (rang - 1).to_string()
            } else {
                nom.trim().to_string()
            };
            cle.push_str(&format!("{{{nom}}}"));
            match valeurs.iter().find(|v| v.nom == nom) {
                Some(v) if v.forme != forme => {
                    return Err(format!(
                        "« {nom} » s'écrit de deux façons : donne deux noms"
                    ));
                }
                Some(_) => {}
                None => valeurs.push(Valeur {
                    nom,
                    forme: forme.to_string(),
                }),
            }
            reste = apres;
        }
        cle.push_str(reste);
        Ok(Self {
            source: texte.split("||").next().unwrap_or_default().to_string(),
            cle,
            valeurs,
        })
    }

    pub fn cite(&self, nom: &str) -> bool {
        self.valeurs.iter().any(|v| v.nom == nom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lu(texte: &str) -> (String, Vec<(String, String)>) {
        let t = Texte::lire(texte).unwrap();
        let v = t.valeurs.into_iter().map(|v| (v.nom, v.forme)).collect();
        (t.cle, v)
    }

    fn valeurs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn la_cle_ne_garde_que_le_nom_des_valeurs() {
        assert_eq!(lu("Rien."), ("Rien.".into(), vec![]));
        assert_eq!(
            lu("« {nom} » : {taille:.1} Mo"),
            (
                "« {nom} » : {taille} Mo".into(),
                valeurs(&[("nom", ""), ("taille", ":.1")])
            )
        );
        assert_eq!(
            lu("{} sur {:?}, {x}, {}"),
            (
                "{0} sur {1}, {x}, {2}".into(),
                valeurs(&[("0", ""), ("1", ":?"), ("x", ""), ("2", "")])
            )
        );
    }

    #[test]
    fn une_valeur_citee_deux_fois_ne_compte_qu_une_fois() {
        assert_eq!(
            lu("{0} et {0}"),
            ("{0} et {0}".into(), valeurs(&[("0", "")]))
        );
        assert!(Texte::lire("{a} et {a:?}").is_err());
    }

    #[test]
    fn les_accolades_doublees_sont_du_texte() {
        assert_eq!(lu("{{ {a} }}"), ("{ {a} }".into(), valeurs(&[("a", "")])));
    }

    #[test]
    fn la_precision_reste_dans_la_cle_seulement() {
        let t = Texte::lire("Passé||verbe").unwrap();
        assert_eq!(
            (t.source.as_str(), t.cle.as_str()),
            ("Passé", "Passé||verbe")
        );
        assert_eq!(Texte::lire("Été").unwrap().source, "Été");
    }

    #[test]
    fn un_texte_mal_ecrit_se_refuse() {
        for faux in ["{a", "a }", "{a:>l$}", "{:.*}"] {
            assert!(Texte::lire(faux).is_err(), "{faux}");
        }
    }

    #[test]
    fn dit_si_une_valeur_est_citee() {
        let t = Texte::lire("{a} {b}").unwrap();
        assert_eq!([t.cite("a"), t.cite("b"), t.cite("c")], [true, true, false]);
    }
}
