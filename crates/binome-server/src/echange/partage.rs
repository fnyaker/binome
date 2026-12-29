//! Des cartes, des canevas, des flux et des rôles dans un fichier, d'un projet
//! ou d'une personne à l'autre (voir `docs/partage.md` § 2) : du JSON lisible.
//!
//! Rien ne s'écrase : ce qui est déjà là à l'identique est sauté, ce qui porte
//! le même nom arrive sous un autre.

use binome_core::modeles::{Modele, Niveau, identifiant};
use binome_core::{Actor, modeles, new_id, projets};
use binome_flux::{Flux, livres};
use binome_langue::tr;
use binome_store::roles::{self, Role};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::projet::Ecarts;
use crate::AppState;
use crate::cartes::outils::carte_ou_erreur;
use crate::modeles::ranger;
use crate::room::Room;

pub(super) const GENRE: &str = "partage";
pub(super) const VERSION: u64 = 1;
/// Un fichier fait autant de modèles et de rôles, au plus.
const MAX_OBJETS: usize = 200;

/// Ce que l'humain a choisi de partager.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Choix {
    /// Le projet d'où viennent les modèles, les cartes et les flux.
    pub projet: Option<String>,
    modeles: Vec<Reference>,
    /// Des cartes du canevas.
    cartes: Vec<String>,
    /// Des flux du projet.
    flux: Vec<String>,
    roles: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Reference {
    niveau: Niveau,
    id: String,
}

pub(super) fn fichier(modeles: &[Modele], roles: &[Role]) -> Value {
    json!({ "binome": GENRE, "version": VERSION, "modeles": modeles, "roles": roles })
}

/// Le fichier à partager, pas encore masqué.
pub(super) fn composer(
    room: Option<&Room>,
    tous_les_roles: &[Role],
    c: &Choix,
) -> Result<Value, String> {
    let mut choisis: Vec<Modele> = Vec::new();
    if let Some(room) = room {
        let tous = room.tous_les_modeles();
        for r in &c.modeles {
            let (_, m) = tous
                .iter()
                .find(|(n, m)| *n == r.niveau && m.id == r.id)
                .ok_or_else(|| tr!("Modèle introuvable : « {} ».", r.id))?;
            choisis.push(m.clone());
        }
        for id in &c.cartes {
            choisis.push(de_carte(room, id)?);
        }
        for id in &c.flux {
            let mut flux = room.fiche_flux(id)?.flux;
            livres::detacher(&mut flux);
            let id = identifiant(&flux.nom);
            let titre = (id.as_str(), flux.nom.as_str(), flux.description.as_str());
            choisis.push(Modele::de_flux(titre, 1, flux.json()));
        }
        // Un canevas emporte les cartes faites maison dont il se sert. Dans le
        // même ordre que quand on le pose : celles du projet passent avant.
        let siennes: Vec<Modele> = tous
            .iter()
            .rev()
            .filter(|(n, m)| {
                ![Niveau::Livre, Niveau::Plugin].contains(n)
                    && choisis
                        .iter()
                        .filter_map(|x| x.canevas.as_ref())
                        .any(|c| projets::emploie(c, &m.id))
            })
            .map(|(_, m)| m.clone())
            .collect();
        for m in siennes {
            if !choisis.iter().any(|x| x.id == m.id) {
                choisis.insert(0, m);
            }
        }
    }
    let roles: Vec<Role> = tous_les_roles
        .iter()
        .filter(|r| c.roles.contains(&r.id))
        .cloned()
        .collect();
    if choisis.is_empty() && roles.is_empty() {
        return Err(tr!("Choisis au moins une chose à partager.").into());
    }
    Ok(fichier(&choisis, &roles))
}

/// Une carte du canevas telle qu'un modèle la garderait, sans son état.
fn de_carte(room: &Room, id: &str) -> Result<Modele, String> {
    let carte = carte_ou_erreur(room, id)?;
    let nom = match carte.element.text.trim() {
        t if identifiant(t).is_empty() => tr!("Carte"),
        t => t,
    };
    let nom: String = nom.chars().take(projets::MAX_NOM).collect();
    let (lien, valeurs) = room.read(|d| (modeles::lien(d, id), modeles::valeurs(d, id)));
    let origine = lien.and_then(|l| {
        let tous = room.modeles();
        let m = tous
            .into_iter()
            .find(|(n, m)| *n == l.niveau && m.id == l.id);
        m.map(|(_, m)| m)
    });
    let ids = identifiant(&nom);
    Ok(Modele::de_carte(
        &carte,
        &valeurs,
        origine.as_ref(),
        (&ids, &nom, ""),
        1,
    ))
}

