//! Ce qui s'indexe, avec sa portée : ce que contient le document du projet
//! (cartes, documents, mémoire), le fil et ses canaux, et ce qui ne s'indexe
//! jamais. Rien ici ne touche au disque ni à l'index.

use binome_connaissances::decoupe::{self, Passage};
use binome_connaissances::index::Source;
use binome_core::cartes::{self, Carte};
use binome_core::fichiers::{Chemin, Motif, Racine};
use binome_core::historique::{Message, Service};
use binome_core::loro::LoroDoc;
use binome_core::protocol::{ChatMessage, MessageStatus};
use binome_core::schema::kind;
use binome_core::{ActorKind, croquis, memoire, ops};
use binome_langue::tr;
use binome_store::coffre::Masque;
use binome_store::historique::Fiche;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::fichiers::{CONVERSATIONS_EN_TROP, PLEIN};
use crate::chat::MAIN_CHANNEL;
use crate::code::disque;

pub(super) const FICHIER: &str = "fichier";
pub(super) const CARTE: &str = "carte";
pub(super) const DOCUMENT: &str = "document";
pub(super) const MESSAGE: &str = "message";
pub(super) const MEMOIRE: &str = "memoire";
/// Une conversation importée (docs/historique.md).
pub(super) const CONVERSATION: &str = "conversation";
pub(super) const GENRES: [&str; 6] = [FICHIER, CARTE, DOCUMENT, MESSAGE, MEMOIRE, CONVERSATION];

/// Ce que tout le projet lit.
pub(super) const PROJET: &str = "projet";

/// Au plus autant de texte pour une carte, en caractères : l'état d'un dessin
/// n'a pas à remplir l'index.
const MAX_CARTE: usize = 60_000;
/// Assez d'octets pour ces caractères, quels qu'ils soient.
const OCTETS_CARTE: usize = MAX_CARTE * 4;
/// Un mot plus long n'en est pas un (une image en base64).
const MAX_MOT: usize = 200;
/// Un titre, en caractères.
const MAX_TITRE: usize = 100;

pub(super) fn portee_racine(r: &Racine) -> String {
    match r {
        Racine::Travail => PROJET.into(),
        Racine::Dossier(nom) => format!("dossier:{nom}"),
    }
}

pub(super) fn portee_canal(canal: &str) -> String {
    if canal == MAIN_CHANNEL {
        PROJET.into()
    } else {
        format!("canal:{canal}")
    }
}

/// Les conversations d'un service : l'humain les lit, ses agents s'il le permet.
pub(super) fn portee_service(s: Service) -> String {
    format!("historique:{}", s.code())
}

pub(super) fn cle(genre: &str, id: &str) -> String {
    format!("{genre}:{id}")
}

/// Ce que le serveur retrouve avec un passage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Donnees {
    /// D'un fichier : sa taille et sa date de changement, pour ne relire que
    /// ce qui a changé, et pourquoi il n'a pas de passage.
    pub(super) taille: u64,
    pub(super) date: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) ecarte: Option<String>,
    /// La carte, le document, le message ou la note.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) cible: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) canevas: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) auteur: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) quand: Option<String>,
    /// D'une conversation importée : l'empreinte de ce qui en est indexé.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) empreinte: Option<String>,
}

