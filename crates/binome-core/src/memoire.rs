//! La mémoire du projet (voir `docs/connaissances.md` § 4) : de courtes notes,
//! dans le document, que l'humain et ses agents lisent et écrivent.

use binome_langue::tr;
use loro::{LoroDoc, LoroMap, LoroValue, ValueOrContainer};
use serde::Serialize;

use crate::ops::{child_map, string_of};
use crate::{CoreError, Result, new_id, schema};

/// Un titre fait 80 caractères au plus.
pub const MAX_TITRE: usize = 80;
/// Un texte fait 2 000 caractères au plus.
pub const MAX_TEXTE: usize = 2000;
/// Un projet garde 200 notes au plus.
pub const MAX_NOTES: usize = 200;

/// Une note de la mémoire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Souvenir {
    pub id: String,
    pub titre: String,
    pub texte: String,
    /// Le nom de qui l'a écrite en dernier.
    pub auteur: String,
    /// Quand (RFC 3339).
    pub quand: String,
    /// Épinglée par l'humain : un agent n'y touche pas.
    pub epingle: bool,
}

/// Ce qu'on demande de retenir ; avec un `id`, la note est corrigée.
#[derive(Debug, Clone, Copy)]
pub struct Note<'a> {
    pub id: Option<&'a str>,
    pub titre: &'a str,
    pub texte: &'a str,
    /// Absent : l'épingle ne change pas.
    pub epingle: Option<bool>,
    pub auteur: &'a str,
    pub quand: &'a str,
}

fn refus<T>(texte: impl Into<String>) -> Result<T> {
    Err(CoreError::Refus(texte.into()))
}

fn lire(id: &str, m: &LoroMap) -> Souvenir {
    let texte = |cle| string_of(m, cle).unwrap_or_default();
    Souvenir {
        id: id.to_string(),
        titre: texte("titre"),
        texte: texte("texte"),
        auteur: texte("auteur"),
        quand: texte("quand"),
        epingle: matches!(
            m.get("epingle"),
            Some(ValueOrContainer::Value(LoroValue::Bool(true)))
        ),
    }
}

