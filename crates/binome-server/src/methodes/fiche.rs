//! Le fichier d'une méthode (docs/methodes.md § 1), au format Agent Skills :
//! un en-tête YAML, puis le texte. Ce que Binome ne connaît pas de l'en-tête
//! est gardé tel quel.

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_norway::{Mapping, Value};

pub(super) const FICHIER: &str = "SKILL.md";
const MAX_NOM: usize = 64;
const MAX_DESCRIPTION: usize = 1024;
const MAX_TEXTE: usize = 40_000;
const MAX_MOTS: usize = 100;
const MAX_MOT: usize = 60;
const MAX_OUTILS: usize = 10;

const MOTS: &str = "binome-mots";
const QUAND: &str = "binome-quand";
const RIGUEUR: &str = "binome-rigueur";
const OUTIL: &str = "outil:";

/// Ce que fait un outil qui déclenche une méthode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Rigueur {
    /// Son texte suit la réponse de l'outil.
    #[default]
    Rappeler,
    /// Son nom seulement.
    Proposer,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Fiche {
    pub(crate) nom: String,
    pub(crate) description: String,
    pub(crate) mots: Vec<String>,
    pub(crate) outils: Vec<String>,
    pub(crate) rigueur: Rigueur,
    pub(crate) texte: String,
    /// L'en-tête tel qu'il a été lu.
    entete: Mapping,
}

/// Le nom d'une méthode, qui est aussi celui de son dossier.
pub(super) fn verifier_nom(nom: &str) -> Result<(), String> {
    let permis = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let bon = !nom.is_empty()
        && nom.len() <= MAX_NOM
        && nom.chars().all(permis)
        && !nom.starts_with('-')
        && !nom.ends_with('-')
        && !nom.contains("--");
    bon.then_some(()).ok_or_else(|| {
        tr!("Nom de méthode invalide : « {nom} ». Il faut 1 à {MAX_NOM} minuscules sans accent, chiffres ou tirets, sans tiret au bord ni doublé.")
    })
}

/// Des textes nets, sans vide ni doublon.
fn nets<'a>(liste: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in liste {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

impl Fiche {
    pub(super) fn nouvelle(nom: &str) -> Fiche {
        Fiche {
            nom: nom.into(),
            ..Fiche::default()
        }
    }

    /// Lit le fichier du dossier `nom`.
    pub(crate) fn lire(nom: &str, brut: &str) -> Result<Fiche, String> {
        verifier_nom(nom)?;
        let brut = brut.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        let (entete, texte) = brut
            .strip_prefix("---\n")
            .and_then(|r| {
                r.split_once("\n---\n")
                    .or(r.strip_suffix("\n---").map(|e| (e, "")))
            })
            .ok_or(tr!("Il manque l'en-tête, entre deux lignes « --- »."))?;
        let entete: Mapping =
            serde_norway::from_str(entete).map_err(|e| tr!("L'en-tête ne se lit pas : {e}."))?;
        let champ = |cle: &str| entete.get(cle).and_then(Value::as_str).unwrap_or_default();
        if champ("name") != nom {
            return Err(tr!(
                "Son nom (name) doit être celui de son dossier, « {nom} »."
            ));
        }
        let reglage = |cle: &str| {
            let donnees = entete.get("metadata").and_then(Value::as_mapping);
            donnees
                .and_then(|m| m.get(cle)?.as_str())
                .unwrap_or_default()
        };
        let quand = reglage(QUAND).split(',').map(str::trim);
        let fiche = Fiche {
            nom: nom.into(),
            description: champ("description").trim().into(),
            mots: nets(reglage(MOTS).split(',')),
            outils: nets(quand.filter_map(|q| q.strip_prefix(OUTIL))),
            rigueur: match reglage(RIGUEUR).trim() {
                "proposer" => Rigueur::Proposer,
                _ => Rigueur::Rappeler,
            },
            texte: texte.trim().into(),
            entete: entete.clone(),
        };
        fiche.verifier()?;
        Ok(fiche)
    }