impl Donnees {
    /// D'un fichier tel qu'il était en le lisant ; `ecarte` : pourquoi il ne
    /// donne rien.
    pub(super) fn du_fichier(f: &disque::Fiche, ecarte: Option<&str>) -> Donnees {
        Donnees {
            taille: f.taille,
            date: f.date,
            ecarte: ecarte.map(String::from),
            ..Default::default()
        }
    }
    /// Le fichier n'a pas changé depuis ; mais s'il n'attendait que de la
    /// place, et qu'il y en a, il est à relire.
    pub(super) fn a_jour(&self, f: &disque::Fiche, place: bool) -> bool {
        let attendait = self.ecarte.as_deref() == Some(PLEIN);
        (self.taille, self.date) == (f.taille, f.date) && !(attendait && place)
    }
    pub(super) fn lire(texte: &str) -> Donnees {
        serde_json::from_str(texte).unwrap_or_default()
    }
    pub(super) fn texte(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Un texte du projet, avant son masquage et sa découpe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Brut {
    pub(super) genre: &'static str,
    pub(super) cle: String,
    pub(super) portee: String,
    pub(super) titre: String,
    pub(super) texte: String,
    pub(super) donnees: Donnees,
}

impl Brut {
    /// Prêt pour l'index : secrets masqués, puis découpé. Un titre seul est un
    /// passage aussi.
    pub(super) fn source(&self, masque: &Masque) -> Source {
        let texte = masque.mask(&self.texte);
        let titre = masque.mask(&self.titre);
        let mut passages = if self.genre == DOCUMENT {
            let mut p = decoupe::fichier("d.md", &texte);
            p.iter_mut().for_each(|p| p.lignes = None);
            p
        } else {
            decoupe::simple(&texte)
        };
        if passages.is_empty() && !titre.trim().is_empty() {
            passages.push(Passage {
                titre: String::new(),
                texte: titre.clone(),
                lignes: None,
                page: None,
            });
        }
        Source {
            cle: self.cle.clone(),
            genre: self.genre.into(),
            portee: self.portee.clone(),
            titre,
            donnees: self.donnees.texte(),
            passages,
        }
    }
}

/// La première ligne écrite d'un texte, courte.
fn premiere_ligne(texte: &str) -> String {
    let ligne = texte.lines().map(str::trim).find(|l| !l.is_empty());
    ligne
        .unwrap_or_default()
        .trim_start_matches(['#', ' '])
        .chars()
        .take(MAX_TITRE)
        .collect()
}

/// Ce que montre un HTML, sans ses balises, ses scripts ni ses styles.
fn texte_du_html(html: &str) -> String {
    static BALISES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?is)<script\b.*?</script\s*>|<style\b.*?</style\s*>|<!--.*?-->|<[^>]*>",
        )
        .expect("une expression écrite ici")
    });
    let mut out = BALISES.replace_all(html, " ").into_owned();
    for (entite, vrai) in [
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ] {
        out = out.replace(entite, vrai);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Les textes et les nombres d'une valeur JSON, un par ligne, sous leur clé.
fn aplatir(nom: &str, v: &Value, out: &mut String) {
    if !(..OCTETS_CARTE).contains(&out.len()) {
        return;
    }
    let mut ligne = |valeur: &str| {
        let lisible = valeur
            .split_whitespace()
            .filter(|m| m.chars().count() <= MAX_MOT)
            .collect::<Vec<_>>()
            .join(" ");
        if !lisible.is_empty() {
            let deux_points = if nom.is_empty() { "" } else { " : " };
            *out += &format!("{nom}{deux_points}{lisible}\n");
        }
    };
    match v {
        Value::String(s) => ligne(s),
        Value::Number(n) => ligne(&n.to_string()),
        Value::Array(l) => l.iter().for_each(|v| aplatir(nom, v, out)),
        Value::Object(o) => o.iter().for_each(|(k, v)| aplatir(k, v, out)),
        Value::Bool(_) | Value::Null => {}
    }
}

/// Le début des clés d'annotation, dans l'état d'une carte Fichier.
const ANNOTATION: &str = "annotation:";

/// Une annotation a la portée du fichier qu'elle commente, pas celle de sa
/// carte : elle en cite des extraits.
fn annotation(c: &Carte, id: &str, v: &Value) -> Option<Brut> {
    let chemin = Chemin::lire(v["chemin"].as_str()?).ok()?;
    let lire = |cle: &str| v[cle].as_str().unwrap_or_default();
    let mut texte = format!("{}\n", lire("texte"));
    if !lire("extrait").is_empty() {
        texte += &tr!("Extrait : {}\n", lire("extrait"));
    }
    for r in v["reponses"].as_array().into_iter().flatten() {
        let dit = |cle: &str| r[cle].as_str().unwrap_or_default();
        texte += &format!("{} : {}\n", dit("auteur"), dit("texte"));
    }
    Some(Brut {
        genre: CARTE,
        cle: annotations_de(&c.element.id) + id,
        portee: portee_racine(&chemin.racine),
        titre: tr!("Annotation sur {}", chemin.texte()),
        texte,
        donnees: Donnees {
            cible: Some(c.element.id.clone()),
            canevas: Some(c.element.canvas.clone()),
            auteur: v["auteur"].as_str().map(String::from),
            quand: v["quand"].as_str().map(String::from),
            ..Default::default()
        },
    })
}

/// Le début des clés des annotations d'une carte.
pub(super) fn annotations_de(carte: &str) -> String {
    format!("{ANNOTATION}{carte}/")
}

/// La carte, puis ses annotations : l'index les range dans cet ordre, et qui
/// trouve une annotation peut déjà lire sa carte.
fn carte(c: &Carte, out: &mut Vec<Brut>) {
    let mut annotations = Vec::new();
    let mut texte = String::new();
    let mut commun = serde_json::Map::new();
    for (k, v) in &c.etat {
        match k.strip_prefix(ANNOTATION) {
            Some(id) => annotations.extend(annotation(c, id, v)),
            None => {
                commun.insert(k.clone(), v.clone());
            }
        }
    }
    let visible = texte_du_html(&c.code.html);
    if !visible.is_empty() {
        texte = visible + "\n";
    }
    if c.manifeste.croquis {
        // D'un croquis, les mots ; pas les points.
        texte += &croquis::textes(&croquis::lire(&commun));
    } else {
        aplatir("", &Value::Object(commun), &mut texte);
    }
    if let Some((fin, _)) = texte.char_indices().nth(MAX_CARTE) {
        texte.truncate(fin);
    }
    out.push(Brut {
        genre: CARTE,
        cle: cle(CARTE, &c.element.id),
        portee: PROJET.into(),
        titre: premiere_ligne(&c.element.text),
        texte,
        donnees: Donnees {
            cible: Some(c.element.id.clone()),
            canevas: Some(c.element.canvas.clone()),
            ..Default::default()
        },
    });
    out.append(&mut annotations);
}

/// Tout ce que contient le document du projet.
pub(super) fn du_document(doc: &LoroDoc) -> Vec<Brut> {
    let mut out = Vec::new();
    let canevas = ops::canvases(doc);
    for (id, _, _) in &canevas {
        for e in ops::elements_of(doc, id) {
            if let Ok(c) = cartes::lire(doc, &e) {
                carte(&c, &mut out);
            } else if let Ok(e) = ops::element_info(doc, &e) {
                let titre = premiere_ligne(&e.text);
                out.push(Brut {
                    genre: CARTE,
                    cle: cle(CARTE, &e.id),
                    portee: PROJET.into(),
                    titre: match e.kind.as_str() {
                        kind::PORTAL if !titre.is_empty() => tr!("Sous-canevas {titre}"),
                        kind::CADRE if !titre.is_empty() => tr!("Cadre {titre}"),
                        _ => titre,
                    },
                    texte: e.text,
                    donnees: Donnees {
                        cible: Some(e.id),
                        canevas: Some(e.canvas),
                        ..Default::default()
                    },
                });
            }
        }
    }
    for id in ops::documents(doc) {
        if let Some((titre, texte)) = ops::document(doc, &id) {
            out.push(Brut {
                genre: DOCUMENT,
                cle: cle(DOCUMENT, &id),
                portee: PROJET.into(),
                titre,
                texte,
                donnees: Donnees {
                    cible: Some(id),
                    ..Default::default()
                },
            });
        }
    }
    for s in memoire::souvenirs(doc) {
        out.push(Brut {
            genre: MEMOIRE,
            cle: cle(MEMOIRE, &s.id),
            portee: PROJET.into(),
            titre: s.titre,
            texte: s.texte,
            donnees: Donnees {
                cible: Some(s.id),
                auteur: Some(s.auteur),
                quand: Some(s.quand),
                ..Default::default()
            },
        });
    }
    // Un élément vide n'a rien à dire.
    out.retain(|b| !b.titre.trim().is_empty() || !b.texte.trim().is_empty());
    out
}

/// Un message fini, de l'humain ou d'un agent.
pub(super) fn du_message(m: &ChatMessage) -> Option<Brut> {
    let fini = m.status != MessageStatus::Streaming;
    if !fini || m.author_kind == ActorKind::System || m.text.trim().is_empty() {
        return None;
    }
    Some(Brut {
        genre: MESSAGE,
        cle: cle(MESSAGE, &m.id),
        portee: portee_canal(&m.channel),
        titre: tr!("Message de {}", m.author_name),
        texte: m.text.clone(),
        donnees: Donnees {
            cible: Some(m.id.clone()),
            auteur: Some(m.author_name.clone()),
            quand: Some(m.at.clone()),
            ..Default::default()
        },
    })
}

/// Une conversation importée ; un passage dit de quel message il vient.
/// `messages` : `None`, il n'y a pas la place de l'indexer.
pub(super) fn de_la_conversation(
    f: &Fiche,
    messages: Option<&[Message]>,
    masque: &Masque,
) -> Source {
    let mut passages = Vec::new();
    for (rang, m) in (1..).zip(messages.unwrap_or_default()) {
        let mut ajouter =
            |titre: &str, texte: &str| {
                passages.extend(decoupe::simple(&masque.mask(texte)).into_iter().map(|p| {
                    Passage {
                        titre: titre.into(),
                        page: Some(rang),
                        ..p
                    }
                }));
            };
        ajouter(
            if m.humain {
                tr!("Question")
            } else {
                tr!("Réponse")
            },
            &m.texte,
        );
        for p in &m.pieces {
            match &p.texte {
                Some(t) => ajouter(&masque.mask(&p.nom), t),
                None => ajouter(tr!("Fichier joint"), &p.nom),
            }
        }
    }
    let donnees = Donnees {
        cible: Some(f.id.to_string()),
        auteur: Some(f.service.nom().into()),
        quand: Some(f.modifie.clone()),
        empreinte: Some(f.empreinte.clone()),
        ecarte: messages.is_none().then(|| CONVERSATIONS_EN_TROP.into()),
        ..Default::default()
    };
    Source {
        cle: cle(CONVERSATION, &f.id.to_string()),
        genre: CONVERSATION.into(),
        portee: portee_service(f.service),
        titre: masque.mask(&f.titre),
        donnees: donnees.texte(),
        passages,
    }
}

/// Un fichier qui garde des secrets, d'après son nom : jamais lu.
pub(super) fn est_secret(relatif: &str) -> bool {
    let nom = relatif.rsplit('/').next().unwrap_or(relatif).to_lowercase();
    [".env", "id_", "credentials"]
        .iter()
        .any(|d| nom.starts_with(d))
        || nom == ".netrc"
        || [".pem", ".key"].iter().any(|f| nom.ends_with(f))
}

/// Un motif écarte ce fichier, ou un de ses dossiers.
pub(super) fn est_ecarte(motifs: &[Motif], racine: &Racine, relatif: &str) -> bool {
    if motifs.is_empty() {
        return false;
    }
    let fins = relatif.match_indices('/').map(|(i, _)| i);
    fins.chain([relatif.len()]).any(|fin| {
        let chemin = Chemin {
            racine: racine.clone(),
            relatif: relatif[..fin].to_string(),
        };
        motifs.iter().any(|m| m.correspond(&chemin))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::cartes::{Code, Manifest};
    use binome_core::schema::ROOT_CANVAS;
    use serde_json::json;

    fn projet() -> LoroDoc {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        doc
    }

    fn trouve<'a>(bruts: &'a [Brut], cle: &str) -> &'a Brut {
        bruts.iter().find(|b| b.cle == cle).unwrap()
    }

    #[test]
    fn the_document_gives_its_cards_documents_and_memory() {
        let doc = projet();
        let note = ops::create_note(&doc, ROOT_CANVAS, 0.0, 0.0, "# Budget\n1000 euros").unwrap();
        ops::create_note(&doc, ROOT_CANVAS, 0.0, 0.0, " ").unwrap();
        for sorte in [kind::PORTAL, kind::CADRE] {
            ops::create_element(&doc, ROOT_CANVAS, sorte, 0.0, 0.0, 1.0, 1.0, "").unwrap();
        }
        let (sous, portail) = ops::create_subcanvas(&doc, ROOT_CANVAS, "Moteur", 0.0, 0.0).unwrap();
        let cadre = binome_core::cadres::creer(&doc, ROOT_CANVAS, "Idées", &[]).unwrap();
        let dessous = ops::create_note(&doc, &sous, 0.0, 0.0, "dessous").unwrap();
        let s = ops::create_section(&doc, "S", 0.0).unwrap();
        let d = ops::create_document(&doc, &s, "Plan", "# Un\ntexte").unwrap();
        let sans_texte = ops::create_document(&doc, &s, "À écrire", "").unwrap();
        let sans_titre = ops::create_document(&doc, &s, "", "une idée").unwrap();
        ops::create_document(&doc, &s, "", "").unwrap();
        let n = memoire::Note {
            id: None,
            titre: "Port",
            texte: "8080",
            epingle: None,
            auteur: "Alice",
            quand: "q",
        };
        let m = memoire::retenir(&doc, &n, false).unwrap().id;
        let bruts = du_document(&doc);
        assert_eq!(bruts.len(), 8, "ce qui est vide n'y est pas");
        trouve(&bruts, &cle(DOCUMENT, &sans_texte));
        trouve(&bruts, &cle(DOCUMENT, &sans_titre));
        assert!(bruts.iter().all(|b| b.portee == PROJET));
        let b = trouve(&bruts, &cle(CARTE, &note));
        assert_eq!((b.genre, b.titre.as_str()), (CARTE, "Budget"));
        assert_eq!(b.donnees.canevas.as_deref(), Some(ROOT_CANVAS));
        assert_eq!(b.donnees.cible.as_deref(), Some(note.as_str()));
        assert_eq!(trouve(&bruts, &cle(CARTE, &cadre)).titre, "Cadre Idées");
        assert_eq!(b.source(&Masque::default()).passages.len(), 1);
        assert_eq!(
            trouve(&bruts, &cle(CARTE, &portail)).titre,
            "Sous-canevas Moteur"
        );
        let b = trouve(&bruts, &cle(CARTE, &dessous));
        assert_eq!(b.donnees.canevas.as_deref(), Some(sous.as_str()));
        let b = trouve(&bruts, &cle(DOCUMENT, &d));
        assert_eq!(b.titre, "Plan");
        assert_eq!(b.donnees.cible.as_deref(), Some(d.as_str()));
        let source = b.source(&Masque::default());
        assert_eq!(source.passages[0].titre, "Un");
        assert_eq!(source.passages[0].lignes, None);
        let b = trouve(&bruts, &cle(MEMOIRE, &m));
        assert_eq!(b.donnees.cible.as_deref(), Some(m.as_str()));
        assert_eq!(b.donnees.auteur.as_deref(), Some("Alice"));
        assert_eq!(b.donnees.quand.as_deref(), Some("q"));
        assert_eq!((b.titre.as_str(), b.texte.as_str()), ("Port", "8080"));
    }

    #[test]
    fn an_annotation_follows_the_access_of_its_file() {
        let doc = projet();
        let code = Code {
            html: "<style>p{}</style><p>Titre&nbsp;visible</p><script>caché()</script>".into(),
            ..Default::default()
        };
        let place = (0.0, 0.0, 1.0, 1.0);
        let m = Manifest::default();
        let id = cartes::creer(&doc, ROOT_CANVAS, place, "Lecteur", &code, &m, None).unwrap();
        let note = |chemin: &str| {
            json!({ "chemin": chemin, "auteur": "Alice", "quand": "q", "texte": "à revoir",
                "extrait": "passage", "reponses": [{ "auteur": "Claude", "quand": "q", "texte": "fait" }] })
        };
        for (cle, v) in [
            ("annotation:1", note("/dossiers/Prive/a.md")),
            ("annotation:2", note("b.md")),
            ("annotation:3", json!({ "chemin": "../x" })),
            (
                "colonnes",
                json!([{ "nom": "À faire", "n": 3 }, true, "x".repeat(201)]),
            ),
        ] {
            cartes::ecrire_etat(&doc, &id, cle, Some(&v)).unwrap();
        }
        let bruts = du_document(&doc);
        // La carte d'abord : qui trouve une annotation peut déjà lire sa carte.
        assert_eq!(bruts[0].cle, cle(CARTE, &id));
        assert_eq!(bruts.len(), 3);
        let a = trouve(&bruts, &format!("annotation:{id}/1"));
        assert_eq!(a.portee, "dossier:Prive");
        assert_eq!(a.titre, "Annotation sur /dossiers/Prive/a.md");
        assert_eq!(a.texte, "à revoir\nExtrait : passage\nClaude : fait\n");
        assert_eq!(a.donnees.cible.as_deref(), Some(id.as_str()));
        assert_eq!(a.donnees.canevas.as_deref(), Some(ROOT_CANVAS));
        assert_eq!(a.donnees.auteur.as_deref(), Some("Alice"));
        assert_eq!(a.donnees.quand.as_deref(), Some("q"));
        assert_eq!(trouve(&bruts, &format!("annotation:{id}/2")).portee, PROJET);
        let c = trouve(&bruts, &cle(CARTE, &id));
        assert_eq!(c.donnees.cible.as_deref(), Some(id.as_str()));
        assert_eq!(c.donnees.canevas.as_deref(), Some(ROOT_CANVAS));
        assert!(!c.texte.contains("à revoir"), "{}", c.texte);
        assert!(c.texte.starts_with("Titre visible\n"), "{}", c.texte);
        assert!(c.texte.contains("nom : À faire\n") && c.texte.contains("n : 3\n"));
        assert!(!c.texte.contains("xxx") && !c.texte.contains("caché"));
    }

    #[test]
    fn only_the_words_of_a_sketch_are_indexed() {
        let doc = projet();
        let m = Manifest::lire(&json!({ "croquis": true })).unwrap();
        let ou = (0.0, 0.0, 1.0, 1.0);
        let id = cartes::creer(&doc, ROOT_CANVAS, ou, "Plan", &Code::default(), &m, None).unwrap();
        for (nom, v) in [
            (
                "trait:a",
                json!({ "forme": "texte", "x": 1, "y": 1, "texte": "Quai nord" }),
            ),
            (
                "trait:b",
                json!({ "forme": "stylo", "points": "1,1 2,2", "auteur": "moi" }),
            ),
        ] {
            cartes::ecrire_etat(&doc, &id, nom, Some(&v)).unwrap();
        }
        let bruts = du_document(&doc);
        assert_eq!(trouve(&bruts, &cle(CARTE, &id)).texte, "Quai nord");
    }

    #[test]
    fn a_huge_card_is_cut() {
        let mut texte = String::new();
        for _ in 0..10 {
            aplatir("k", &json!("é ".repeat(MAX_CARTE)), &mut texte);
        }
        assert!(texte.len() < MAX_CARTE * 8, "{}", texte.len());
    }

    #[test]
    fn a_card_is_read_up_to_its_limit_whatever_its_letters() {
        // 59 000 caractères, qui font presque le double d'octets.
        let mut lignes = vec![json!("é ".repeat(48) + "éé"); 590];
        lignes.push(json!("dernière"));
        let mut texte = String::new();
        aplatir("", &json!(lignes), &mut texte);
        assert!(texte.chars().count() < MAX_CARTE);
        assert!(texte.ends_with("dernière\n"));
    }

    #[test]
    fn a_file_is_read_again_when_it_changed_or_waited_for_room() {
        let f = |taille, date| disque::Fiche { taille, date };
        let lu = Donnees::du_fichier(&f(3, 7), None);
        assert_eq!(Donnees::lire(&lu.texte()), lu, "l'index s'en souvient");
        assert!(lu.a_jour(&f(3, 7), true));
        assert!(!lu.a_jour(&f(4, 7), true) && !lu.a_jour(&f(3, 8), true));
        let vide = Donnees::du_fichier(&f(3, 7), Some("fichiers sans texte"));
        assert_eq!(vide.ecarte.as_deref(), Some("fichiers sans texte"));
        assert!(vide.a_jour(&f(3, 7), true));
        let plein = Donnees::du_fichier(&f(3, 7), Some(PLEIN));
        assert!(plein.a_jour(&f(3, 7), false) && !plein.a_jour(&f(3, 7), true));
        assert!(!plein.a_jour(&f(3, 8), false));
    }

    #[test]
    fn an_imported_conversation_tells_which_message_speaks() {
        let f = Fiche {
            id: 7,
            service: Service::ChatGpt,
            titre: "clé-secrète-123".into(),
            cree: "a".into(),
            modifie: "b".into(),
            messages: 2,
            empreinte: "e".into(),
        };
        let m = |humain, texte: &str, pieces: &[(&str, Option<&str>)]| Message {
            humain,
            quand: None,
            texte: texte.into(),
            pieces: pieces
                .iter()
                .map(|(nom, t)| binome_core::historique::Piece {
                    nom: nom.to_string(),
                    texte: t.map(String::from),
                })
                .collect(),
        };
        let messages = [
            m(
                true,
                "Voici clé-secrète-123",
                &[("plan.png", None), ("", None)],
            ),
            m(false, "Merci", &[("note", Some("# Un\ntexte"))]),
        ];
        let masque = Masque::new(vec![("CLE".into(), "clé-secrète-123".into())]);
        let s = de_la_conversation(&f, Some(&messages), &masque);
        assert_eq!(
            (s.cle.as_str(), s.genre.as_str()),
            ("conversation:7", CONVERSATION)
        );
        assert_eq!(
            (s.portee.as_str(), s.titre.as_str()),
            ("historique:chatgpt", "[secret CLE]")
        );
        let vus: Vec<_> = s
            .passages
            .iter()
            .map(|p| (p.page.unwrap(), p.titre.as_str(), p.texte.as_str()))
            .collect();
        let attendus = [
            (1, "Question", "Voici [secret CLE]"),
            (1, "Fichier joint", "plan.png"),
            (2, "Réponse", "Merci"),
            (2, "note", "# Un\ntexte"),
        ];
        assert_eq!(vus, attendus);
        let attendu = Donnees {
            cible: Some("7".into()),
            auteur: Some("ChatGPT".into()),
            quand: Some("b".into()),
            empreinte: Some("e".into()),
            ..Default::default()
        };
        assert_eq!(Donnees::lire(&s.donnees), attendu);
        let s = de_la_conversation(&f, None, &masque);
        assert!(s.passages.is_empty());
        assert!(Donnees::lire(&s.donnees).ecarte.is_some());
    }

    #[test]
    fn a_message_has_the_reach_of_its_channel() {
        let m = |channel: &str, kind, status| ChatMessage {
            id: "m1".into(),
            channel: channel.into(),
            author_id: "a".into(),
            author_name: "Claude".into(),
            author_kind: kind,
            text: "bonjour".into(),
            thought: "pensée".into(),
            at: "q".into(),
            status,
            activities: vec![],
            context: vec![],
            images: vec![],
            dictee: None,
            thread: None,
        };
        let done = MessageStatus::Done;
        let b = du_message(&m("fil", ActorKind::Agent, done)).unwrap();
        assert_eq!((b.portee.as_str(), b.cle.as_str()), (PROJET, "message:m1"));
        let attendu = Donnees {
            cible: Some("m1".into()),
            auteur: Some("Claude".into()),
            quand: Some("q".into()),
            ..Default::default()
        };
        assert_eq!(b.donnees, attendu);
        assert_eq!(
            (b.titre.as_str(), b.texte.as_str()),
            ("Message de Claude", "bonjour")
        );
        let b = du_message(&m("c1", ActorKind::Human, done)).unwrap();
        assert_eq!(b.portee, "canal:c1");
        assert_eq!(du_message(&m("fil", ActorKind::System, done)), None);
        let en_cours = MessageStatus::Streaming;
        assert_eq!(du_message(&m("fil", ActorKind::Agent, en_cours)), None);
        let vide = ChatMessage {
            text: " ".into(),
            ..m("fil", ActorKind::Human, done)
        };
        assert_eq!(du_message(&vide), None);
    }

    #[test]
    fn secrets_are_masked_before_the_text_is_cut() {
        let b = Brut {
            genre: MESSAGE,
            cle: "message:1".into(),
            portee: PROJET.into(),
            titre: "clé-secrète-123".into(),
            texte: "la clé est clé-secrète-123".into(),
            donnees: Donnees::default(),
        };
        let masque = Masque::new(vec![("CLE".into(), "clé-secrète-123".into())]);
        let s = b.source(&masque);
        assert_eq!(s.titre, "[secret CLE]");
        assert_eq!(s.passages[0].texte, "la clé est [secret CLE]");
        let seul = Brut {
            texte: String::new(),
            ..b
        };
        assert_eq!(seul.source(&masque).passages[0].texte, "[secret CLE]");
    }

    #[test]
    fn secret_files_are_known_by_name() {
        for nom in [
            ".env",
            "a/.env.local",
            "cle.pem",
            "a/Serveur.KEY",
            "id_rsa",
            ".netrc",
            "credentials",
            "x/Credentials.json",
        ] {
            assert!(est_secret(nom), "{nom}");
        }
        for nom in [
            "env",
            "a.env",
            "pem",
            "netrc",
            "mes_credentials",
            "key.rs",
            "grid_a",
            ".env/a",
        ] {
            assert!(!est_secret(nom), "{nom}");
        }
    }

    #[test]
    fn a_pattern_puts_a_file_or_a_folder_aside() {
        let motifs =
            |l: &[&str]| -> Vec<Motif> { l.iter().map(|m| Motif::lire(m).unwrap()).collect() };
        let t = Racine::Travail;
        assert!(!est_ecarte(&[], &t, "a"));
        let m = motifs(&["brouillons/", "**/*.lock", "/dossiers/Docs/vieux"]);
        for f in ["brouillons/a/b.md", "Cargo.lock", "a/b.lock"] {
            assert!(est_ecarte(&m, &t, f), "{f}");
        }
        for f in ["brouillons2/a", "a/brouillons/b", "vieux/a"] {
            assert!(!est_ecarte(&m, &t, f), "{f}");
        }
        let docs = Racine::Dossier("Docs".into());
        assert!(est_ecarte(&m, &docs, "vieux/a"));
        assert!(!est_ecarte(&m, &docs, "brouillons/a"));
        assert_eq!(portee_racine(&docs), "dossier:Docs");
        assert_eq!(portee_racine(&t), PROJET);
    }
}
