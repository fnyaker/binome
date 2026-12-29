//! Les conversations d'une archive exportée de ChatGPT ou de Claude
//! (docs/historique.md). Le fichier vient d'ailleurs et peut peser des
//! centaines de mégaoctets : il se lit une conversation à la fois, chacune
//! bornée, et ce qui n'est pas compris est compté, jamais deviné.

mod chatgpt;
mod claude;

use std::cell::Cell;
use std::fmt;
use std::io::{self, BufRead, Read};
use std::rc::Rc;

use binome_langue::tr;
use serde::de::{SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

/// Une conversation, telle qu'écrite dans l'archive, en octets.
const MAX_CONVERSATION: u64 = 256 << 20;
/// Le texte d'un message ou d'une pièce, en caractères.
const MAX_TEXTE: usize = 200_000;
/// Un titre, un nom de fichier, un identifiant, en caractères.
const MAX_NOM: usize = 200;
/// Les messages d'une conversation : au-delà, les plus anciens tombent.
const MAX_MESSAGES: usize = 20_000;
/// Les pièces d'un message.
const MAX_PIECES: usize = 100;

/// D'où vient une conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    ChatGpt,
    Claude,
}

impl Service {
    pub const TOUS: [Service; 2] = [Service::ChatGpt, Service::Claude];

    /// Son code, dans l'API et dans la base.
    pub fn code(self) -> &'static str {
        match self {
            Service::ChatGpt => "chatgpt",
            Service::Claude => "claude",
        }
    }

    pub fn nom(self) -> &'static str {
        match self {
            Service::ChatGpt => "ChatGPT",
            Service::Claude => "Claude",
        }
    }

    pub fn lire(code: &str) -> Option<Service> {
        Service::TOUS.into_iter().find(|s| s.code() == code)
    }
}

/// Ce qui accompagne un message : une image ou un fichier (seul son nom est
/// dans l'archive), un texte collé, un document écrit par l'assistant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// Vide : une image sans nom.
    pub nom: String,
    pub texte: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Écrit par l'humain ; sinon, par l'assistant.
    pub humain: bool,
    /// RFC 3339, en temps universel.
    pub quand: Option<String>,
    pub texte: String,
    pub pieces: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub service: Service,
    /// Son identifiant chez ce service : une archive plus récente la remplace.
    pub origine: String,
    pub titre: String,
    pub cree: String,
    pub modifie: String,
    /// La dernière version affichée : les réponses refaites n'y sont pas.
    pub messages: Vec<Message>,
}

/// Ce qu'une entrée de l'archive a donné.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lue {
    Conversation(Conversation),
    /// Aucun message à lire.
    Vide,
    /// Ce n'est pas une conversation que Binome connaît.
    Illisible,
}

/// Lit un `conversations.json` et donne chaque conversation à `recevoir`, qui
/// arrête tout en rendant une erreur.
pub fn lire(
    source: impl Read,
    recevoir: &mut dyn FnMut(Lue) -> Result<(), String>,
) -> Result<(), String> {
    lire_borne(source, MAX_CONVERSATION, recevoir)
}

fn lire_borne(
    source: impl Read,
    max: u64,
    recevoir: &mut dyn FnMut(Lue) -> Result<(), String>,
) -> Result<(), String> {
    let mut source = io::BufReader::with_capacity(1 << 16, source);
    let premier = premier_octet(&mut source).map_err(|e| illisible(&e))?;
    let reste = Rc::new(Cell::new(max));
    let source = Borne {
        source,
        reste: Rc::clone(&reste),
    };
    let mut json = serde_json::Deserializer::from_reader(source);
    match premier {
        Some(b'[') => {
            let mut arret = None;
            let fini = json.deserialize_seq(Suite {
                recevoir,
                reste,
                max,
                arret: &mut arret,
            });
            match (arret, fini) {
                (Some(raison), _) => Err(raison),
                (None, fini) => fini.and_then(|()| json.end()).map_err(|e| illisible(&e)),
            }
        }
        // Une seule conversation, dans son propre fichier.
        Some(b'{') => {
            let brut = Box::<RawValue>::deserialize(&mut json).map_err(|e| illisible(&e))?;
            recevoir(comprendre(brut.get()))
        }
        _ => Err(illisible(&tr!("il ne contient pas de conversations"))),
    }
}