    /// Range ce qui a été saisi, et dit ce qui ne va pas.
    pub(crate) fn nettoyer(&mut self) -> Result<(), String> {
        self.description = self.description.trim().into();
        self.texte = self.texte.trim().replace("\r\n", "\n");
        // La virgule sépare les mots dans le fichier.
        self.mots = nets(self.mots.iter().flat_map(|m| m.split(',')));
        self.outils = nets(self.outils.iter().map(String::as_str));
        if let Some(o) = self
            .outils
            .iter()
            .find(|o| crate::mcp::libelle_de(o).is_none())
        {
            return Err(tr!("Outil de Binome inconnu : « {o} »."));
        }
        self.verifier()
    }

    fn verifier(&self) -> Result<(), String> {
        verifier_nom(&self.nom)?;
        if self.description.is_empty() {
            return Err(
                tr!("Il manque la description : à quoi sert cette méthode, et quand.").into(),
            );
        }
        if self.texte.is_empty() {
            return Err(tr!("Il manque le texte : comment s'y prendre.").into());
        }
        let trop = [
            (self.description.chars().count() > MAX_DESCRIPTION)
                .then(|| tr!("La description fait {MAX_DESCRIPTION} caractères au plus.")),
            (self.texte.chars().count() > MAX_TEXTE)
                .then(|| tr!("Le texte fait {MAX_TEXTE} caractères au plus : mets le détail dans un fichier à côté.")),
            (self.mots.len() > MAX_MOTS).then(|| tr!("{MAX_MOTS} mots ou expressions au plus.")),
            (self.mots.iter().any(|m| m.chars().count() > MAX_MOT))
                .then(|| tr!("Un mot ou une expression fait {MAX_MOT} caractères au plus.")),
            (self.outils.len() > MAX_OUTILS).then(|| tr!("{MAX_OUTILS} outils au plus.")),
        ];
        trop.into_iter().flatten().next().map_or(Ok(()), Err)
    }

    /// Le fichier à écrire.
    pub(crate) fn brut(&self) -> String {
        let mut entete = self.entete.clone();
        entete.insert("name".into(), self.nom.as_str().into());
        entete.insert("description".into(), self.description.as_str().into());
        let mut donnees = match entete.get("metadata") {
            Some(Value::Mapping(m)) => m.clone(),
            _ => Mapping::new(),
        };
        let quand: Vec<String> = self.outils.iter().map(|o| format!("{OUTIL}{o}")).collect();
        let rigueur = match self.rigueur {
            Rigueur::Rappeler => "",
            Rigueur::Proposer => "proposer",
        };
        for (cle, valeur) in [
            (MOTS, self.mots.join(", ")),
            (QUAND, quand.join(", ")),
            (RIGUEUR, rigueur.to_string()),
        ] {
            if valeur.is_empty() {
                donnees.remove(cle);
            } else {
                donnees.insert(cle.into(), valeur.into());
            }
        }
        if donnees.is_empty() {
            entete.remove("metadata");
        } else {
            entete.insert("metadata".into(), donnees.into());
        }
        let entete = serde_norway::to_string(&entete).unwrap_or_default();
        format!("---\n{entete}---\n{}\n", self.texte)
    }