// --- Lire et ranger -------------------------------------------------------------

/// Ouvrir un fichier partagé, puis en garder tout ou partie.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Demande {
    /// Le projet qui reçoit les modèles de niveau « projet ».
    #[serde(default)]
    pub projet: Option<String>,
    #[serde(default = "du_projet")]
    pub niveau: Niveau,
    pub fichier: Value,
    /// Absent : on regarde seulement ce que contient le fichier. Sinon, ce
    /// qu'on garde (les clés de l'aperçu).
    #[serde(default)]
    pub garder: Option<Vec<String>>,
}

fn du_projet() -> Niveau {
    Niveau::Projet
}

/// Un objet du fichier, pour l'aperçu.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Objet {
    cle: String,
    genre: &'static str,
    nom: String,
    description: String,
    /// Les sites que la carte demandera.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reseau: Vec<String>,
    /// `identique` : déjà ici ; `nom` : un autre porte ce nom, celui-ci en
    /// prendra un autre.
    #[serde(skip_serializing_if = "Option::is_none")]
    deja: Option<&'static str>,
}

/// Le contenu d'un fichier, relu et vérifié.
#[derive(Debug, Default)]
pub(super) struct Contenu {
    pub modeles: Vec<Modele>,
    pub roles: Vec<Role>,
}

pub(super) fn lire(v: &Value) -> Result<(Contenu, Vec<String>), String> {
    match v["binome"].as_str() {
        Some(GENRE) => {}
        Some(super::projet::GENRE) => {
            return Err(tr!("Ce fichier est un projet : importe-le depuis l'accueil.").into());
        }
        _ => return Err(tr!("Ce fichier n'a pas été partagé par Binome.").into()),
    }
    super::verifier_version(v, VERSION)?;
    let mut ecarts = Ecarts::default();
    let mut c = Contenu::default();
    let liste = |cle: &str| v[cle].as_array().map(Vec::as_slice).unwrap_or_default();
    if liste("modeles").len() + liste("roles").len() > MAX_OBJETS {
        return Err(tr!(
            "Un fichier partagé contient {MAX_OBJETS} objets au plus."
        ));
    }
    let nom = |v: &Value, cle: &str| -> String {
        v[cle]
            .as_str()
            .unwrap_or(tr!("sans nom"))
            .chars()
            .take(60)
            .collect()
    };
    for brut in liste("modeles") {
        let lu = Modele::lire(brut).and_then(|m| match &m.flux {
            // Relu comme un flux, pas seulement comme du JSON.
            Some(f) => Flux::lire(f).map(|_| m),
            None => Ok(m),
        });
        match lu {
            Ok(m) if c.modeles.iter().any(|x| x.id == m.id) => {
                ecarts.dire(tr!("« {} » : un autre a le même nom", m.nom));
            }
            Ok(m) => c.modeles.push(m),
            Err(e) => ecarts.dire(format!("« {} » : {e}", nom(brut, "nom"))),
        }
    }
    for brut in liste("roles") {
        let lu = serde_json::from_value::<Role>(brut.clone()).map_err(|e| e.to_string());
        let lu = lu.and_then(|r| {
            let mut tous = c.roles.clone();
            tous.push(r);
            roles::validate(&tous).map(|()| tous)
        });
        match lu {
            Ok(tous) => c.roles = tous,
            Err(e) => ecarts.dire(tr!("Rôle « {} » : {e}", nom(brut, "name"))),
        }
    }
    Ok((c, ecarts.rendre()))
}

fn genre(m: &Modele) -> &'static str {
    match (&m.flux, &m.canevas) {
        (Some(_), _) => "flux",
        (_, Some(_)) => "canevas",
        _ => "carte",
    }
}

/// Les mêmes choses, version à part : elle compte les copies d'ici.
fn pareil(a: &Modele, b: &Modele) -> bool {
    *a == Modele {
        version: a.version,
        ..b.clone()
    }
}

fn pareil_role(a: &Role, b: &Role) -> bool {
    *a == Role {
        id: a.id.clone(),
        ..b.clone()
    }
}