/// Toutes les notes : les épinglées d'abord, puis les plus récentes.
pub fn souvenirs(doc: &LoroDoc) -> Vec<Souvenir> {
    let mut out = Vec::new();
    doc.get_map(schema::MEMOIRE).for_each(|id, v| {
        if let ValueOrContainer::Container(c) = v
            && let Ok(m) = c.into_map()
        {
            out.push(lire(id, &m));
        }
    });
    out.sort_by(|a, b| {
        (b.epingle, &b.quand)
            .cmp(&(a.epingle, &a.quand))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

pub fn souvenir(doc: &LoroDoc, id: &str) -> Option<Souvenir> {
    let m = child_map(&doc.get_map(schema::MEMOIRE), id).ok()?;
    Some(lire(id, &m))
}

/// La note `id`, si celui qui demande peut la changer.
fn modifiable(doc: &LoroDoc, id: &str, agent: bool) -> Result<Souvenir> {
    let Some(s) = souvenir(doc, id) else {
        return refus(tr!("Note introuvable dans la mémoire : « {id} »."));
    };
    if agent && s.epingle {
        return refus(tr!(
            "La note « {} » est épinglée par l'humain : elle ne se change pas. Dis-lui ce qui devrait changer.",
            s.titre
        ));
    }
    Ok(s)
}

/// Un texte sans blancs autour, dans sa limite.
fn borne<'a>(texte: &'a str, quoi: &str, max: usize) -> Result<&'a str> {
    let texte = texte.trim();
    if texte.is_empty() {
        return refus(tr!("Il manque {quoi} de la note."));
    }
    let n = texte.chars().count();
    if n > max {
        return refus(tr!(
            "Trop long : {quoi} d'une note fait {max} caractères au plus ({n} ici)."
        ));
    }
    Ok(texte)
}

/// Écrit une note, ou la corrige ; `agent` : c'est un agent qui écrit. Un
/// refus n'a rien changé.
pub fn retenir(doc: &LoroDoc, n: &Note, agent: bool) -> Result<Souvenir> {
    let titre = borne(n.titre, tr!("le titre"), MAX_TITRE)?;
    let texte = borne(n.texte, tr!("le texte"), MAX_TEXTE)?;
    let notes = doc.get_map(schema::MEMOIRE);
    let (id, avant) = match n.id {
        Some(id) => (id.to_string(), Some(modifiable(doc, id, agent)?)),
        None => (new_id(), None),
    };
    if avant.is_none() && notes.len() >= MAX_NOTES {
        return refus(tr!(
            "La mémoire est pleine ({MAX_NOTES} notes) : corrige ou oublie une note d'abord."
        ));
    }
    let m = match &avant {
        Some(_) => child_map(&notes, &id)?,
        None => notes.insert_container(&id, LoroMap::new())?,
    };
    m.insert("titre", titre)?;
    m.insert("texte", texte)?;
    m.insert("auteur", n.auteur)?;
    m.insert("quand", n.quand)?;
    let epingle = n.epingle.unwrap_or(avant.is_some_and(|a| a.epingle));
    m.insert("epingle", epingle)?;
    Ok(lire(&id, &m))
}

/// Retire une note ; rend ce qu'elle disait.
pub fn oublier(doc: &LoroDoc, id: &str, agent: bool) -> Result<Souvenir> {
    let s = modifiable(doc, id, agent)?;
    doc.get_map(schema::MEMOIRE).delete(id)?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note<'a>(titre: &'a str, texte: &'a str, quand: &'a str) -> Note<'a> {
        Note {
            id: None,
            titre,
            texte,
            epingle: None,
            auteur: "Claude",
            quand,
        }
    }

    #[test]
    fn a_note_is_kept_corrected_and_forgotten() {
        let doc = LoroDoc::new();
        assert!(souvenirs(&doc).is_empty());
        let s = retenir(&doc, &note(" Port ", "Le 8080. ", "1"), true).unwrap();
        assert_eq!(
            s,
            Souvenir {
                id: s.id.clone(),
                titre: "Port".into(),
                texte: "Le 8080.".into(),
                auteur: "Claude".into(),
                quand: "1".into(),
                epingle: false,
            }
        );
        assert_eq!(souvenir(&doc, &s.id), Some(s.clone()));
        let corrige = Note {
            id: Some(&s.id),
            auteur: "Alice",
            ..note("Port", "Le 9090.", "2")
        };
        let t = retenir(&doc, &corrige, true).unwrap();
        assert_eq!((t.id.as_str(), t.texte.as_str()), (&*s.id, "Le 9090."));
        assert_eq!((t.auteur.as_str(), t.quand.as_str()), ("Alice", "2"));
        assert_eq!(souvenirs(&doc), std::slice::from_ref(&t));
        assert_eq!(oublier(&doc, &s.id, true).unwrap(), t);
        assert!(souvenirs(&doc).is_empty());
        for e in [
            oublier(&doc, &s.id, false).unwrap_err(),
            retenir(&doc, &corrige, false).unwrap_err(),
        ] {
            assert_eq!(
                e.to_string(),
                format!("Note introuvable dans la mémoire : « {} ».", s.id)
            );
        }
    }

    #[test]
    fn an_agent_leaves_a_pinned_note_alone() {
        let doc = LoroDoc::new();
        let epingler = Note {
            epingle: Some(true),
            ..note("Règle", "Jamais le vendredi.", "1")
        };
        let s = retenir(&doc, &epingler, false).unwrap();
        assert!(s.epingle);
        let change = Note {
            id: Some(&s.id),
            ..note("Règle", "Autre", "2")
        };
        for e in [
            retenir(&doc, &change, true).unwrap_err(),
            oublier(&doc, &s.id, true).unwrap_err(),
        ] {
            assert!(e.to_string().contains("épinglée par l'humain"), "{e}");
        }
        assert_eq!(souvenir(&doc, &s.id), Some(s.clone()));
        // L'humain la corrige : l'épingle reste, sauf s'il l'enlève.
        assert!(retenir(&doc, &change, false).unwrap().epingle);
        let libre = Note {
            epingle: Some(false),
            ..change
        };
        assert!(!retenir(&doc, &libre, false).unwrap().epingle);
        assert!(retenir(&doc, &change, true).is_ok());
    }

    #[test]
    fn pinned_notes_come_first_then_the_newest() {
        let doc = LoroDoc::new();
        for (titre, quand, epingle) in [("a", "1", false), ("b", "3", false), ("c", "2", true)] {
            let n = Note {
                epingle: Some(epingle),
                ..note(titre, "t", quand)
            };
            retenir(&doc, &n, false).unwrap();
        }
        let titres: Vec<String> = souvenirs(&doc).into_iter().map(|s| s.titre).collect();
        assert_eq!(titres, ["c", "b", "a"]);
    }

    #[test]
    fn a_note_stays_short_and_the_memory_small() {
        let doc = LoroDoc::new();
        let dit = |titre: &str, texte: &str| {
            retenir(&doc, &note(titre, texte, "1"), true).map_err(|e| e.to_string())
        };
        assert_eq!(dit(" ", "t").unwrap_err(), "Il manque le titre de la note.");
        assert_eq!(
            dit("t", "\n").unwrap_err(),
            "Il manque le texte de la note."
        );
        let e = |n| "é".repeat(n);
        assert_eq!(
            dit(&e(81), "t").unwrap_err(),
            "Trop long : le titre d'une note fait 80 caractères au plus (81 ici)."
        );
        assert!(dit("t", &e(2001)).is_err());
        assert!(souvenirs(&doc).is_empty(), "un refus n'écrit rien");
        let s = dit(&e(80), &e(2000)).unwrap();
        for i in 1..MAX_NOTES {
            dit(&format!("n{i}"), "t").unwrap();
        }
        assert_eq!(souvenirs(&doc).len(), MAX_NOTES);
        assert!(dit("de trop", "t").unwrap_err().contains("pleine"));
        // Pleine, elle se corrige encore.
        let corrige = Note {
            id: Some(&s.id),
            ..note("t", "t", "2")
        };
        assert!(retenir(&doc, &corrige, true).is_ok());
    }
}