fn illisible(e: &dyn fmt::Display) -> String {
    tr!("Ce fichier est abîmé, ou ne vient pas de ChatGPT ni de Claude ({e}).")
}

/// Passe la marque UTF-8 et les blancs, et regarde ce qui suit.
fn premier_octet(source: &mut impl BufRead) -> io::Result<Option<u8>> {
    if source.fill_buf()?.starts_with(b"\xef\xbb\xbf") {
        source.consume(3);
    }
    loop {
        let lus = source.fill_buf()?;
        if lus.is_empty() {
            return Ok(None);
        }
        let blancs = lus.iter().take_while(|o| o.is_ascii_whitespace()).count();
        let suivant = lus.get(blancs).copied();
        source.consume(blancs);
        if suivant.is_some() {
            return Ok(suivant);
        }
    }
}

/// Une lecture qui s'arrête quand une conversation dépasse ce qui est permis :
/// sans elle, un fichier piégé remplirait la mémoire.
struct Borne<R> {
    source: R,
    reste: Rc<Cell<u64>>,
}

impl<R: Read> Read for Borne<R> {
    fn read(&mut self, vers: &mut [u8]) -> io::Result<usize> {
        let lus = self.source.read(vers)?;
        let reste = self.reste.get().checked_sub(lus as u64);
        self.reste
            .set(reste.ok_or_else(|| io::Error::other(tr!("une conversation démesurée")))?);
        Ok(lus)
    }
}

/// Les conversations d'un tableau, l'une après l'autre.
struct Suite<'a> {
    recevoir: &'a mut dyn FnMut(Lue) -> Result<(), String>,
    reste: Rc<Cell<u64>>,
    max: u64,
    arret: &'a mut Option<String>,
}

impl<'de> Visitor<'de> for Suite<'_> {
    type Value = ();

    #[mutants::skip] // jamais dit : seul un `[` mène ici
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        // pas-un-texte : jamais dit
        f.write_str("une liste de conversations")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut suite: A) -> Result<(), A::Error> {
        // Pas encore comprise : une seule mal écrite ne perd pas les autres.
        while let Some(brut) = suite.next_element::<Box<RawValue>>()? {
            if let Err(raison) = (self.recevoir)(comprendre(brut.get())) {
                *self.arret = Some(raison);
                return Err(serde::de::Error::custom(tr!("arrêté")));
            }
            self.reste.set(self.max);
        }
        Ok(())
    }
}

/// Les deux services, réunis : chacun se reconnaît à ses messages.
#[derive(Deserialize)]
struct Entree {
    #[serde(default, deserialize_with = "nul")]
    id: String,
    #[serde(default, deserialize_with = "nul")]
    conversation_id: String,
    #[serde(default, deserialize_with = "nul")]
    uuid: String,
    #[serde(default, deserialize_with = "nul")]
    title: String,
    #[serde(default, deserialize_with = "nul")]
    name: String,
    #[serde(default)]
    create_time: serde_json::Value,
    #[serde(default)]
    update_time: serde_json::Value,
    #[serde(default)]
    created_at: serde_json::Value,
    #[serde(default)]
    updated_at: serde_json::Value,
    current_node: Option<String>,
    mapping: Option<chatgpt::Arbre>,
    chat_messages: Option<Vec<claude::Message>>,
}

/// `null` vaut la valeur par défaut.
fn nul<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

fn comprendre(brut: &str) -> Lue {
    let lue = serde_json::from_str::<Entree>(brut)
        // Un émoji coupé en deux par l'export : le reste se lit.
        .or_else(|_| serde_json::from_str(&sans_moities(brut)));
    let Ok(e) = lue else {
        return Lue::Illisible;
    };
    let (service, origine, titre, dates, mut messages) = match (e.mapping, e.chat_messages) {
        (Some(arbre), _) => (
            Service::ChatGpt,
            [e.conversation_id, e.id],
            e.title,
            [e.create_time, e.update_time],
            chatgpt::messages(arbre, e.current_node),
        ),
        (None, Some(liste)) => (
            Service::Claude,
            [e.uuid, e.id],
            e.name,
            [e.created_at, e.updated_at],
            claude::messages(liste),
        ),
        (None, None) => return Lue::Illisible,
    };
    let Some(origine) = origine.iter().map(|o| nom(o)).find(|o| !o.is_empty()) else {
        return Lue::Illisible;
    };
    messages.retain(|m| !m.texte.is_empty() || !m.pieces.is_empty());
    if messages.is_empty() {
        return Lue::Vide;
    }
    messages.drain(..messages.len().saturating_sub(MAX_MESSAGES));
    let [cree, modifie] = dates.map(|d| date(&d));
    let dates = || messages.iter().filter_map(|m| m.quand.clone());
    let cree = cree.or_else(|| dates().min()).unwrap_or_default();
    let modifie = modifie
        .or_else(|| dates().max())
        .unwrap_or_else(|| cree.clone());
    Lue::Conversation(Conversation {
        service,
        origine,
        titre: nom(&titre),
        cree,
        modifie,
        messages,
    })
}

