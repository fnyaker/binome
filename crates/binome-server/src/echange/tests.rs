//! Un projet sort et revient ; un fichier piégé ne pose rien.

use std::fs;
use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;

use binome_core::cartes::{self, Code, Manifest};
use binome_core::plugins::Retenu;
use binome_core::protocol::{ChatMessage, ImageRef, MessageStatus};
use binome_core::{ActorKind, ops};
use binome_store::{ProjectAgent, ProjectInfo, Store};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::archive::{Archive, BORNES, Ecriture};
use super::projet::{Choix, Ecarts, Ici, Importe, Source, exporter, importer};
use super::*;
use crate::plugins::depot::Etat;

const SECRET: &str = "sk-valeur-tres-secrete";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nsuite";

struct Banc {
    _d: tempfile::TempDir,
    store: Store,
}

impl Banc {
    fn new() -> Self {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        Self { _d: d, store }
    }

    /// Un projet qui a de tout.
    fn projet(&self) -> ProjectInfo {
        let mut agent = ProjectAgent::new("claude-code", Default::default());
        agent.name = "Ada".into();
        agent.role = Some("chef".into());
        agent.model = Some("opus".into());
        agent.overrides.agent_guidance = Some("Sois brève".into());
        agent.overrides.network = Some(binome_store::reseau::NetworkMode::Unlimited);
        let id = agent.id.clone();
        self.store
            .create_project_avec("Mon projet", vec![agent], |doc| {
                ops::create_note(doc, "root", 1.0, 2.0, &format!("clé : {SECRET}"))?;
                let m = Manifest {
                    reseau: vec!["https://a.fr".into()],
                    ..Default::default()
                };
                let place = (0.0, 0.0, 300.0, 200.0);
                let c =
                    cartes::creer(doc, "root", place, "Météo", &Code::default(), &m, Some(&id))?;
                cartes::ecrire_valeur(doc, &c, "reseauAccorde", Some(&json!(["https://a.fr"])))?;
                let f = Flux::lire(&json!({ "nom": "Tri", "noeuds": [
                    { "nom": "Départ", "sorte": "depart" }, { "nom": "Fin", "sorte": "resultat" }],
                    "liens": [{ "de": "Départ", "vers": "Fin" }] }))
                .unwrap();
                doc_flux::creer(doc, &f)?;
                Ok(())
            })
            .unwrap()
    }

    fn dossier(&self, info: &ProjectInfo) -> std::path::PathBuf {
        self.store.root().join(&info.id).join("espace-agents")
    }

    fn sortir(&self, info: &ProjectInfo, choix: Choix) -> (Vec<u8>, Vec<String>) {
        self.sortir_avec(info, choix, &[])
    }

    fn sortir_avec(
        &self,
        info: &ProjectInfo,
        choix: Choix,
        plugins: &[(Retenu, Option<std::path::PathBuf>)],
    ) -> (Vec<u8>, Vec<String>) {
        let masque = Masque::new(vec![("CLE".into(), SECRET.into())]);
        let mut z = Ecriture::new(Cursor::new(Vec::new()), BORNES);
        let source = Source {
            store: &self.store,
            info,
            roles: &[role()],
            masque: &masque,
            exclus: &["node_modules".to_string()],
            plugins,
            le: "2026-12-26T10:00:00Z".into(),
        };
        let ecarts = exporter(&source, &choix, &mut z).unwrap();
        (z.finir().unwrap().into_inner(), ecarts)
    }

    fn entrer(&self, octets: Vec<u8>) -> Result<Importe, String> {
        self.entrer_avec(octets, None, &|h| h == "claude-code")
    }

    /// Sur un PC qui a déjà ces rôles.
    fn entrer_chez(&self, octets: Vec<u8>, roles: &[Role]) -> Result<Importe, String> {
        let a = Archive::ouvrir(Cursor::new(octets), BORNES)?;
        let ici = Ici {
            store: &self.store,
            roles,
            harness: None,
            connus: &|_| true,
        };
        importer(&ici, a, &self.store.preparer_import().unwrap())
    }

    fn entrer_avec(
        &self,
        octets: Vec<u8>,
        harness: Option<String>,
        connus: &dyn Fn(&str) -> bool,
    ) -> Result<Importe, String> {
        let a = Archive::ouvrir(Cursor::new(octets), BORNES)?;
        let preparation = self.store.preparer_import().unwrap();
        let ici = Ici {
            store: &self.store,
            roles: &[],
            harness,
            connus,
        };
        importer(&ici, a, &preparation)
    }

    /// Un refus ne laisse rien derrière lui.
    fn refus(&self, octets: Vec<u8>) -> String {
        let avant = fs::read_dir(self.store.root()).unwrap().count();
        let e = self.entrer(octets).unwrap_err();
        assert_eq!(
            fs::read_dir(self.store.root()).unwrap().count(),
            avant,
            "{e}"
        );
        e
    }

