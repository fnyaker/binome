//! L'atelier des cartes (voir `docs/sdk-cartes.md`) : une carte écrite dans un
//! dossier, essayée sans agent, puis mise en un fichier à partager.
//!
//! Le dossier est rangé comme ceux des modèles livrés : `modele.json` (tout
//! sauf le code), `carte.html`, `carte.css` et `carte.js` ; `carte.rs` s'il a un
//! module Rust (docs/rust.md).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use binome_core::cartes::{self, Code, Manifest};
use binome_core::modeles::{self, Modele, Niveau, identifiant};
use binome_core::schema::ROOT_CANVAS;
use binome_core::{Actor, ops};
use binome_langue::{donnees, langue, tr};
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::echange::fichier_partage;

const GABARIT: [(&str, &str); 5] = [
    ("modele.json", include_str!("gabarit/modele.json")),
    ("carte.html", include_str!("gabarit/carte.html")),
    ("carte.css", include_str!("gabarit/carte.css")),
    ("carte.js", include_str!("gabarit/carte.js")),
    (
        "binome.d.ts",
        include_str!("../../../../web/src/cartes/sdk/binome.d.ts"),
    ),
];
/// Les mêmes, écrits en anglais ; les types sont ceux du SDK.
const GABARIT_EN: [(&str, &str); 4] = [
    ("modele.json", include_str!("gabarit/en/modele.json")),
    ("carte.html", include_str!("gabarit/en/carte.html")),
    ("carte.css", include_str!("gabarit/en/carte.css")),
    ("carte.js", include_str!("gabarit/en/carte.js")),
];

/// Les fichiers du gabarit dans la langue `code`.
fn fichiers(code: &str) -> Vec<(&'static str, &'static str)> {
    let mut out = GABARIT.to_vec();
    if code == "en" {
        out.splice(..GABARIT_EN.len(), GABARIT_EN);
    }
    out
}

/// La place du banc d'essai, à droite de la carte.
const BANC: (f64, f64) = (360.0, 420.0);
const ECART: f64 = 40.0;

/// Écrit une carte toute simple dans un dossier neuf ou vide.
pub fn gabarit(dossier: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dossier)
        .with_context(|| tr!("dossier {} impossible à créer", dossier.display()))?;
    if std::fs::read_dir(dossier)?.next().is_some() {
        bail!(tr!(
            "{} n'est pas vide : choisis un dossier neuf.",
            dossier.display()
        ));
    }
    let nom = std::path::absolute(dossier)?
        .file_name()
        .map_or(tr!("Carte").into(), |n| n.to_string_lossy().into_owned());
    let fichiers = fichiers(langue().code);
    let mut modele: Value = serde_json::from_str(fichiers[0].1)?;
    let id = identifiant(&nom);
    modele["id"] = json!(if id.is_empty() { "carte" } else { &id });
    modele["nom"] = json!(nom);
    std::fs::write(
        dossier.join(fichiers[0].0),
        serde_json::to_string_pretty(&modele)? + "\n",
    )?;
    for (fichier, contenu) in &fichiers[1..] {
        std::fs::write(dossier.join(fichier), contenu)?;
    }
    Ok(())
}

/// Le modèle que fait ce dossier, ou ce qui l'empêche d'en faire un.
pub fn lire(dossier: &Path) -> Result<Modele, String> {
    let texte = |nom: &str| match std::fs::read_to_string(dossier.join(nom)) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(tr!("{nom} illisible : {e}")),
    };
    let modele = texte("modele.json")?.ok_or_else(|| {
        tr!(
            "Pas de modele.json dans {} : `binome carte nouvelle` en prépare un.",
            dossier.display()
        )
    })?;
    let mut v: Value =
        serde_json::from_str(&modele).map_err(|e| tr!("modele.json illisible : {e}"))?;
    let objet = v
        .as_object_mut()
        .ok_or(tr!("modele.json doit être un objet JSON."))?;
    if ["html", "css", "js", "rust", "canevas", "flux"]
        .iter()
        .any(|c| objet.contains_key(*c))
    {
        return Err(
            tr!("modele.json ne porte ni code, ni canevas, ni flux : le code va dans carte.html, carte.css, carte.js et carte.rs.")
                .into(),
        );
    }
    for (champ, fichier) in [
        ("html", "carte.html"),
        ("css", "carte.css"),
        ("js", "carte.js"),
        ("rust", "carte.rs"),
    ] {
        let code = texte(fichier)?.unwrap_or_default();
        objet.insert(champ.into(), json!(code));
    }
    Modele::lire(&v)
}

/// Le fichier à partager d'un dossier (voir `docs/partage.md`).
pub fn emballer(dossier: &Path) -> Result<(String, Value), String> {
    let m = lire(dossier)?;
    Ok((
        format!("{}.binome.json", m.id),
        fichier_partage(std::slice::from_ref(&m)),
    ))
}