/// Le début de `t`, coupé entre deux mots s'il dépasse `max` caractères : la
/// moitié d'un secret du coffre ne se reconnaîtrait plus, et se montrerait.
fn couper(t: &str, max: usize) -> Option<&str> {
    let (fin, suivant) = t.char_indices().nth(max)?;
    let debut = &t[..fin];
    if suivant.is_whitespace() {
        return Some(debut);
    }
    let mot = debut.rfind(char::is_whitespace).unwrap_or(fin);
    Some(debut[..mot].trim_end())
}

/// Un nom sur une ligne, court.
fn nom(brut: &str) -> String {
    let net = brut.replace(char::is_control, " ");
    let net = net.trim();
    couper(net, MAX_NOM).unwrap_or(net).to_string()
}

/// Un texte, sans blancs autour, coupé s'il est démesuré.
fn texte(brut: &str) -> String {
    let net = brut.trim();
    match couper(net, MAX_TEXTE) {
        Some(debut) => format!("{debut} […]"),
        None => net.to_string(),
    }
}

/// Des morceaux de texte, un par paragraphe.
fn joindre<'a>(morceaux: impl Iterator<Item = &'a str>) -> String {
    let pleins: Vec<&str> = morceaux.filter(|m| !m.trim().is_empty()).collect();
    texte(&pleins.join("\n\n"))
}

fn piece(brut: &str, contenu: Option<&str>) -> Piece {
    let contenu = contenu.map(texte).filter(|t| !t.is_empty());
    Piece {
        nom: nom(brut),
        texte: contenu,
    }
}

/// Une date, en secondes depuis 1970 (ChatGPT) ou en RFC 3339 (Claude) ; la
/// même écriture pour toutes, qui se compare comme un texte.
fn date(v: &serde_json::Value) -> Option<String> {
    let quand = match v {
        serde_json::Value::String(t) => OffsetDateTime::parse(t, &Rfc3339).ok()?,
        v => OffsetDateTime::from_unix_timestamp(v.as_f64()? as i64).ok()?,
    };
    let quand = quand.to_offset(UtcOffset::UTC).replace_nanosecond(0).ok()?;
    quand.format(&Rfc3339).ok()
}

/// Remplace les moitiés d'émoji seules (`\ud83d` sans sa suite) : le JSON les
/// permet, un texte non.
fn sans_moities(brut: &str) -> String {
    let code = |i: usize| -> Option<u32> {
        let quatre = brut.get(i..i + 6)?.strip_prefix("\\u")?;
        u32::from_str_radix(quatre, 16).ok()
    };
    let (haute, basse) = (0xd800..0xdc00, 0xdc00..0xe000);
    let mut out = String::with_capacity(brut.len());
    // Ce qui est déjà recopié.
    let mut fait = 0;
    for (i, _) in brut.match_indices('\\') {
        // La fin d'une suite déjà lue.
        if i < fait {
            continue;
        }
        out.push_str(&brut[fait..i]);
        let seule = code(i).filter(|c| haute.contains(c) || basse.contains(c));
        let paire = seule.is_some_and(|c| haute.contains(&c))
            && code(i + 6).is_some_and(|c| basse.contains(&c));
        let (pris, donne) = match (seule, paire) {
            (Some(_), true) => (12, &brut[i..i + 12]),
            (Some(_), false) => (6, "\\ufffd"),
            // Une autre suite d'échappement ; `\\u` compris.
            (None, _) => {
                let suivant = brut[i + 1..].chars().next().map_or(0, char::len_utf8);
                (1 + suivant, &brut[i..i + 1 + suivant])
            }
        };
        out.push_str(donne);
        fait = i + pris;
    }
    out.push_str(&brut[fait..]);
    out
}

#[cfg(test)]
mod tests;