/// Ce que contient un fichier, et ce qui en est déjà ici.
pub(super) fn apercu(c: &Contenu, ici: &[Modele], roles_ici: &[Role]) -> Vec<Objet> {
    let deja = |pareil: bool, pris: bool| match (pareil, pris) {
        (true, _) => Some("identique"),
        (_, true) => Some("nom"),
        _ => None,
    };
    let modeles = c.modeles.iter().map(|m| Objet {
        cle: format!("modele:{}", m.id),
        genre: genre(m),
        nom: m.nom.clone(),
        description: m.description.clone(),
        reseau: m
            .manifeste(
                &modeles::verifier(&m.parametres, &Default::default(), &Default::default())
                    .unwrap_or_default(),
            )
            .map(|x| x.reseau)
            .unwrap_or_default(),
        deja: deja(
            ici.iter().any(|x| pareil(x, m)),
            ici.iter().any(|x| x.id == m.id),
        ),
    });
    let roles = c.roles.iter().map(|r| Objet {
        cle: format!("role:{}", r.id),
        genre: "role",
        nom: r.name.clone(),
        description: r.prompt.chars().take(200).collect(),
        reseau: Vec::new(),
        deja: deja(
            roles_ici.iter().any(|x| pareil_role(x, r)),
            roles::nomme(roles_ici, &r.name).is_some(),
        ),
    });
    modeles.chain(roles).collect()
}

/// Un nom libre : « Météo », puis « Météo 2 »… `None` : aucun des 99 premiers.
fn libre(nom: &str, max: usize, pris: impl Fn(&str) -> bool) -> Option<String> {
    (1..100)
        .map(|n| match n {
            1 => nom.to_string(),
            n => {
                let suffixe = format!(" {n}");
                let place = max.saturating_sub(suffixe.len());
                let debut: String = nom.chars().take(place).collect();
                format!("{}{suffixe}", debut.trim_end())
            }
        })
        .find(|essai| !pris(essai))
}

/// Prépare les modèles à ranger : ceux qu'on garde et qu'on n'a pas, sous un
/// nom libre.
pub(super) fn neufs(c: Vec<Modele>, ici: &[Modele]) -> Result<Vec<Modele>, String> {
    let mut noms: Vec<(String, String)> = Vec::new();
    let mut out: Vec<Modele> = Vec::new();
    // Les canevas après leurs cartes : ils suivent leurs nouveaux ids.
    let (canevas, simples): (Vec<_>, Vec<_>) = c.into_iter().partition(|m| m.canevas.is_some());
    for mut m in simples.into_iter().chain(canevas) {
        if let Some(contenu) = &mut m.canevas {
            let vieux: Vec<_> = noms.iter().map(|(v, n)| (v.as_str(), n.clone())).collect();
            projets::renommer(contenu, &vieux);
        }
        if ici.iter().any(|x| pareil(x, &m)) {
            continue;
        }
        let pris = |id: &str| ici.iter().chain(&out).any(|x| x.id == id);
        let vieux = m.id.clone();
        if pris(&m.id) {
            let nom = libre(&m.nom, projets::MAX_NOM, |n| pris(&identifiant(n)))
                .ok_or_else(|| tr!("Trop de modèles s'appellent « {} ».", m.nom))?;
            m.id = identifiant(&nom);
            if let Some(f) = &mut m.flux {
                f["nom"] = json!(nom);
            }
            m.nom = nom;
            noms.push((vieux, m.id.clone()));
        }
        m.version = 1;
        out.push(m);
    }
    Ok(out)
}

pub(super) fn neufs_roles(c: Vec<Role>, ici: &[Role]) -> Result<Vec<Role>, String> {
    let mut tous = ici.to_vec();
    for mut r in c {
        if tous.iter().any(|x| pareil_role(x, &r)) {
            continue;
        }
        r.name = libre(r.name.trim(), roles::MAX_NOM, |n| {
            roles::nomme(&tous, n).is_some()
        })
        .ok_or_else(|| tr!("Trop de rôles s'appellent « {} ».", r.name))?;
        r.id = new_id();
        tous.push(r);
    }
    roles::validate(&tous)?;
    Ok(tous.split_off(ici.len()))
}