    /// Ce qu'elle coûte environ à lire, en jetons.
    pub(crate) fn jetons(&self) -> usize {
        self.texte.chars().count().div_ceil(4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTIERE: &str = "---\nname: expliquer\ndescription: Présenter un cours.\nlicense: MIT\nmetadata:\n  auteur: Ada\n  binome-mots: \"explique, c'est quoi,explique,\"\n  binome-quand: outil:creer_carte, demande\n  binome-rigueur: proposer\n---\n\n1. Pars d'un exemple.\n---\n2. Résume.\n";

    #[test]
    fn a_sheet_is_read_and_written_back_with_what_binome_does_not_know() {
        let f = Fiche::lire("expliquer", ENTIERE).unwrap();
        assert_eq!(f.description, "Présenter un cours.");
        assert_eq!(f.mots, ["explique", "c'est quoi"]);
        assert_eq!(f.outils, ["creer_carte"]);
        assert_eq!(f.rigueur, Rigueur::Proposer);
        assert_eq!(f.texte, "1. Pars d'un exemple.\n---\n2. Résume.");
        assert_eq!(f.jetons(), 9);
        let brut = f.brut();
        for reste in ["license: MIT", "auteur: Ada", "binome-rigueur: proposer"] {
            assert!(brut.contains(reste), "{brut}");
        }
        assert_eq!(Fiche::lire("expliquer", &brut).unwrap().brut(), brut);
        // Windows, et une marque d'ordre des octets.
        let windows = format!("\u{feff}{}", ENTIERE.replace('\n', "\r\n"));
        assert_eq!(Fiche::lire("expliquer", &windows).unwrap(), f);
    }

    #[test]
    fn a_new_sheet_only_says_what_is_set() {
        let mut f = Fiche::nouvelle("a-1");
        f.description = " Le titre : \"b\"\n".into();
        f.texte = "\r\nx\r\ny ".into();
        f.nettoyer().unwrap();
        let brut = f.brut();
        assert_eq!(
            brut,
            "---\nname: a-1\ndescription: 'Le titre : \"b\"'\n---\nx\ny\n"
        );
        let lue = Fiche::lire("a-1", &brut).unwrap();
        assert_eq!(lue.rigueur, Rigueur::Rappeler);
        assert_eq!(
            (lue.description, lue.texte),
            (f.description.clone(), f.texte.clone())
        );
        // Ce qu'on retire quitte le fichier.
        f.mots = vec!["un, deux".into(), " un ".into()];
        f.outils = vec!["creer_carte".into()];
        f.nettoyer().unwrap();
        assert_eq!(f.mots, ["un", "deux"]);
        let mut f = Fiche::lire("a-1", &f.brut()).unwrap();
        assert!(f.brut().contains("metadata"));
        f.mots.clear();
        f.outils.clear();
        assert_eq!(f.brut(), brut);
    }

    #[test]
    fn what_is_wrong_is_said() {
        let e = |nom: &str, brut: &str| Fiche::lire(nom, brut).unwrap_err();
        assert!(e("a", "bonjour").contains("en-tête"));
        assert!(e("a", "---\nname: a\n").contains("en-tête"));
        assert!(e("a", "---\n: [\n---\nx").contains("ne se lit pas"));
        assert!(e("a", "---\nname: b\ndescription: d\n---\nx").contains("dossier, « a »"));
        assert!(e("a", "---\nname: a\n---\nx").contains("description"));
        assert!(e("a", "---\nname: a\ndescription: d\n---").contains("texte"));
        for nom in [
            "",
            "A",
            "é",
            "a b",
            "-a",
            "a-",
            "a--b",
            "../a",
            &"a".repeat(65),
        ] {
            assert!(verifier_nom(nom).is_err(), "{nom}");
        }
        assert_eq!(verifier_nom(&"a".repeat(64)), Ok(()));
    }

    #[test]
    fn a_sheet_has_limits() {
        let bonne = Fiche {
            description: "é".repeat(MAX_DESCRIPTION),
            texte: "é".repeat(MAX_TEXTE),
            mots: (0..MAX_MOTS).map(|i| format!("{i:0>MAX_MOT$}")).collect(),
            outils: super::super::tests::outils(MAX_OUTILS),
            ..Fiche::nouvelle("a")
        };
        let essai = |f: &dyn Fn(&mut Fiche)| {
            let mut b = bonne.clone();
            f(&mut b);
            b.nettoyer()
        };
        assert_eq!(essai(&|_| {}), Ok(()));
        let refus = |f: &dyn Fn(&mut Fiche)| essai(f).unwrap_err();
        assert!(refus(&|f| f.description.push('é')).contains("1024"));
        assert!(refus(&|f| f.texte.push('é')).contains("40000"));
        assert!(refus(&|f| f.mots.push("x".into())).contains("100 mots"));
        assert!(refus(&|f| f.mots[0].push('x')).contains("60"));
        assert!(refus(&|f| f.outils = super::super::tests::outils(11)).contains("10 outils"));
        assert!(refus(&|f| f.outils[0] = "sudo".into()).contains("inconnu : « sudo »"));
    }
}