/// Une carte posée dans un projet d'essai, qui suit son dossier.
pub struct Atelier {
    state: AppState,
    dossier: PathBuf,
    pub projet: String,
    carte: String,
    banc: String,
    vu: Result<Modele, String>,
}

impl Atelier {
    /// Pose la carte du dossier et son banc d'essai dans un projet neuf.
    pub fn ouvrir(state: AppState, dossier: &Path) -> anyhow::Result<Atelier> {
        let dossier = std::path::absolute(dossier)?;
        let modele = lire(&dossier).map_err(anyhow::Error::msg)?;
        let choisi = (Niveau::Projet, modele.clone());
        let copie = modeles::composer(&choisi, &Map::new()).map_err(anyhow::Error::msg)?;
        let mut ids = None;
        let projet = state.store().create_project_avec(
            &tr!("Essai : {}", modele.nom),
            Vec::new(),
            |doc| {
                modeles::enregistrer(doc, &modele)?;
                let (w, h) = copie.taille();
                let place = (0.0, 0.0, w, h);
                let carte =
                    modeles::creer_carte(doc, ROOT_CANVAS, place, &modele.nom, &copie, None)?;
                let place = (w + ECART, 0.0, BANC.0, BANC.1);
                let (code, manifeste) = banc(&copie.manifeste);
                let banc = cartes::creer(
                    doc,
                    ROOT_CANVAS,
                    place,
                    tr!("Banc d'essai"),
                    &code,
                    &manifeste,
                    None,
                )?;
                ids = Some((carte, banc));
                Ok(())
            },
        )?;
        let (carte, banc) = ids.context(tr!("projet d'essai vide"))?;
        // Les fichiers que la carte lit et écrit sont ceux de son dossier.
        let travail = dossier.to_string_lossy().into_owned();
        state
            .store()
            .update_project(&projet.id, |p| p.workdir = Some(travail))?;
        Ok(Atelier {
            state,
            dossier,
            projet: projet.id,
            carte,
            banc,
            vu: Ok(modele),
        })
    }

    /// Reporte ce qui a changé dans le dossier. `None` : rien n'a changé ;
    /// une erreur laisse la carte comme elle est, et se lit sur le banc.
    pub fn suivre(&mut self) -> Option<Result<(), String>> {
        let lu = lire(&self.dossier);
        if lu == self.vu {
            return None;
        }
        let bilan = lu.clone().and_then(|m| self.poser(m));
        let erreur = bilan.as_ref().err().map(|e| json!(e));
        if let Err(e) = self.editer(tr!("Banc d'essai : état"), |doc| {
            cartes::ecrire_etat(doc, &self.banc, "erreur", erreur.as_ref())
        }) {
            tracing::warn!("banc d'essai : {e}");
        }
        self.vu = lu;
        Some(bilan)
    }

    fn poser(&self, modele: Modele) -> Result<(), String> {
        let manifeste = modele.manifeste(&modeles::verifier(
            &modele.parametres,
            &Map::new(),
            &Map::new(),
        )?)?;
        let choisi = (Niveau::Projet, modele);
        self.editer(tr!("Carte relue de son dossier"), |doc| {
            let m = &choisi.1;
            modeles::enregistrer(doc, m)?;
            modeles::appliquer(doc, &self.carte, &choisi, &Map::new(), true)
                .map_err(binome_core::CoreError::Refus)?;
            ops::resize_element(doc, &self.carte, m.largeur, m.hauteur)?;
            let (code, manifeste) = banc(&manifeste);
            cartes::remettre(doc, &self.banc, &code)?;
            cartes::ecrire_valeur(doc, &self.banc, "manifeste", Some(&manifeste.json()))
        })
    }

    fn editer(
        &self,
        resume: &str,
        f: impl FnOnce(&binome_core::loro::LoroDoc) -> binome_core::Result<()>,
    ) -> Result<(), String> {
        let room = self
            .state
            .room(&self.projet)
            .map_err(|_| tr!("Le projet d'essai a été supprimé.").to_string())?;
        room.edit(&Actor::system(), resume, f)
            .map_err(|e| e.to_string())
    }
}

