//! Garder un projet comme modèle : ses notes, ses cartes et ses sous-canevas ;
//! et ses flux ;
//! ni messages, ni fichiers, ni réglages, ni droits accordés.

use loro::LoroDoc;
use serde_json::{Map, Value, json};

use super::{
    MAX_DESCRIPTION, MAX_NOM, ModeleDeProjet, OptionDeProjet, doc::sous_canevas, essais, meme_nom,
};
use crate::cartes::{self, Carte};
use crate::modeles::{
    self, CadreDeModele, CarteDeModele, Contenu, Lien, Modele, Niveau, SousCanevas, empreinte,
    fusionner, identifiant, reprendre, verifier,
};
use crate::places;
use crate::schema::{ROOT_CANVAS, kind};

/// Comment s'appelle le modèle qu'on fait d'un projet.
pub struct Titre<'a> {
    pub id: &'a str,
    pub nom: &'a str,
    pub description: &'a str,
    pub version: u32,
}

/// Fait d'un projet un modèle : chaque sous-canevas du premier niveau devient
/// une option cochée ; dans un cadre, il y reste. `modeles` : ceux que voit le projet ; `flux` : les
/// siens, une option à cocher chacun ; `etat` : garde aussi l'état des cartes
/// (tâches, lignes).
pub fn capturer(
    doc: &LoroDoc,
    modeles: &[(Niveau, Modele)],
    flux: Vec<Modele>,
    titre: &Titre,
    etat: bool,
) -> Result<ModeleDeProjet, String> {
    let mut c = Capture {
        doc,
        modeles,
        etat,
        siens: Vec::new(),
        vus: Vec::new(),
    };
    let mut contenu = c.contenu(ROOT_CANVAS, None);
    let mut options: Vec<OptionDeProjet> = Vec::new();
    for s in std::mem::take(&mut contenu.canevas) {
        let base = ou(identifiant(&s.nom), "canevas");
        options.push(OptionDeProjet {
            id: libre(&base, "-", |id| !options.iter().any(|o| o.id == id)),
            nom: s.nom.chars().take(MAX_NOM).collect(),
            description: String::new(),
            coche: true,
            contenu: Contenu {
                canevas: vec![s],
                ..Default::default()
            },
            agents: Vec::new(),
            flux: Vec::new(),
            reglages: Default::default(),
            options: Vec::new(),
        });
    }
    for mut f in flux {
        f.id = libre(&f.id, "-", |id| !c.siens.iter().any(|x| x.id == id));
        let base = format!("flux-{}", f.id);
        options.push(OptionDeProjet {
            id: libre(&base, "-", |id| !options.iter().any(|o| o.id == id)),
            nom: format!("Flux « {} »", f.nom)
                .chars()
                .take(MAX_NOM)
                .collect(),
            description: f.description.chars().take(MAX_DESCRIPTION).collect(),
            coche: false,
            contenu: Contenu::default(),
            agents: Vec::new(),
            flux: vec![f.id.clone()],
            reglages: Default::default(),
            options: Vec::new(),
        });
        c.siens.push(f);
    }
    let m = ModeleDeProjet {
        id: titre.id.into(),
        nom: titre.nom.into(),
        version: titre.version,
        description: titre.description.into(),
        contenu,
        options,
        modeles: c.siens,
    };
    // Relu comme il le sera à la prochaine ouverture.
    ModeleDeProjet::lire(&json!(m))
}

fn ou(texte: String, sinon: &str) -> String {
    if texte.is_empty() {
        sinon.into()
    } else {
        texte
    }
}

/// `base`, sinon `base-2`, `base-3`… : le premier de libre.
fn libre(base: &str, entre: &str, est_libre: impl Fn(&str) -> bool) -> String {
    essais(base, entre)
        .find(|nom| est_libre(nom))
        .unwrap_or_else(|| base.into())
}

struct Capture<'a> {
    doc: &'a LoroDoc,
    modeles: &'a [(Niveau, Modele)],
    etat: bool,
    /// Les cartes faites maison rencontrées.
    siens: Vec<Modele>,
    /// Les sous-canevas déjà rencontrés.
    vus: Vec<String>,
}

