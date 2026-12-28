//! Les plugins que Binome propose sans les contenir (`docs/plugins.md` § 7), et
//! les cartes de plugin qui ouvrent un fichier (§ 6).

use binome_core::fichiers::{Chemin, Motif};
use binome_store::ProjectInfo;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::depot::{Depot, Installe};
use super::paquet::Ouvre;

/// Un plugin proposé : assez pour le montrer et le reconnaître.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Propose {
    pub(crate) nom: String,
    titre: String,
    version: String,
    pub(crate) empreinte: String,
    pub(crate) adresse: String,
    description: String,
    licence: String,
    /// Ce qui se télécharge, en octets.
    poids: u64,
    ouvre: Vec<Ouvre>,
}

/// Ceux que connaît ce Binome.
// Mutant équivalent tant que rien n'est publié : le catalogue livré est vide.
#[mutants::skip]
pub(crate) fn livre() -> Vec<Propose> {
    serde_json::from_str(include_str!("../../../../plugins/catalogue.json"))
        .expect("le catalogue livré est lisible")
}

impl Propose {
    pub(crate) fn vu(&self, ici: &[Installe]) -> Value {
        json!({
            "nom": self.nom, "titre": self.titre, "version": self.version,
            "empreinte": self.empreinte, "description": self.description,
            "licence": self.licence, "poids": self.poids,
            "installe": ici.iter().any(|i| i.fiche.empreinte == self.empreinte),
        })
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Dispo {
    Pret,
    Eteint,
    ATelecharger,
}

/// Une carte de plugin qui ouvre un fichier.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Avec {
    plugin: String,
    titre: String,
    modele: String,
    parametre: String,
    etat: Dispo,
    #[serde(skip_serializing_if = "Option::is_none")]
    poids: Option<u64>,
}

/// Une seule fois chaque carte, même si deux motifs conviennent.
fn regles<'a>(tous: &'a [Ouvre], chemin: &Chemin) -> Vec<&'a Ouvre> {
    let mut out: Vec<&Ouvre> = Vec::new();
    for o in tous {
        let convient = Motif::lire(&o.motif).is_ok_and(|m| m.correspond(chemin));
        if convient && !out.iter().any(|x| x.modele == o.modele) {
            out.push(o);
        }
    }
    out
}

/// Ce qui peut ouvrir ce fichier : d'abord ce qui est allumé, puis ce qui est
/// installé, puis ce qui se télécharge.
pub(crate) fn avec(
    depot: &Depot,
    proposes: &[Propose],
    projet: &ProjectInfo,
    chemin: &Chemin,
) -> Vec<Avec> {
    let ici = depot.versions(projet);
    let mut prets = Vec::new();
    let mut eteints = Vec::new();
    for (f, allume) in &ici {
        for o in regles(&f.ouvre, chemin) {
            let id = format!("{}:{}", f.nom, o.modele);
            let nom = f.modeles.iter().find(|m| m.id == id).map(|m| &m.nom);
            let un = |etat| Avec {
                plugin: f.nom.clone(),
                titre: nom.unwrap_or(&f.nom).clone(),
                modele: o.modele.clone(),
                parametre: o.parametre.clone(),
                etat,
                poids: None,
            };
            if *allume {
                prets.push(un(Dispo::Pret));
            } else {
                eteints.push(un(Dispo::Eteint));
            }
        }
    }
    let ailleurs = proposes
        .iter()
        .filter(|p| !ici.iter().any(|(f, _)| f.nom == p.nom))
        .flat_map(|p| {
            regles(&p.ouvre, chemin).into_iter().map(|o| Avec {
                plugin: p.nom.clone(),
                titre: p.titre.clone(),
                modele: o.modele.clone(),
                parametre: o.parametre.clone(),
                etat: Dispo::ATelecharger,
                poids: Some(p.poids),
            })
        });
    prets.into_iter().chain(eteints).chain(ailleurs).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::plugins::{est_empreinte, est_nom};

    #[test]
    fn the_shipped_catalogue_can_be_used() {
        for p in livre() {
            assert!(est_nom(&p.nom) && est_empreinte(&p.empreinte), "{}", p.nom);
            assert!(p.adresse.starts_with("https://"), "{}", p.nom);
            assert!(!p.titre.is_empty() && !p.licence.is_empty() && p.poids > 0);
            for o in &p.ouvre {
                Motif::lire(&o.motif).unwrap();
            }
        }
    }

    #[test]
    fn a_card_is_offered_once_for_a_file() {
        let o = |motif: &str, modele: &str| Ouvre {
            motif: motif.into(),
            modele: modele.into(),
            parametre: "f".into(),
        };
        let tous = [
            o("**/*.csv", "a"),
            o("**/a.*", "a"),
            o("*.txt", "b"),
            o("**/a.*", "c"),
        ];
        let vus = |c: &str| -> Vec<String> {
            regles(&tous, &Chemin::lire(c).unwrap())
                .iter()
                .map(|o| o.modele.clone())
                .collect()
        };
        assert_eq!(vus("x/a.csv"), ["a", "c"]);
        assert_eq!(vus("b.txt"), ["b"]);
        assert!(vus("b.pdf").is_empty());
    }
}
