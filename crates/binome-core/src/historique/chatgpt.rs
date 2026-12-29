//! Une conversation de ChatGPT : un arbre de messages, où chaque réponse
//! refaite ouvre une branche.

use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;
use serde_json::Value;

use super::{Piece, date, joindre, nul, piece};

pub(super) type Arbre = BTreeMap<String, Noeud>;

#[derive(Deserialize)]
pub(super) struct Noeud {
    message: Option<Brut>,
    parent: Option<String>,
}

#[derive(Deserialize)]
struct Brut {
    #[serde(default, deserialize_with = "nul")]
    author: Auteur,
    #[serde(default)]
    create_time: Value,
    #[serde(default, deserialize_with = "nul")]
    content: Contenu,
    recipient: Option<String>,
    #[serde(default, deserialize_with = "nul")]
    metadata: Details,
}

#[derive(Deserialize, Default)]
struct Auteur {
    #[serde(default, deserialize_with = "nul")]
    role: String,
}

#[derive(Deserialize, Default)]
struct Contenu {
    #[serde(default, deserialize_with = "nul")]
    content_type: String,
    #[serde(default, deserialize_with = "nul")]
    parts: Vec<Value>,
    /// Celui d'un `code` : ce que l'assistant envoie à un outil.
    #[serde(default, deserialize_with = "nul")]
    text: String,
}

#[derive(Deserialize, Default)]
struct Details {
    #[serde(default, deserialize_with = "nul")]
    is_visually_hidden_from_conversation: bool,
    #[serde(default, deserialize_with = "nul")]
    attachments: Vec<Value>,
}

/// Les messages de la branche affichée, du premier au dernier.
pub(super) fn messages(mut arbre: Arbre, courant: Option<String>) -> Vec<super::Message> {
    let connu = courant.filter(|c| arbre.contains_key(c));
    let mut ici = connu.or_else(|| dernier(&arbre));
    let mut out = Vec::new();
    // Retiré en passant : un arbre qui boucle s'arrête.
    while let Some(noeud) = ici.and_then(|id| arbre.remove(&id)) {
        out.extend(noeud.message.and_then(message));
        ici = noeud.parent;
    }
    out.reverse();
    out
}

/// Le message le plus récent qui n'a pas de suite.
fn dernier(arbre: &Arbre) -> Option<String> {
    let parents: HashSet<&String> = arbre.values().filter_map(|n| n.parent.as_ref()).collect();
    let quand = |n: &Noeud| n.message.as_ref().and_then(|m| date(&m.create_time));
    let feuilles = arbre.iter().filter(|(id, _)| !parents.contains(id));
    let derniere = feuilles.max_by_key(|(_, n)| quand(n));
    derniere.map(|(id, _)| id.clone())
}

fn message(m: Brut) -> Option<super::Message> {
    let humain = m.author.role == "user";
    if m.metadata.is_visually_hidden_from_conversation || !(humain || m.author.role == "assistant")
    {
        return None;
    }
    let quand = date(&m.create_time);
    let destinataire = m.recipient.as_deref().unwrap_or("all");
    if destinataire != "all" {
        // Le reste de ce qui part aux outils n'a jamais été montré.
        let ecrit = (destinataire == "canmore.create_textdoc").then(|| toile(&m.content))??;
        return Some(super::Message {
            humain,
            quand,
            texte: String::new(),
            pieces: vec![ecrit],
        });
    }
    if !["text", "multimodal_text"].contains(&m.content.content_type.as_str()) {
        return None;
    }
    let dits = m.content.parts.iter().filter_map(|p| match p {
        Value::String(t) => Some(t.as_str()),
        // Une question posée à la voix.
        p if p["content_type"] == "audio_transcription" => p["text"].as_str(),
        _ => None,
    });
    let texte = sans_marques(&joindre(dits));
    let nommees = m.metadata.attachments.iter();
    let mut pieces: Vec<Piece> = nommees
        .filter_map(|a| Some(piece(a["name"].as_str()?, None)))
        .collect();
    if pieces.is_empty() {
        let images = m.content.parts.iter();
        let images = images.filter(|p| p["content_type"] == "image_asset_pointer");
        pieces.extend(images.map(|_| piece("", None)));
    }
    pieces.truncate(super::MAX_PIECES);
    Some(super::Message {
        humain,
        quand,
        texte,
        pieces,
    })
}

/// Un document écrit dans le canevas de ChatGPT.
fn toile(c: &Contenu) -> Option<Piece> {
    let brut = c.parts.first().and_then(Value::as_str).unwrap_or(&c.text);
    let v: Value = serde_json::from_str(brut).ok()?;
    Some(piece(v["name"].as_str()?, Some(v["content"].as_str()?)))
}

const DEBUT: char = '\u{e200}';
const FIN: char = '\u{e201}';
const SEPARE: char = '\u{e202}';

/// Les marques que l'interface de ChatGPT remplace à l'affichage : une
/// citation disparaît, un nom propre rend son texte.
fn sans_marques(texte: &str) -> String {
    let mut out = String::with_capacity(texte.len());
    let mut reste = texte;
    while let Some((avant, suite)) = reste.split_once(DEBUT) {
        out.push_str(avant);
        let Some((marque, apres)) = suite.split_once(FIN) else {
            reste = suite;
            break;
        };
        if let Some(("entity", v)) = marque.split_once(SEPARE)
            && let Ok(v) = serde_json::from_str::<Vec<Value>>(v)
        {
            out.push_str(v.get(1).and_then(Value::as_str).unwrap_or_default());
        }
        reste = apres;
    }
    out.push_str(reste);
    out.trim().to_string()
}