    fn doc(&self, info: &ProjectInfo) -> Value {
        let doc = self.store.load_doc(&info.id).unwrap();
        serde_json::to_value(doc.get_deep_value()).unwrap()
    }
}

fn role() -> Role {
    serde_json::from_value(json!({ "id": "chef", "name": "Chef", "prompt": "Décide" })).unwrap()
}

const TOUT: Choix = Choix {
    fichiers: true,
    conversation: true,
    plugins: None,
};
const RIEN: Choix = Choix {
    fichiers: false,
    conversation: false,
    plugins: None,
};

fn contient(octets: &[u8], quoi: &[u8]) -> bool {
    octets.windows(quoi.len()).any(|w| w == quoi)
}

/// Le contenu décompressé, noms compris.
fn etaler(octets: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(octets)).unwrap();
    let mut out = Vec::new();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        out.extend(e.name().unwrap().as_bytes());
        std::io::copy(&mut e, &mut out).unwrap();
    }
    out
}

/// Une archive faite à la main.
fn zip(entrees: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    for (nom, octets) in entrees {
        z.start_file(*nom, SimpleFileOptions::default()).unwrap();
        z.write_all(octets).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn fiche(plus: Value) -> Vec<u8> {
    let mut f = json!({ "binome": "projet", "version": 1, "nom": "Reçu" });
    for (k, v) in plus.as_object().unwrap() {
        f[k] = v.clone();
    }
    f.to_string().into_bytes()
}

#[test]
fn a_project_leaves_and_comes_back_without_its_rights() {
    let b = Banc::new();
    let info = b.projet();
    let (octets, ecarts) = b.sortir(&info, RIEN);
    assert_eq!(
        ecarts,
        ["Un secret était écrit dans le projet : il est remplacé par son nom"]
    );
    assert!(!contient(&etaler(&octets), SECRET.as_bytes()));

    let recu = b.entrer(octets).unwrap();
    assert_ne!(recu.projet.id, info.id);
    assert_eq!(recu.projet.name, "Mon projet (importé)");
    assert_eq!((recu.elements, recu.cartes, recu.flux), (2, 1, 1));
    assert_eq!(recu.ecarts, Vec::<String>::new());
    let a = &recu.projet.agents[0];
    assert_eq!(
        (a.name.as_str(), a.harness.as_str()),
        ("Ada", "claude-code")
    );
    assert_eq!(a.model.as_deref(), Some("opus"));
    assert_eq!(a.overrides.agent_guidance.as_deref(), Some("Sois brève"));
    assert_eq!(a.overrides.network, None, "le réseau ne voyage pas");
    assert_ne!(a.id, info.agents[0].id);
    // Son rôle, que ce PC n'a pas, arrive avec lui.
    assert_eq!(recu.roles[0].name, "Chef");
    assert_eq!(a.role.as_deref(), Some(recu.roles[0].id.as_str()));

    let v = b.doc(&recu.projet);
    let elements: Vec<&Value> = v["elements"].as_object().unwrap().values().collect();
    let carte = elements.iter().find(|e| e["kind"] == "carte").unwrap();
    assert!(carte.get("reseauAccorde").is_none());
    assert_eq!(carte["createur"], json!(a.id));
    let note = elements.iter().find(|e| e["kind"] == "note").unwrap();
    assert_eq!(note["text"], "clé : [secret CLE]");
    let flux = v["flux"].as_object().unwrap().values().next().unwrap();
    assert_eq!(
        (&flux["aValider"], &flux["actif"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(flux["liens"].as_object().unwrap().len(), 1);
    let dit = recu.attention.join("\n");
    for texte in ["leurs consignes", "Internet : 1", "Flux à relire", ": 1."] {
        assert!(dit.contains(texte), "{texte} : {dit}");
    }
}

#[test]
fn files_travel_without_what_looks_secret() {
    let b = Banc::new();
    let info = b.projet();
    let d = b.dossier(&info);
    for dossier in ["src", ".git/hooks", "node_modules/x", ".binome", ".ssh"] {
        fs::create_dir_all(d.join(dossier)).unwrap();
    }
    for (nom, texte) in [
        ("src/main.rs", "fn main() {}"),
        (".env", "A=1"),
        (".env.example", "A="),
        ("src/cle.pem", "x"),
        ("src/notes.txt", SECRET),
        (".git/hooks/pre-commit", "x"),
        ("node_modules/x/a.js", "x"),
        (".binome/recettes.json", "{}"),
        (".ssh/config", "x"),
    ] {
        fs::write(d.join(nom), texte).unwrap();
    }
    fs::write(d.join("go.sh"), "#!/bin/sh").unwrap();
    let droit = |d: &std::path::Path, nom: &str| {
        fs::metadata(d.join(nom)).unwrap().permissions().mode() & 0o100
    };
    fs::set_permissions(d.join("go.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", d.join("lien")).unwrap();
    let (octets, ecarts) = b.sortir(&info, TOUT);
    let clair = etaler(&octets);
    for absent in [SECRET, "node_modules", "pre-commit", "root:", ".ssh"] {
        assert!(!contient(&clair, absent.as_bytes()), "{absent}");
    }
    let dit = ecarts.join("\n");
    for texte in [
        ".env : il a l'air d'un secret",
        "src/cle.pem : il a l'air d'un secret",
        "src/notes.txt : il contient un secret du coffre",
        ".git : l'historique du code ne voyage pas",
        ".ssh : il a l'air d'un secret",
        "lien : c'est un lien",
    ] {
        assert!(dit.contains(texte), "{texte} : {dit}");
    }
    assert!(!dit.contains("node_modules"));

    let recu = b.entrer(octets).unwrap();
    assert_eq!(recu.fichiers, 4);
    let la = b.dossier(&recu.projet);
    assert_eq!(
        fs::read_to_string(la.join("src/main.rs")).unwrap(),
        "fn main() {}"
    );
    assert!(la.join(".env.example").exists());
    assert_eq!((droit(&la, "go.sh"), droit(&la, "src/main.rs")), (0o100, 0));
    assert_eq!(
        recu.attention[0],
        "Ces fichiers peuvent faire lancer des commandes, relis-les : .binome/recettes.json."
    );
    // Sans les fichiers, rien n'en sort ; dans un dossier à soi non plus.
    let (sans, _) = b.sortir(&info, RIEN);
    assert_eq!(b.entrer(sans).unwrap().fichiers, 0);
    let mut chez_moi = info.clone();
    chez_moi.workdir = Some("/home/moi/code".into());
    let (octets, ecarts) = b.sortir(&chez_moi, TOUT);
    assert!(ecarts.iter().any(|e| e.contains("restent chez toi")));
    assert!(!contient(&etaler(&octets), b"/home/moi"));
}

#[test]
fn the_conversation_travels_only_when_asked() {
    let b = Banc::new();
    let info = b.projet();
    let sorte = binome_core::images::Sorte::Png;
    let image = b
        .store
        .ajouter_image(&info.id, "ecran.png", sorte, PNG)
        .unwrap();
    let message = |id: &str, kind, images: Vec<ImageRef>| ChatMessage {
        id: id.into(),
        channel: "fil".into(),
        author_id: info.agents[0].id.clone(),
        author_name: "Ada".into(),
        author_kind: kind,
        text: format!("avec {SECRET}"),
        thought: String::new(),
        at: "2026-12-26T10:00:00Z".into(),
        status: MessageStatus::Streaming,
        activities: vec![],
        context: vec![],
        images,
        dictee: None,
        thread: None,
    };
    let journal = b.store.journal(&info.id).unwrap();
    journal
        .add_message(&message("m1", ActorKind::Agent, vec![image.clone()]))
        .unwrap();
    let mut perdu = message("m2", ActorKind::Human, vec![]);
    perdu.channel = "canal-perdu".into();
    journal.add_message(&perdu).unwrap();

    let (sans, _) = b.sortir(&info, RIEN);
    assert!(!contient(&etaler(&sans), b"conversation.json"));
    let (octets, _) = b.sortir(&info, TOUT);
    assert!(!contient(&etaler(&octets), SECRET.as_bytes()));
    let recu = b.entrer(octets).unwrap();
    assert_eq!(recu.messages, 1);
    assert_eq!(recu.ecarts, ["Messages illisibles : 1"]);
    let lus = b
        .store
        .journal(&recu.projet.id)
        .unwrap()
        .recent_messages(9)
        .unwrap();
    assert_eq!(lus[0].text, "avec [secret CLE]");
    assert_eq!(lus[0].status, MessageStatus::Cancelled);
    assert_eq!(lus[0].author_id, recu.projet.agents[0].id);
    let (octets, _) = b
        .store
        .lire_image(&recu.projet.id, &lus[0].images[0].id)
        .unwrap();
    assert_eq!(octets, PNG);
}

#[test]
fn a_wrong_file_creates_nothing() {
    let b = Banc::new();
    let doc: &[u8] = b"{}";
    let f = fiche(json!({}));
    for (entrees, attendu) in [
        (vec![("autre.txt", doc)], "n'est pas un projet"),
        (vec![("binome.json", doc)], "n'est pas un projet"),
        (vec![("binome.json", &b"pas du json"[..])], "abîmé"),
        (vec![("binome.json", &f[..])], "Il manque le document"),
        (
            vec![
                ("binome.json", &f[..]),
                ("projet.json", doc),
                ("fichiers/../../x", doc),
            ],
            "Chemin interdit",
        ),
    ] {
        let e = b.refus(zip(&entrees));
        assert!(e.contains(attendu), "{attendu} : {e}");
    }
    for (plus, attendu) in [
        (json!({ "version": 3 }), "plus récente"),
        (json!({ "version": 0 }), "ne dit pas sa version"),
        (json!({ "binome": "partage" }), "depuis Modèles"),
        (
            json!({ "agents": [{ "id": "a" }] }),
            "fiche du projet est illisible",
        ),
        (
            json!({ "agents": [
            { "id": "a", "nom": "Ada", "harness": "claude-code" },
            { "id": "b", "nom": "ada", "harness": "claude-code" }] }),
            "deux agents",
        ),
    ] {
        let e = b.refus(zip(&[("binome.json", &fiche(plus)), ("projet.json", doc)]));
        assert!(e.contains(attendu), "{attendu} : {e}");
    }
    // Une archive coupée au milieu de ses fichiers.
    assert!(b.refus(b"PK\x03\x04coupee".to_vec()).contains("abîmé"));
}

#[test]
fn hostile_content_is_set_aside_and_said() {
    let b = Banc::new();
    let f = fiche(json!({ "accent": "url(x)", "agents": [
        { "id": "a", "nom": "Bob", "harness": "programme-inconnu", "modele": "x", "role": "absent" }] }));
    let doc = json!({
        "elements": { "c": { "canvas": "root", "kind": "carte", "text": "K",
            "manifeste": { "reseau": 3 } } },
        "flux": {
            "a b": { "nom": "Un", "noeuds": {} },
            "ok": { "nom": "Tri", "noeuds": {}, "actif": true, "aValider": false },
            "zz": { "nom": "tri", "noeuds": {} },
            "fx": { "nom": "Faux", "noeuds": { "n": { "sorte": "virus" } } }
        }
    })
    .to_string();
    let (long, trop) = ("a".repeat(64), "a".repeat(65));
    let (long, trop) = (format!("images/{long}.png"), format!("images/{trop}.png"));
    let entrees: Vec<(&str, &[u8])> = vec![
        (&long, PNG),
        (&trop, PNG),
        ("images/.png", PNG),
        ("images/abe.jpg", PNG),
        ("binome.json", &f),
        ("projet.json", doc.as_bytes()),
        ("fichiers/.git/config", b"[core] fsmonitor=x"),
        ("fichiers/a/.GIT/hooks/x", b"x"),
        ("fichiers/bon.txt", b"x"),
        ("images/abc.png", b"<svg>"),
        ("images/abd.png", PNG),
        ("images/a/b.png", PNG),
        ("conversation.json", b"3"),
        ("inconnu.txt", b"x"),
    ];
    // Personne ne sait lancer cet agent : il est laissé de côté.
    let recu = b.entrer(zip(&entrees)).unwrap();
    assert_eq!(recu.projet.name, "Reçu");
    assert!(recu.projet.agents.is_empty());
    assert_eq!((recu.fichiers, recu.flux, recu.elements), (1, 1, 0));
    assert_eq!(recu.projet.accent, None);
    let dossier = b.store.root().join(&recu.projet.id);
    assert!(!dossier.join("espace-agents/.git").exists());
    assert_eq!(fs::read_dir(dossier.join("images")).unwrap().count(), 2);
    assert!(!dossier.join("inconnu.txt").exists());
    let flux = b.doc(&recu.projet)["flux"]["ok"].clone();
    assert_eq!(
        (&flux["aValider"], &flux["actif"]),
        (&json!(true), &json!(false))
    );
    let dit = recu.ecarts.join("\n");
    for texte in [
        "« programme-inconnu » est inconnu ici, et aucun",
        "Fichiers de git refusés, ils peuvent lancer des programmes : 2",
        "Image « abc.png » illisible",
        "Image « a/b.png » illisible",
        "Image « .png » illisible",
        "Image « abe.jpg » illisible",
        "aaa.png » illisible",
        "Conversation illisible",
        "Flux « Un » : son id est illisible",
        "Flux « tri » : un autre a le même nom",
        "Flux « Faux »",
        "Élément « K »",
    ] {
        assert!(dit.contains(texte), "{texte} : {dit}");
    }
    // Avec un agent par défaut, il passe par lui, sans le modèle de l'autre.
    let recu = b
        .entrer_avec(zip(&entrees), Some("codex".into()), &|_| false)
        .unwrap();
    let a = &recu.projet.agents[0];
    assert_eq!(
        (a.harness.as_str(), &a.model, &a.role),
        ("codex", &None, &None)
    );
    assert!(
        recu.ecarts
            .iter()
            .any(|e| e.contains("il passe par « codex »"))
    );
}

/// Un projet reçu, avec ce document et le reste de sa fiche.
fn recu(plus: Value, doc: Value) -> Vec<u8> {
    let doc = doc.to_string();
    zip(&[
        ("binome.json", &fiche(plus)),
        ("projet.json", doc.as_bytes()),
    ])
}

#[test]
fn a_long_list_of_remarks_is_counted() {
    let dire = |n: usize| {
        let mut e = Ecarts::default();
        (0..n).for_each(|i| e.dire(format!("r{i}")));
        let l = e.rendre();
        (l.len(), l.last().unwrap().clone())
    };
    assert_eq!(dire(100), (100, "r99".into()));
    assert_eq!(dire(103), (101, "… et 3 de plus".into()));
}

#[test]
fn a_project_has_a_bounded_number_of_agents() {
    let b = Banc::new();
    let agents = |n: usize| -> Value {
        let un =
            |i| json!({ "id": format!("{i}"), "nom": format!("A{i}"), "harness": "claude-code" });
        json!({ "agents": (0..n).map(un).collect::<Vec<_>>() })
    };
    assert_eq!(
        b.refus(recu(agents(101), json!({}))),
        "Un projet a 100 agents au plus."
    );
    let plein = b.entrer(recu(agents(100), json!({}))).unwrap();
    assert_eq!(plein.projet.agents.len(), 100);
}

#[test]
fn only_what_needs_a_look_is_pointed_out() {
    let b = Banc::new();
    let avec = |plus: Value| {
        let mut a = json!({ "id": "a", "nom": "Ada", "harness": "claude-code" });
        let roles = json!([{ "id": "chef", "name": "Chef", "prompt": "Décide" }]);
        for (k, v) in plus.as_object().unwrap() {
            a[k] = v.clone();
        }
        let f = json!({ "agents": [a], "roles": roles });
        b.entrer(recu(f, json!({}))).unwrap().attention
    };
    assert_eq!(avec(json!({})), Vec::<String>::new());
    assert_eq!(avec(json!({ "consigne": " " })), Vec::<String>::new());
    for plus in [
        json!({ "consigne": "Sois brève" }),
        json!({ "role": "Chef" }),
    ] {
        let dit = avec(plus);
        assert_eq!(dit.len(), 1, "{dit:?}");
        assert!(dit[0].contains("leurs consignes"), "{dit:?}");
    }
}

#[test]
fn a_wrong_role_does_not_take_away_the_others() {
    let b = Banc::new();
    let long = "n".repeat(61);
    let f = json!({
        "agents": [
            { "id": "a", "nom": "Ada", "harness": "x", "role": "Chef" },
            { "id": "b", "nom": "Bob", "harness": "x", "role": long }],
        "roles": [{ "id": "r", "name": long, "prompt": "" }]
    });
    let ici = b.entrer_chez(recu(f, json!({})), &[role()]).unwrap();
    let roles: Vec<_> = ici
        .projet
        .agents
        .iter()
        .map(|a| a.role.as_deref())
        .collect();
    assert_eq!(roles, [Some("chef"), None]);
    assert!(ici.roles.is_empty());
    assert!(
        ici.ecarts[0].starts_with("Rôles non repris"),
        "{:?}",
        ici.ecarts
    );
}

#[test]
fn a_flow_keeps_a_short_plain_id() {
    let b = Banc::new();
    let (long, trop) = ("a-1".repeat(21) + "z", "a".repeat(65));
    let flux = |nom: &str| json!({ "nom": nom, "noeuds": {} });
    let doc = json!({ "flux": { &long: flux("Un"), &trop: flux("Deux"), "a_b": flux("Trois") } });
    let r = b.entrer(recu(json!({}), doc)).unwrap();
    assert_eq!(r.flux, 1);
    assert!(b.doc(&r.projet)["flux"].get(&long).is_some());
    let mut dit = r.ecarts.clone();
    dit.sort();
    let attendu = ["Deux", "Trois"].map(|n| format!("Flux « {n} » : son id est illisible"));
    assert_eq!(dit, attendu);
}

#[test]
fn private_channels_and_messages_are_sorted_out() {
    let b = Banc::new();
    let (long, trop) = ("l".repeat(64), "t".repeat(65));
    let canal = |id: &str, nom: &str| {
        json!({ "id": id, "name": nom, "members": ["a", "parti"], "createdBy": "a",
                "at": "2026-01-01T00:00:00Z" })
    };
    let message = |id: &str, canal: &str, genre: &str| {
        json!({ "id": id, "channel": canal, "authorId": "a", "authorName": "X",
                "authorKind": genre, "text": id, "at": "2026-01-01T00:00:00Z",
                "status": "done", "thought": "", "activities": [] })
    };
    let entrer = |canaux: Value, messages: Value| {
        let f = fiche(json!({ "agents": [{ "id": "a", "nom": "Ada", "harness": "claude-code" }] }));
        let c = json!({ "canaux": canaux, "messages": messages }).to_string();
        b.entrer(zip(&[
            ("binome.json", &f),
            ("projet.json", b"{}"),
            ("conversation.json", c.as_bytes()),
        ]))
        .unwrap()
    };
    let r = entrer(
        json!([
            canal("c1", "Équipe"),
            canal(&long, "Long"),
            canal("fil", "Faux fil"),
            canal("c1", "Même id"),
            canal("c2", "équipe"),
            canal("", "Sans id"),
            canal(&trop, "Trop long"),
            canal("a\nb", "Deux lignes"),
        ]),
        json!([
            message("m1", "fil", "human"),
            message("m2", "c1", "agent"),
            message(&long, &long, "human"),
            message("m1", "fil", "human"),
            message("m3", "c2", "human"),
            message("", "fil", "human"),
            message(&trop, "fil", "human"),
        ]),
    );
    let agent = &r.projet.agents[0].id;
    let journal = b.store.journal(&r.projet.id).unwrap();
    let mut canaux = journal.channels().unwrap();
    canaux.sort_by(|a, b| a.id.cmp(&b.id));
    let ids: Vec<_> = canaux.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["c1", &long]);
    assert_eq!(canaux[0].members, std::slice::from_ref(agent));
    assert_eq!(&canaux[0].created_by, agent);
    let messages = journal.recent_messages(9).unwrap();
    let lus: Vec<_> = messages
        .iter()
        .map(|m| (m.id.as_str(), m.author_id.as_str(), m.status))
        .collect();
    let fini = MessageStatus::Done;
    // Un humain garde son id, même s'il est celui d'un agent d'ailleurs.
    assert_eq!(
        lus,
        [("m1", "a", fini), ("m2", agent, fini), (&long, "a", fini)]
    );
    assert_eq!(r.ecarts, ["Messages illisibles : 4"]);
    // Rien de perdu : rien à en dire.
    let r = entrer(json!([]), json!([message("m1", "fil", "human")]));
    assert_eq!((r.messages, r.ecarts.len()), (1, 0));
}

#[tokio::test]
async fn a_file_too_big_is_refused_while_it_arrives() {
    use std::io::Read;
    let recevoir = async |max| {
        let morceaux = [&b"abc"[..], b"de"].map(Ok::<_, std::io::Error>);
        let corps = Body::from_stream(futures_util::stream::iter(morceaux));
        super::recevoir(corps, tempfile::tempfile().unwrap(), max).await
    };
    let refus = recevoir(4).await.err().unwrap();
    assert_eq!(refus.0, StatusCode::PAYLOAD_TOO_LARGE);
    let mut f = recevoir(5).await.ok().unwrap();
    f.rewind().unwrap();
    let mut lu = String::new();
    f.read_to_string(&mut lu).unwrap();
    assert_eq!(lu, "abcde");
}

#[test]
fn versions_and_names_of_files() {
    let v = |n: Value| verifier_version(&json!({ "version": n }), 3);
    assert_eq!((v(json!(1)), v(json!(3))), (Ok(()), Ok(())));
    assert!(v(json!(4)).unwrap_err().contains("plus récente"));
    for faux in [json!(0), json!("1"), json!(null), json!(-1)] {
        assert!(v(faux).unwrap_err().contains("illisible"));
    }
    assert_eq!(
        nom_de_fichier("Mon projet : a/b", "binome"),
        "Mon projet a b.binome"
    );
    assert_eq!(nom_de_fichier("///", "binome"), "projet.binome");
}

/// Range un document dans un projet, et rend son empreinte.
fn ranger(b: &Banc, info: &ProjectInfo, octets: &[u8]) -> String {
    use sha2::Digest;
    let empreinte = sha2::Sha256::digest(octets);
    let nom: String = empreinte.iter().map(|o| format!("{o:02x}")).collect();
    let dossier = b.store.dossier_pieces(&info.id).unwrap();
    fs::create_dir_all(&dossier).unwrap();
    fs::write(dossier.join(&nom), octets).unwrap();
    nom
}

#[test]
fn the_documents_of_the_cards_travel_with_what_cites_them() {
    let b = Banc::new();
    let info = b.projet();
    let cite = ranger(&b, &info, b"cite par une carte");
    let dit = ranger(&b, &info, b"cite par un message");
    let secret = ranger(&b, &info, SECRET.as_bytes());
    let lache = ranger(&b, &info, b"plus personne");
    let texte = format!("{cite} {secret} {}", "a".repeat(64));
    let doc = b.store.load_doc(&info.id).unwrap();
    ops::create_note(&doc, "root", 0.0, 0.0, &texte).unwrap();
    doc.commit();
    b.store.save_snapshot(&info.id, &doc).unwrap();
    let m = ChatMessage {
        id: "m1".into(),
        channel: "fil".into(),
        thread: None,
        author_id: "h".into(),
        author_name: "Léa".into(),
        author_kind: ActorKind::Human,
        text: dit.clone(),
        thought: String::new(),
        at: "2026-12-26T10:00:00Z".into(),
        status: MessageStatus::Done,
        activities: vec![],
        context: vec![],
        images: vec![],
        dictee: None,
    };
    b.store.journal(&info.id).unwrap().add_message(&m).unwrap();

    let la = |octets: Vec<u8>| {
        let r = b.entrer(octets).unwrap();
        assert!(
            r.ecarts.iter().all(|e| !e.contains("abîmé")),
            "{:?}",
            r.ecarts
        );
        let dossier = b.store.dossier_pieces(&r.projet.id).unwrap();
        [&cite, &dit, &secret, &lache].map(|n| fs::read(dossier.join(n)).ok())
    };
    let (octets, ecarts) = b.sortir(&info, RIEN);
    let dits = ecarts.iter().filter(|e| e.contains("document des cartes"));
    assert_eq!(dits.count(), 1, "{ecarts:?}");
    assert_eq!(
        la(octets),
        [Some(b"cite par une carte".to_vec()), None, None, None]
    );
    let (octets, _) = b.sortir(&info, TOUT);
    let la = la(octets);
    assert_eq!(la[1].as_deref(), Some(&b"cite par un message"[..]));
    assert!(la[0].is_some() && la[2].is_none() && la[3].is_none());
}

#[test]
fn a_document_that_is_not_what_its_name_says_is_refused() {
    let b = Banc::new();
    let faux = format!("pieces/{}", "a".repeat(64));
    let f = fiche(json!({}));
    let octets = zip(&[
        ("binome.json", &f),
        ("projet.json", b"{}"),
        (&faux, b"autre chose"),
        ("pieces/nom.txt", b"x"),
    ]);
    let r = b.entrer(octets).unwrap();
    let dit = "Documents des cartes abîmés : 2".to_string();
    assert!(r.ecarts.contains(&dit), "{:?}", r.ecarts);
    let dossier = b.store.dossier_pieces(&r.projet.id).unwrap();
    assert_eq!(fs::read_dir(dossier).unwrap().count(), 0);
}

/// Un PC, son projet, et un plugin installé et allumé dedans.
fn avec_plugin() -> (Banc, ProjectInfo, Retenu, std::path::PathBuf) {
    let b = Banc::new();
    let info = b.projet();
    let d = tempfile::tempdir().unwrap();
    crate::plugins::paquet::tests::poser(
        d.path(),
        &crate::plugins::paquet::tests::plugin("meteo", "1.0"),
    );
    let outil = d.path().join("assets/outil.sh");
    fs::create_dir(d.path().join("assets")).unwrap();
    fs::write(&outil, "#!/bin/sh").unwrap();
    fs::set_permissions(&outil, fs::Permissions::from_mode(0o755)).unwrap();
    let depot = Depot::de(&b.store);
    let e = depot.examiner_dossier(d.path()).unwrap().empreinte;
    depot.installer(&e, "2026".into()).unwrap();
    depot.regler(&info.id, "meteo", None, true).unwrap();
    let info = b.store.project(&info.id).unwrap();
    let r = Retenu {
        adresse: Some("https://a.fr/meteo".into()),
        ..info.plugins[0].clone()
    };
    let contenu = depot.contenu("meteo", &e).unwrap();
    (b, info, r, contenu)
}

#[test]
fn a_plugin_travels_with_its_project_and_waits_for_a_yes() {
    let (b, info, r, contenu) = avec_plugin();
    let (octets, ecarts) = b.sortir_avec(&info, RIEN, &[(r.clone(), Some(contenu))]);
    assert_eq!(ecarts.len(), 1, "{ecarts:?}");

    // Ailleurs, il attend ; ses droits et ses modèles aussi.
    let la_bas = Banc::new();
    let recu = la_bas.entrer(octets.clone()).unwrap();
    assert_eq!(recu.ecarts, Vec::<String>::new());
    let p = &recu.plugins[0];
    assert_eq!((&p.retenu, p.etat), (&r, Etat::EnAttente));
    assert!(p.utilise && !p.herite);
    assert_eq!(p.fiche.as_ref().unwrap().adresse, r.adresse);
    let depot = Depot::de(&la_bas.store);
    assert!(depot.modeles(&recu.projet).is_empty());
    assert_eq!(
        la_bas.store.project(&recu.projet.id).unwrap().plugins,
        std::slice::from_ref(&r)
    );
    // Le oui suffit : à l'octet près, le même.
    depot.installer(&r.empreinte, "2026".into()).unwrap();
    assert_eq!(depot.modeles(&recu.projet).len(), 3);
    // Encore : il est déjà là, il sert aussitôt.
    let encore = la_bas.entrer(octets).unwrap();
    assert_eq!(encore.plugins[0].etat, Etat::Pret);
    assert_eq!(encore.attention, recu.attention);
}

#[test]
fn a_plugin_left_out_is_only_named() {
    let (b, info, r, _) = avec_plugin();
    let (octets, ecarts) = b.sortir_avec(&info, RIEN, &[(r.clone(), None)]);
    assert!(
        ecarts[1].starts_with("Plugin « meteo » : seuls"),
        "{ecarts:?}"
    );
    let recu = Banc::new().entrer(octets.clone()).unwrap();
    assert_eq!(
        (&recu.plugins[0].retenu, recu.plugins[0].etat),
        (&r, Etat::Absent)
    );
    // Sa version dit au vieux Binome de ne pas l'ouvrir ; sans plugin, il peut.
    let version = |octets: Vec<u8>| {
        let mut a = Archive::ouvrir(Cursor::new(octets), BORNES).unwrap();
        a.json("binome.json", 1 << 20).unwrap().unwrap()["version"].clone()
    };
    assert_eq!(version(octets), 2);
    assert_eq!(version(b.sortir(&info, RIEN).0), 1);
}

#[test]
fn a_plugin_that_lies_is_left_aside() {
    let (b, info, r, contenu) = avec_plugin();
    let faux = Retenu {
        empreinte: "a".repeat(64),
        ..r.clone()
    };
    let (octets, _) = b.sortir_avec(&info, RIEN, &[(faux.clone(), Some(contenu.clone()))]);
    let la_bas = Banc::new();
    let recu = la_bas.entrer(octets).unwrap();
    assert_eq!(
        recu.ecarts,
        ["Plugin « meteo » : son contenu n'est pas celui annoncé"]
    );
    assert_eq!(recu.plugins[0].etat, Etat::Absent);
    assert!(
        Depot::de(&la_bas.store)
            .installer(&r.empreinte, String::new())
            .is_err()
    );

    // La même version, déjà ici avec un autre contenu : c'est dit.
    let d = tempfile::tempdir().unwrap();
    crate::plugins::paquet::tests::poser(
        d.path(),
        &crate::plugins::paquet::tests::plugin("meteo", "1.0"),
    );
    let depot = Depot::de(&la_bas.store);
    let e = depot.examiner_dossier(d.path()).unwrap().empreinte;
    depot.installer(&e, String::new()).unwrap();
    let (octets, _) = b.sortir_avec(&info, RIEN, &[(r, Some(contenu))]);
    let recu = la_bas.entrer(octets).unwrap();
    assert!(
        recu.attention
            .iter()
            .any(|a| a.contains("avec un autre contenu"))
    );
}

#[test]
fn a_badly_named_plugin_does_not_stop_the_project() {
    let bon = |nom: &str| {
        json!({ "nom": nom, "version": "1", "empreinte": "a".repeat(64),
        "adresse": "http://a.fr", "allume": false })
    };
    let mut court = bon("court");
    court["empreinte"] = json!("abc");
    let mut long = bon("long");
    long["version"] = json!("1".repeat(101));
    let mut saut = bon("saut");
    saut["version"] = json!("1\n2");
    let mut juste = bon("juste");
    juste["version"] = json!("1".repeat(100));
    let f = fiche(json!({ "version": 2, "plugins":
        [bon("a"), bon("../x"), court, long, saut, bon("a"), juste] }));
    let b = Banc::new();
    let recu = b
        .entrer(zip(&[
            ("binome.json", &f),
            ("projet.json", b"{}"),
            ("plugins/a/plugin.json", b"{"),
        ]))
        .unwrap();
    let noms: Vec<_> = recu.plugins.iter().map(|p| p.retenu.nom.as_str()).collect();
    assert_eq!(noms, ["a", "juste"]);
    assert!(recu.plugins[0].retenu.allume);
    assert_eq!(recu.plugins[0].retenu.adresse, None, "http ne suffit pas");
    assert_eq!(
        recu.ecarts
            .iter()
            .filter(|e| *e == "Un plugin mal nommé")
            .count(),
        5
    );
    assert!(
        recu.ecarts
            .iter()
            .any(|e| e.starts_with("Plugin « a » : « plugin.json » est illisible"))
    );
    assert!(
        !recu.ecarts.iter().any(|e| e.contains("juste")),
        "un plugin qui n'est pas dans le fichier n'est pas une erreur : {:?}",
        recu.ecarts
    );
}

#[test]
fn the_licence_has_the_last_word() {
    let c = |p: Option<&str>| Choix {
        plugins: p.map(String::from),
        ..RIEN
    };
    assert!(c(None).emporte("a", true));
    assert!(!c(None).emporte("a", false));
    assert!(c(Some("b,a")).emporte("a", true));
    assert!(!c(Some("b,a")).emporte("a", false));
    assert!(!c(Some("ab")).emporte("a", true));
    assert!(!c(Some("")).emporte("a", true));
}