/// Garde ce que l'humain a choisi. Tout est vérifié avant d'écrire.
pub(super) fn garder(
    s: &AppState,
    room: Option<&Room>,
    actor: &Actor,
    niveau: Niveau,
    mut c: Contenu,
    cles: &[String],
) -> Result<Vec<String>, String> {
    c.modeles
        .retain(|m| cles.contains(&format!("modele:{}", m.id)));
    c.roles.retain(|r| cles.contains(&format!("role:{}", r.id)));
    let ici = room.map_or_else(
        || communs(s),
        |r| r.tous_les_modeles().into_iter().map(|(_, m)| m).collect(),
    );
    let reglages = s.store().settings().map_err(|e| e.to_string())?;
    let modeles = neufs(c.modeles, &ici)?;
    let roles = neufs_roles(c.roles, &reglages.roles)?;
    let mut poses: Vec<String> = Vec::new();
    for m in modeles {
        let nom = m.nom.clone();
        match (niveau, room) {
            (Niveau::Projet, Some(room)) => ranger(room, actor, niveau, m).map(|_| ())?,
            (Niveau::Commun, _) => s
                .store()
                .enregistrer_modele(&m)
                .map_err(|e| e.to_string())?,
            _ => return Err(tr!("Choisis où garder ces modèles.").into()),
        }
        poses.push(nom);
    }
    if !roles.is_empty() {
        poses.extend(roles.iter().map(|r| r.name.clone()));
        super::ajouter_roles(s, roles)?;
    }
    Ok(poses)
}

