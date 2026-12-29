//! Un passage trouvé, tel que l'humain et les agents le reçoivent ; et ce que
//! chacun peut lire.

use binome_connaissances::extrait::extraire;
use binome_connaissances::index::Trouve;
use binome_core::fichiers::Racine;
use binome_core::historique::Service;
use binome_store::coffre::Masque;
use serde::Serialize;

use super::sources::{self, Donnees};
use crate::room::Room;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Resultat {
    #[serde(rename = "ref")]
    pub(crate) reference: String,
    #[serde(rename = "type")]
    pub(crate) genre: String,
    pub(crate) titre: String,
    pub(crate) extrait: String,
    /// En unités UTF-16 dans l'extrait.
    pub(crate) marques: Vec<(usize, usize)>,
    pub(crate) chemin: Option<String>,
    pub(crate) lignes: Option<(u32, u32)>,
    pub(crate) page: Option<u32>,
    pub(crate) canevas: Option<String>,
    pub(crate) cible: Option<String>,
    pub(crate) auteur: Option<String>,
    pub(crate) quand: Option<String>,
    pub(crate) par: Vec<&'static str>,
}

/// `src/a.rs:10-24`, `rapport.pdf p.3`, `notes.txt`.
pub(super) fn reference_fichier(
    chemin: &str,
    lignes: Option<(u32, u32)>,
    page: Option<u32>,
) -> String {
    match (lignes, page) {
        (Some((a, b)), _) if a == b => format!("{chemin}:{a}"),
        (Some((a, b)), _) => format!("{chemin}:{a}-{b}"),
        (None, Some(p)) => format!("{chemin} p.{p}"),
        (None, None) => chemin.into(),
    }
}

impl Resultat {
    pub(super) fn de(t: Trouve, mots: &[String], masque: &Masque) -> Resultat {
        let d = Donnees::lire(&t.donnees);
        // Masqué en entrant dans l'index ; un secret déclaré depuis l'est ici.
        let e = extraire(&masque.mask(&t.passage.texte), mots);
        let chemin = t.cle.strip_prefix("fichier:").map(String::from);
        let reference = match (&chemin, &d.cible) {
            (Some(c), _) => reference_fichier(c, t.passage.lignes, t.passage.page),
            (None, Some(id)) => {
                reference_fichier(&sources::cle(&t.genre, id), None, t.passage.page)
            }
            (None, None) => t.cle.clone(),
        };
        let titre = match &chemin {
            Some(_) if !t.passage.titre.is_empty() => t.passage.titre,
            Some(c) => c.rsplit('/').next().unwrap_or_default().into(),
            None => t.titre,
        };
        let par = [(t.par_les_mots, "mots"), (t.par_le_sens, "sens")];
        Resultat {
            reference,
            genre: t.genre,
            titre: masque.mask(&titre),
            extrait: e.texte,
            marques: e.marques,
            lignes: t.passage.lignes.filter(|_| chemin.is_some()),
            page: t.passage.page,
            chemin,
            canevas: d.canevas,
            cible: d.cible,
            auteur: d.auteur,
            quand: d.quand,
            par: par.into_iter().filter(|p| p.0).map(|p| p.1).collect(),
        }
    }
}

/// Ce que peut lire un agent (`Some`), ou l'humain : le projet, les dossiers
/// supplémentaires que chacun voit, et les canaux dont il est membre. Un agent
/// qui n'est plus du projet ne lit rien.
pub(super) fn portees(room: &Room, agent: Option<&str>) -> Vec<String> {
    if let Some(a) = agent
        && room.chat().caller(a).is_err()
    {
        return Vec::new();
    }
    let mut out = vec![sources::PROJET.to_string()];
    if let Ok(racines) = room.racines_de(agent) {
        let dossiers = racines.toutes().into_iter().map(|(r, _, _)| r);
        out.extend(
            dossiers
                .filter(|r| *r != Racine::Travail)
                .map(|r| sources::portee_racine(&r)),
        );
    }
    out.extend(services_lisibles(room, agent.is_some()).map(sources::portee_service));
    let canaux = room.chat().canaux_prives(agent);
    out.extend(canaux.iter().map(|c| sources::portee_canal(c)));
    out
}