/// Le banc d'une carte : il écoute ce qu'elle publie, et publie ce qu'elle écoute.
fn banc(carte: &Manifest) -> (Code, Manifest) {
    let noms = |s: &[binome_core::bus::Sujet]| s.iter().map(|s| s.nom.clone()).collect::<Vec<_>>();
    let sujets = json!({ "publie": noms(&carte.publie), "ecoute": noms(&carte.ecoute) });
    let code = Code {
        html: include_str!("banc/carte.html").into(),
        css: include_str!("banc/carte.css").into(),
        js: format!(
            "const SUJETS = {sujets};\n{}",
            include_str!("banc/carte.js")
        ),
        ..Code::default()
    };
    let manifeste = Manifest {
        publie: carte.ecoute.clone(),
        ecoute: carte.publie.clone(),
        textes: BTreeMap::from([(
            "en".to_string(),
            donnees::catalogue(include_str!("banc/en.json")),
        )]),
        ..Manifest::default()
    };
    (code, manifeste)
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_store::Store;

    fn ecrire(d: &Path, nom: &str, texte: &str) {
        std::fs::write(d.join(nom), texte).unwrap();
    }

    fn changer(d: &Path, f: impl FnOnce(&mut Value)) {
        let mut v: Value =
            serde_json::from_str(&std::fs::read_to_string(d.join("modele.json")).unwrap()).unwrap();
        f(&mut v);
        ecrire(d, "modele.json", &v.to_string());
    }

    #[test]
    fn the_english_template_is_the_same_card() {
        let (fr, en) = (fichiers("fr"), fichiers("en"));
        let noms = |l: &[(&'static str, &'static str)]| l.iter().map(|f| f.0).collect::<Vec<_>>();
        assert_eq!(noms(&fr), noms(&en));
        assert_eq!(fr[4], en[4]);
        // Le même code, aux commentaires et aux textes près.
        let code = |t: &str| -> Vec<String> {
            t.lines()
                .filter(|l| !l.trim_start().starts_with("//") && !l.starts_with("/* "))
                .map(|l| l.split('>').next().unwrap_or_default().to_string())
                .collect()
        };
        for i in 1..4 {
            assert_ne!(fr[i].1, en[i].1, "{}", fr[i].0);
            assert_eq!(code(fr[i].1), code(en[i].1), "{}", fr[i].0);
        }
        let mut lus =
            [fr[0].1, en[0].1].map(|t| Modele::lire(&serde_json::from_str(t).unwrap()).unwrap());
        assert_eq!(lus[1].nom, "Template");
        let [a, b] = &mut lus;
        (b.nom, b.description, b.aide) = (a.nom.clone(), a.description.clone(), a.aide.clone());
        b.parametres[0].libelle = a.parametres[0].libelle.clone();
        assert_eq!(a, b);
    }

    #[test]
    fn the_bench_is_translated() {
        let textes: donnees::Textes = serde_json::from_str(include_str!("banc/en.json")).unwrap();
        let (html, js) = (
            include_str!("banc/carte.html"),
            include_str!("banc/carte.js"),
        );
        let dits = html
            .split(['<', '>'])
            .skip(2)
            .step_by(2)
            .chain(
                js.split("binome.texte(\"")
                    .skip(1)
                    .map(|t| t.split('"').next().unwrap()),
            )
            .map(str::trim)
            .filter(|t| t.chars().any(char::is_alphabetic))
            .map(String::from)
            .collect::<Vec<_>>();
        let fichier = "crates/binome-server/src/atelier/banc/en.json";
        let fautes = donnees::fautes(&Value::Null, "", &dits, &textes, fichier);
        assert!(fautes.is_empty(), "{}", fautes.join("\n"));
    }

    #[test]
    fn the_template_is_a_valid_card_named_after_its_folder() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("Ma jauge");
        gabarit(&d).unwrap();
        let m = lire(&d).unwrap();
        assert_eq!((m.id.as_str(), m.nom.as_str()), ("ma-jauge", "Ma jauge"));
        assert!(m.html.contains("<output") && m.js.contains("binome.") && m.css.contains("var("));
        assert!(cartes::couleurs_en_dur(&m.html, &m.css, &m.js).is_empty());
        let types = std::fs::read_to_string(d.join("binome.d.ts")).unwrap();
        assert!(types.contains("const binome: Binome"));
        // Un dossier déjà rempli n'est jamais écrasé.
        let e = gabarit(&d).unwrap_err().to_string();
        assert!(e.contains("n'est pas vide"), "{e}");
        // Un nom sans lettre donne quand même un identifiant.
        let d = t.path().join("+++");
        gabarit(&d).unwrap();
        assert_eq!(lire(&d).unwrap().id, "carte");
    }

    #[test]
    fn the_bundled_cards_use_the_same_layout() {
        let livres = Path::new(env!("CARGO_MANIFEST_DIR")).join("../binome-core/livres/idees");
        assert_eq!(lire(&livres).unwrap().id, "idees");
        let rust = lire(&livres.with_file_name("thermique")).unwrap().rust;
        assert!(binome_core::modeles::module_livre(&rust).is_some());
    }

    #[test]
    fn a_wrong_folder_says_why() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        assert!(lire(d).unwrap_err().contains("binome carte nouvelle"));
        ecrire(d, "modele.json", "{");
        assert!(lire(d).unwrap_err().starts_with("modele.json illisible"));
        ecrire(d, "modele.json", "[]");
        assert!(lire(d).unwrap_err().contains("objet JSON"));
        for cle in ["html", "css", "js", "rust", "canevas", "flux"] {
            ecrire(
                d,
                "modele.json",
                &json!({ "id": "a", "nom": "A", "version": 1, cle: "" }).to_string(),
            );
            assert!(lire(d).unwrap_err().contains("carte.html"), "{cle}");
        }
        // Sans code : une carte vide, pas une erreur.
        ecrire(d, "modele.json", r#"{"id":"a","nom":"A","version":1}"#);
        assert_eq!(lire(d).unwrap().html, "");
        std::fs::write(d.join("carte.js"), [0xff, 0xfe]).unwrap();
        assert!(lire(d).unwrap_err().starts_with("carte.js illisible"));
    }

    #[test]
    fn a_packed_card_is_a_share_file() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("jauge");
        gabarit(&d).unwrap();
        let (nom, fichier) = emballer(&d).unwrap();
        assert_eq!(nom, "jauge.binome.json");
        assert_eq!(fichier["binome"], "partage");
        let m = Modele::lire(&fichier["modeles"][0]).unwrap();
        assert_eq!(m, lire(&d).unwrap());
        ecrire(&d, "modele.json", "{");
        assert!(emballer(&d).is_err());
    }

    #[tokio::test]
    async fn the_trial_follows_the_folder() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("jauge");
        gabarit(&d).unwrap();
        let state = AppState::new(Store::open(t.path().join("donnees")).unwrap(), "j");
        let mut a = Atelier::ouvrir(state.clone(), &d).unwrap();
        let info = state.store().project(&a.projet).unwrap();
        assert_eq!(info.name, "Essai : jauge");
        assert_eq!(info.workdir.as_deref(), d.to_str());
        let room = state.room(&a.projet).unwrap();
        let lue = |id: &str| room.read(|doc| cartes::lire(doc, id).unwrap());
        // Le banc tient l'autre bout des sujets.
        let banc = lue(&a.banc);
        assert!(banc.manifeste.publie_sujet("compteur/regler"));
        assert!(banc.manifeste.ecoute_sujet("compteur/valeur"));
        assert!(banc.code.js.starts_with(
            r#"const SUJETS = {"ecoute":["compteur/regler"],"publie":["compteur/valeur"]};"#
        ));
        assert!(banc.code.html.contains('<') && banc.code.css.contains('{'));
        // À côté de la carte, sans la toucher.
        let place = |id: &str| room.read(|doc| ops::element_info(doc, id).unwrap());
        let (c, b) = (place(&a.carte), place(&a.banc));
        assert_eq!((c.x, b.x, b.y), (0.0, c.w + 40.0, 0.0));
        assert_eq!((b.w, b.h), BANC);
        assert_eq!(a.suivre(), None, "rien n'a changé");

        ecrire(&d, "carte.html", "<p>neuf</p>");
        changer(&d, |v| {
            v["largeur"] = json!(500);
            v["manifeste"] = json!({ "publie": ["autre"] });
        });
        assert_eq!(a.suivre(), Some(Ok(())));
        assert_eq!(a.suivre(), None);
        assert_eq!(lue(&a.carte).code.html, "<p>neuf</p>");
        assert!(lue(&a.carte).manifeste.publie_sujet("autre"));
        assert!(lue(&a.banc).manifeste.ecoute_sujet("autre"));
        let largeur = room.read(|doc| ops::element_info(doc, &a.carte).unwrap().w);
        assert_eq!(largeur, 500.0);

        // Une faute laisse la carte en place, et se lit sur le banc.
        ecrire(&d, "modele.json", "{");
        assert!(a.suivre().unwrap().is_err());
        assert_eq!(a.suivre(), None, "dite une fois");
        assert_eq!(lue(&a.carte).code.html, "<p>neuf</p>");
        let erreur = lue(&a.banc).etat["erreur"].clone();
        assert!(
            erreur
                .as_str()
                .unwrap()
                .starts_with("modele.json illisible")
        );
        ecrire(&d, "modele.json", r#"{"id":"b","nom":"B","version":2}"#);
        assert_eq!(a.suivre(), Some(Ok(())));
        assert!(lue(&a.banc).etat.get("erreur").is_none());
    }

    #[test]
    fn le_banc_a_ses_textes_anglais() {
        let (code, manifeste) = banc(&Manifest::default());
        let textes = &manifeste.textes["en"];
        assert!(!textes.is_empty());
        for cle in textes.keys() {
            let ici = code.html.contains(cle) || code.js.contains(cle);
            assert!(ici, "{cle} n'est plus dans le banc");
        }
    }
}