impl Capture<'_> {
    /// Le contenu d'un canevas hors de ses cadres, ou celui d'un de ses cadres.
    fn contenu(&mut self, id: &str, cadre: Option<&str>) -> Contenu {
        let mut c = Contenu::default();
        for e in places::elements_in_reading_order(self.doc, id) {
            if e.cadre.as_deref() != cadre {
                continue;
            }
            let texte = e.text.trim();
            match (e.kind.as_str(), &e.target) {
                (kind::NOTE, _) if !texte.is_empty() => c.notes.push(texte.into()),
                (kind::CARTE, _) => c.cartes.extend(self.carte(&e.id)),
                (kind::PORTAL, Some(cible)) if !self.vus.contains(cible) => {
                    self.vus.push(cible.clone());
                    // Un portail vers un canevas d'ailleurs n'est pas un contenu.
                    if let Some((cible, nom)) = sous_canevas(self.doc, id, cible) {
                        let nom = ou(nom.trim().into(), "Canevas");
                        // Deux sous-canevas du même nom n'en feraient qu'un.
                        let nom = libre(&nom, " ", |n| {
                            !c.canevas.iter().any(|s| meme_nom(&s.nom, n))
                        });
                        let contenu = self.contenu(&cible, None);
                        c.canevas.push(SousCanevas { nom, contenu });
                    }
                }
                (kind::CADRE, _) => c.cadres.push(CadreDeModele {
                    titre: texte.into(),
                    plie: e.plie,
                    contenu: self.contenu(id, Some(&e.id)),
                }),
                _ => {}
            }
        }
        c
    }

    fn carte(&mut self, id: &str) -> Option<CarteDeModele> {
        let mut carte = cartes::lire(self.doc, id).ok()?;
        // La question d'un flux ne vaut que pour son exécution.
        if carte.manifeste.demande_flux.is_some() {
            return None;
        }
        // Les éléments de ce projet n'existent pas dans un autre.
        carte.manifeste.lit.clear();
        carte.manifeste.modifie.clear();
        let valeurs = modeles::valeurs(self.doc, id);
        let lien = modeles::lien(self.doc, id);
        let origine = lien.and_then(|l| {
            let m = self
                .modeles
                .iter()
                .find(|(n, m)| *n == l.niveau && m.id == l.id)?;
            Some((l, m))
        });
        let (modele, parametres) = match origine {
            Some((lien, (niveau, m))) if intacte(&carte, &lien, m, &valeurs) => {
                let id = match niveau {
                    Niveau::Livre => m.id.clone(),
                    _ => self.garder(m.clone()),
                };
                (id, regles(m, &valeurs))
            }
            autre => (
                self.garder(fait_maison(&carte, &valeurs, autre.map(|(_, (_, m))| m))),
                Map::new(),
            ),
        };
        Some(CarteDeModele {
            modele,
            titre: carte.element.text.trim().into(),
            parametres,
            etat: if self.etat {
                carte.etat.clone().into_iter().collect()
            } else {
                Map::new()
            },
        })
    }

    /// Joint une carte faite maison au modèle, une seule fois ; rend son id.
    fn garder(&mut self, mut m: Modele) -> String {
        let la = self.siens.iter().find(|x| {
            **x == Modele {
                id: x.id.clone(),
                nom: x.nom.clone(),
                ..m.clone()
            }
        });
        if let Some(x) = la {
            return x.id.clone();
        }
        // Celui d'un plugin (`meteo:carte`) devient un modèle à soi (`carte`).
        let souche = m.id.rsplit(':').next().unwrap_or_default().to_string();
        m.id = libre(&souche, "-", |id| {
            !self.siens.iter().any(|x| x.id == id) && !modeles::livres().iter().any(|x| x.id == id)
        });
        self.siens.push(m);
        self.siens[self.siens.len() - 1].id.clone()
    }
}

/// La carte est encore celle de son modèle : même code qu'à la copie, et rien
/// d'ajouté à son manifeste.
fn intacte(carte: &Carte, lien: &Lien, m: &Modele, valeurs: &Map<String, Value>) -> bool {
    let attendu = m.manifeste(&reprendre(&m.parametres, valeurs));
    empreinte(&carte.code) == lien.empreinte && attendu.is_ok_and(|a| a == carte.manifeste)
}

/// Les valeurs qui ne sont pas celles du modèle.
fn regles(m: &Modele, valeurs: &Map<String, Value>) -> Map<String, Value> {
    // Mis en forme comme les valeurs d'une carte posée (les lignes ont un id).
    let defauts = verifier(&m.parametres, &Map::new(), &Map::new()).unwrap_or_default();
    reprendre(&m.parametres, valeurs)
        .into_iter()
        .filter(|(cle, v)| defauts.get(cle) != Some(v))
        .collect()
}

/// Un modèle fait d'une carte écrite ou changée dans le projet ; ses
/// paramètres gardent les valeurs de la carte.
fn fait_maison(carte: &Carte, valeurs: &Map<String, Value>, origine: Option<&Modele>) -> Modele {
    let nom: String = carte.element.text.trim().chars().take(MAX_NOM).collect();
    let nom = ou(nom, "Carte");
    let id = ou(identifiant(&nom), "carte");
    let valeurs = origine.map_or_else(Map::new, |m| reprendre(&m.parametres, valeurs));
    let mut neuf = Modele::de_carte(carte, &valeurs, origine, (&id, &nom, ""), 1);
    if let Some(m) = origine {
        // Ce que la carte a de plus dans son manifeste la suit.
        let ancien = m.manifeste(&valeurs).unwrap_or_default();
        neuf.manifeste = fusionner(&carte.manifeste.json(), &ancien.json(), &m.manifeste);
    }
    neuf
}