/// Les conversations importées : toutes pour l'humain ; pour un agent, celles
/// que l'humain a ouvertes.
fn services_lisibles(room: &Room, agent: bool) -> impl Iterator<Item = Service> {
    let base = room.chat().store().historique(&room.id).ok().flatten();
    let services = base.and_then(|h| h.services().ok()).unwrap_or_default();
    let lisibles = services.into_iter().filter(move |s| !agent || s.agents);
    lisibles.map(|s| s.service)
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_connaissances::decoupe::Passage;

    fn trouve(cle: &str, genre: &str, titre: &str, donnees: Donnees) -> Trouve {
        Trouve {
            cle: cle.into(),
            genre: genre.into(),
            titre: titre.into(),
            donnees: donnees.texte(),
            passage: Passage {
                titre: String::new(),
                texte: "le budget du mois".into(),
                lignes: Some((3, 3)),
                page: None,
            },
            par_les_mots: true,
            par_le_sens: false,
        }
    }

    #[test]
    fn a_file_is_cited_by_its_lines_or_its_page() {
        assert_eq!(reference_fichier("a.rs", Some((1, 9)), None), "a.rs:1-9");
        assert_eq!(reference_fichier("a.rs", Some((4, 4)), None), "a.rs:4");
        assert_eq!(reference_fichier("a.pdf", None, Some(3)), "a.pdf p.3");
        assert_eq!(reference_fichier("a.ods", None, None), "a.ods");
        let mots = vec!["budget".to_string()];
        let t = trouve("fichier:d/a.md", "fichier", "d/a.md", Donnees::default());
        let r = Resultat::de(t.clone(), &mots, &Masque::default());
        assert_eq!(
            (r.reference.as_str(), r.titre.as_str()),
            ("d/a.md:3", "a.md")
        );
        assert_eq!(r.chemin.as_deref(), Some("d/a.md"));
        assert_eq!((r.lignes, r.marques), (Some((3, 3)), vec![(3, 9)]));
        assert_eq!(r.par, ["mots"]);
        let mut t = t;
        t.passage.titre = "Plan > Argent".into();
        t.par_le_sens = true;
        let r = Resultat::de(t, &mots, &Masque::default());
        assert_eq!(r.titre, "Plan > Argent");
        assert_eq!(r.par, ["mots", "sens"]);
    }

    #[test]
    fn anything_else_is_cited_by_its_id_and_masked() {
        let d = Donnees {
            cible: Some("c1".into()),
            canevas: Some("root".into()),
            auteur: Some("Alice".into()),
            quand: Some("q".into()),
            ..Default::default()
        };
        let masque = Masque::new(vec![("SECRET".into(), "le budget du mois".into())]);
        let t = trouve("annotation:c1/2", "carte", "Annotation", d);
        let r = Resultat::de(t, &[], &masque);
        assert_eq!(r.reference, "carte:c1");
        assert_eq!((r.chemin, r.lignes), (None, None));
        assert_eq!(r.extrait, "[secret SECRET]");
        assert_eq!(r.canevas.as_deref(), Some("root"));
        assert_eq!(r.auteur.as_deref(), Some("Alice"));
        assert_eq!(
            serde_json::to_value(Resultat {
                par: vec!["sens"],
                ..Resultat::de(
                    trouve("x", "message", "T", Donnees::default()),
                    &[],
                    &masque
                )
            })
            .unwrap(),
            serde_json::json!({
                "ref": "x", "type": "message", "titre": "T", "extrait": "[secret SECRET]",
                "marques": [], "chemin": null, "lignes": null, "page": null, "canevas": null,
                "cible": null, "auteur": null, "quand": null, "par": ["sens"]
            })
        );
    }
}