/// Les modèles que voient tous les projets.
pub(super) fn communs(s: &AppState) -> Vec<Modele> {
    let livres = modeles::livres().iter().cloned();
    livres.chain(s.store().modeles_communs()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carte(id: &str, html: &str) -> Modele {
        Modele::lire(&json!({ "id": id, "nom": id, "version": 3, "html": html })).unwrap()
    }

    fn role(id: &str, nom: &str, prompt: &str) -> Role {
        serde_json::from_value(json!({ "id": id, "name": nom, "prompt": prompt })).unwrap()
    }

    fn flux() -> Value {
        json!({ "nom": "Tri", "noeuds": [{ "nom": "Départ", "sorte": "depart" }] })
    }

    #[test]
    fn a_shared_file_is_read_and_checked() {
        let v = json!({ "binome": "partage", "version": 1,
            "modeles": [
                { "id": "meteo", "nom": "Météo", "version": 2, "html": "<p>" },
                { "id": "meteo", "nom": "Double", "version": 1 },
                { "id": "Mauvais id", "nom": "Cassé", "version": 1 },
                { "id": "tri", "nom": "Tri", "version": 1, "flux": flux() },
                { "id": "faux", "nom": "Faux flux", "version": 1, "flux": { "nom": "x", "noeuds": 3 } },
                { "id": "reseau", "nom": "Net", "version": 1, "manifeste": { "reseau": ["ftp://x"] } }
            ],
            "roles": [{ "id": "r", "name": "Chef" }, { "id": "s", "name": "chef" }, 3] });
        let (c, ecarts) = lire(&v).unwrap();
        let ids: Vec<_> = c.modeles.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["meteo", "tri"]);
        assert_eq!(c.roles.len(), 1);
        assert_eq!(ecarts.len(), 6, "{ecarts:?}");
        assert!(ecarts[0].contains("« Double »"));
        assert!(ecarts[5].contains("Rôle « sans nom »"));
    }

    #[test]
    fn another_file_is_named() {
        let e = |v: Value| lire(&v).unwrap_err();
        assert!(e(json!({})).contains("pas été partagé"));
        assert!(e(json!({ "binome": "projet", "version": 1 })).contains("depuis l'accueil"));
        assert!(e(json!({ "binome": "partage", "version": 2 })).contains("plus récente"));
        assert!(e(json!({ "binome": "partage" })).contains("version"));
        let trop = vec![json!({}); MAX_OBJETS + 1];
        assert!(
            e(json!({ "binome": "partage", "version": 1, "modeles": trop })).contains("au plus")
        );
    }

    #[test]
    fn a_shared_file_has_a_bounded_number_of_things() {
        let avec = |modeles: usize, roles: usize| {
            lire(&json!({ "binome": "partage", "version": 1,
                "modeles": vec![json!({}); modeles], "roles": vec![json!({}); roles] }))
        };
        assert!(avec(150, 50).is_ok());
        assert_eq!(
            avec(150, 51).unwrap_err(),
            "Un fichier partagé contient 200 objets au plus."
        );
    }

    #[test]
    fn nothing_here_is_overwritten() {
        let ici = [carte("meteo", "<p>"), carte("meteo-2", "x")];
        assert_eq!(neufs(vec![carte("meteo", "<p>")], &ici).unwrap(), []);
        // La version compte les copies de là-bas : elle ne distingue rien.
        let mut autre = carte("meteo", "<p>");
        autre.version = 9;
        assert_eq!(neufs(vec![autre], &ici).unwrap(), []);
        let mut autre = carte("meteo", "<b>");
        autre.nom = "Météo".into();
        let pose = neufs(vec![autre], &ici).unwrap();
        assert_eq!(
            (pose[0].id.as_str(), pose[0].nom.as_str()),
            ("meteo-3", "Météo 3")
        );
        assert_eq!(pose[0].version, 1);
        // Un flux renommé l'est aussi dedans.
        let f = |d: &str| {
            let mut f = flux();
            f["description"] = json!(d);
            Modele::lire(
                &json!({ "id": "tri", "nom": "Tri", "version": 1, "description": d, "flux": f }),
            )
            .unwrap()
        };
        let pose = neufs(vec![f("b")], &[f("a")]).unwrap();
        assert_eq!(pose[0].flux.as_ref().unwrap()["nom"], "Tri 2");
    }

    #[test]
    fn a_canvas_follows_its_renamed_cards() {
        let canevas = Modele::lire(&json!({ "id": "bord", "nom": "Bord", "version": 1,
            "canevas": { "cartes": [{ "modele": "meteo", "titre": "T" }] } }))
        .unwrap();
        // Le canevas est avant sa carte dans le fichier.
        let pose = neufs(
            vec![canevas, carte("meteo", "<b>")],
            &[carte("meteo", "<p>")],
        )
        .unwrap();
        assert_eq!(pose[0].id, "meteo-2");
        assert_eq!(
            pose[1].canevas.as_ref().unwrap().cartes[0].modele,
            "meteo-2"
        );
    }

    #[test]
    fn roles_keep_apart_too() {
        let ici = [role("a", "Chef", "x")];
        assert_eq!(neufs_roles(vec![role("z", "Chef", "x")], &ici).unwrap(), []);
        let pose = neufs_roles(vec![role("a", "chef", "y")], &ici).unwrap();
        assert_eq!(pose[0].name, "chef 2");
        assert_ne!(pose[0].id, "a");
        let pleine: Vec<Role> = (0..roles::MAX_ROLES)
            .map(|i| role(&i.to_string(), &format!("r{i}"), ""))
            .collect();
        assert!(
            neufs_roles(vec![role("a", "n", "")], &pleine)
                .unwrap_err()
                .contains("au plus")
        );
    }

    #[test]
    fn a_free_name_stays_short() {
        assert_eq!(libre("a", 60, |_| false).as_deref(), Some("a"));
        let long = "n".repeat(60);
        let n = libre(&long, 60, |x| x == long).unwrap();
        assert_eq!(n, format!("{} 2", "n".repeat(58)));
        assert_eq!(libre("a", 60, |_| true), None);
    }

    #[test]
    fn the_preview_says_what_is_already_here() {
        let mut net = carte("net", "");
        net.manifeste = json!({ "reseau": ["https://a.fr"] });
        let c = Contenu {
            modeles: vec![carte("a", "1"), carte("b", "2"), net],
            roles: vec![role("r", "Chef", "x"), role("s", "Autre", "")],
        };
        let v = apercu(
            &c,
            &[carte("a", "1"), carte("b", "9")],
            &[role("q", "chef", "y")],
        );
        let deja: Vec<_> = v
            .iter()
            .map(|o| (o.cle.as_str(), o.genre, o.deja))
            .collect();
        assert_eq!(
            deja,
            [
                ("modele:a", "carte", Some("identique")),
                ("modele:b", "carte", Some("nom")),
                ("modele:net", "carte", None),
                ("role:r", "role", Some("nom")),
                ("role:s", "role", None),
            ]
        );
        assert_eq!(v[2].reseau, ["https://a.fr"]);
        let lu = |v: Value| genre(&Modele::lire(&v).unwrap());
        let de = |cle: &str, contenu: Value| json!({ "id": "a", "nom": "A", "version": 1, cle: contenu });
        assert_eq!(lu(de("flux", flux())), "flux");
        assert_eq!(lu(de("canevas", json!({ "cartes": [] }))), "canevas");
    }
}
