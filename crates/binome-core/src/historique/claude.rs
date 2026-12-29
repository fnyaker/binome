//! Une conversation de Claude : une liste de messages, chacun lié à celui
//! d'avant ; une question corrigée ouvre une branche.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use super::{MAX_PIECES, Piece, date, joindre, nul, piece};

#[derive(Deserialize)]
pub(super) struct Message {
    #[serde(default, deserialize_with = "nul")]
    uuid: String,
    #[serde(default, deserialize_with = "nul")]
    parent_message_uuid: String,
    #[serde(default, deserialize_with = "nul")]
    sender: String,
    #[serde(default, deserialize_with = "nul")]
    text: String,
    #[serde(default, deserialize_with = "nul")]
    content: Vec<Bloc>,
    #[serde(default)]
    created_at: Value,
    #[serde(default, deserialize_with = "nul")]
    attachments: Vec<Jointe>,
    #[serde(default, deserialize_with = "nul")]
    files: Vec<Jointe>,
}

#[derive(Deserialize)]
struct Bloc {
    #[serde(default, rename = "type", deserialize_with = "nul")]
    genre: String,
    #[serde(default, deserialize_with = "nul")]
    text: String,
    #[serde(default, deserialize_with = "nul")]
    name: String,
    #[serde(default)]
    input: Value,
}

#[derive(Deserialize)]
struct Jointe {
    #[serde(default, deserialize_with = "nul")]
    file_name: String,
    extracted_content: Option<String>,
}

/// Les messages de la dernière branche, du premier au dernier.
pub(super) fn messages(liste: Vec<Message>) -> Vec<super::Message> {
    let garde = branche(&liste);
    let gardes = liste.into_iter().zip(garde).filter(|(_, g)| *g);
    gardes.filter_map(|(m, _)| message(m)).collect()
}

/// Quels messages mènent au plus récent. Sans liens entre eux, tous.
fn branche(liste: &[Message]) -> Vec<bool> {
    let places: HashMap<&str, usize> = liste
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.uuid.is_empty())
        .map(|(i, m)| (m.uuid.as_str(), i))
        .collect();
    let parent = |i: usize| places.get(liste[i].parent_message_uuid.as_str()).copied();
    if !(0..liste.len()).any(|i| parent(i).is_some()) {
        return vec![true; liste.len()];
    }
    let mut garde = vec![false; liste.len()];
    let mut ici = (0..liste.len()).max_by_key(|i| date(&liste[*i].created_at));
    while let Some(i) = ici.filter(|i| !garde[*i]) {
        garde[i] = true;
        ici = parent(i);
    }
    garde
}

fn message(m: Message) -> Option<super::Message> {
    let humain = m.sender == "human";
    if !humain && m.sender != "assistant" {
        return None;
    }
    let dits = m.content.iter().filter(|b| b.genre == "text");
    let mut texte = joindre(dits.map(|b| b.text.as_str()));
    if texte.is_empty() {
        texte = joindre([m.text.as_str()].into_iter());
    }
    let mut pieces: Vec<Piece> = m.content.iter().filter_map(ecrit).collect();
    for j in &m.attachments {
        pieces.push(piece(&j.file_name, j.extracted_content.as_deref()));
    }
    for j in &m.files {
        let p = piece(&j.file_name, None);
        // Un texte collé est dans les deux listes.
        if !pieces.iter().any(|deja| deja.nom == p.nom) {
            pieces.push(p);
        }
    }
    pieces.truncate(MAX_PIECES);
    Some(super::Message {
        humain,
        quand: date(&m.created_at),
        texte,
        pieces,
    })
}

/// Un document ou un fichier écrit en entier par Claude ; ses retouches, qui ne
/// disent qu'un bout de texte, restent dans l'archive.
fn ecrit(b: &Bloc) -> Option<Piece> {
    if b.genre != "tool_use" {
        return None;
    }
    let lire = |cle: &str| b.input[cle].as_str();
    match b.name.as_str() {
        "artifacts" => Some(piece(lire("title")?, Some(lire("content")?))),
        "create_file" => Some(piece(lire("path")?, Some(lire("file_text")?))),
        _ => None,
    }
}
