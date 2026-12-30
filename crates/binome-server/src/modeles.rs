//! Les modèles de cartes et de canevas côté moteur (voir `docs/modeles.md`) :
//! les outils MCP `lister_modeles`, `lire_modele` et `enregistrer_modele`, la
//! part « modèle » de `creer_carte` et `modifier_carte`, et les routes de
//! l'interface.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use binome_core::cartes::Carte;
use binome_core::modeles::{self, Contenu, Lien, Modele, Niveau, Parametre, Sorte};
use binome_core::{Actor, ops};
use binome_langue::{dire, tr};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::cartes::api::{Refus, salle_et_carte};
use crate::cartes::outils::carte_ou_erreur;
use crate::chat::canvas::{avertir_recouvrement, place, resolve_canvas, whole};
use crate::chat::securite::ARCHIVED_TOOL_TEXT;
use crate::mcp::{num_arg, opt_text_arg, text_arg};
use crate::plugins::depot::Depot;
use crate::room::Room;

/// Le nom d'un modèle fait 60 caractères au plus, sa description 500.
const MAX_NOM: usize = 60;
const MAX_DESCRIPTION: usize = 500;

/// Les outils des modèles, avec le schéma de leurs arguments.
pub(crate) fn tool_list() -> Vec<Value> {
    vec![
        json!({
            "name": "lister_modeles",
            "description": tr!("Les modèles de cartes et de canevas disponibles (livrés avec Binome, communs à tous les projets, du projet) : id, version, description et paramètres. À regarder avant d'écrire une carte."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "lire_modele",
            "description": tr!("Un modèle : ses paramètres, comment s'en servir (l'état, les gestes) et, avec code, son HTML, son CSS et son JavaScript."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "modele": { "type": "string", "description": tr!("L'id du modèle (voir lister_modeles).") },
                    "code": { "type": "boolean", "description": tr!("Donne aussi le code (non par défaut).") }
                },
                "required": ["modele"]
            }
        }),
        json!({
            "name": "enregistrer_modele",
            "description": tr!("Garde une carte réussie comme modèle du projet, pour la réutiliser. Le même nom en fait une nouvelle version. Une carte venue d'un modèle garde ses paramètres."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "carte": { "type": "string", "description": tr!("L'id de la carte.") },
                    "nom": { "type": "string", "description": tr!("Le nom du modèle.") },
                    "description": { "type": "string", "description": tr!("À quoi il sert, en une phrase.") }
                },
                "required": ["carte", "nom"]
            }
        }),
    ]
}

/// Exécute l'outil de modèle `name`. `None` si ce n'en est pas un.
pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    let acteur = || room.chat().caller(agent_id).map(|(_, actor)| actor);
    Some(match name {
        "lister_modeles" => acteur().map(|_| decrire_liste(&room.modeles())),
        "lire_modele" => acteur().and_then(|_| lire_modele(room, args)),
        "enregistrer_modele" => acteur().and_then(|a| {
            let m = Demande {
                carte: text_arg(args, "carte")?.into(),
                nom: text_arg(args, "nom")?.into(),
                description: opt_text_arg(args, "description")?
                    .unwrap_or_default()
                    .into(),
                niveau: Niveau::Projet,
            };
            let m = garder(room, &a, &m)?;
            Ok(tr!(
                "Modèle {} enregistré dans le projet (version {}).",
                m.id,
                m.version
            ))
        }),
        _ => return None,
    })
}

impl Room {
    /// Les modèles de cartes et de canevas que ce projet voit.
    pub(crate) fn modeles(&self) -> Vec<(Niveau, Modele)> {
        let mut tous = self.tous_les_modeles();
        tous.retain(|(_, m)| m.flux.is_none());
        tous
    }

    /// Tous les modèles gardés, flux compris, et les cartes livrées.
    pub(crate) fn tous_les_modeles(&self) -> Vec<(Niveau, Modele)> {
        let niveau = |n: Niveau| move |m: Modele| (n, m);
        modeles::livres()
            .iter()
            .cloned()
            .map(niveau(Niveau::Livre))
            .chain(
                self.chat()
                    .project()
                    .map(|p| Depot::de(self.chat().store()).modeles(&p))
                    .unwrap_or_default(),
            )
            .chain(
                self.chat()
                    .store()
                    .modeles_communs()
                    .into_iter()
                    .map(niveau(Niveau::Commun)),
            )
            .chain(
                self.read(modeles::du_projet)
                    .into_iter()
                    .map(niveau(Niveau::Projet)),
            )
            .collect()
    }

    /// Le modèle d'où vient une carte, dans sa version d'aujourd'hui.
    fn modele_de(&self, lien: &Lien) -> Option<(Niveau, Modele)> {
        self.modeles()
            .into_iter()
            .find(|(n, m)| *n == lien.niveau && m.id == lien.id)
    }
}

fn introuvable(id: &str) -> String {
    tr!("Modèle introuvable : « {id} ». Utilise lister_modeles pour voir les modèles.")
}

fn trouver(room: &Room, id: &str) -> Result<(Niveau, Modele), String> {
    modeles::trouver(&room.modeles(), id.trim())
        .cloned()
        .ok_or_else(|| introuvable(id))
}

fn decrire_liste(liste: &[(Niveau, Modele)]) -> String {
    liste
        .iter()
        .map(|(n, m)| {
            let sorte = if m.canevas.is_some() {
                "canevas"
            } else {
                "carte"
            };
            let noms: Vec<&str> = m.parametres.iter().map(|p| p.nom.as_str()).collect();
            let parametres = if noms.is_empty() {
                String::new()
            } else {
                tr!(" Paramètres : {}.", noms.join(", "))
            };
            format!(
                "- {} ({sorte}, {}, version {}) : {}{parametres}",
                m.id,
                n.libelle(),
                m.version,
                if m.description.is_empty() {
                    &m.nom
                } else {
                    &m.description
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn sorte(p: &Parametre) -> String {
    match p.sorte {
        Sorte::Texte => tr!("texte").into(),
        Sorte::Nombre => tr!("nombre").into(),
        Sorte::Case => tr!("vrai ou faux").into(),
        Sorte::Choix => p
            .choix
            .iter()
            .map(|c| c.valeur.as_str())
            .collect::<Vec<_>>()
            .join(" | "),
        Sorte::Fichier => tr!("chemin de fichier").into(),
        Sorte::Sujet => tr!("sujet du bus").into(),
        Sorte::Agent => tr!("nom d'agent").into(),
        Sorte::Role => tr!("nom de rôle").into(),
        Sorte::Liste => tr!("liste").into(),
    }
}

fn decrire_parametres(parametres: &[Parametre], retrait: &str) -> String {
    let mut texte = String::new();
    for p in parametres {
        texte.push_str(&format!(
            "{retrait}- {} ({}) : {}",
            p.nom,
            sorte(p),
            p.libelle
        ));
        if let Some(d) = &p.defaut {
            texte.push_str(&tr!(", par défaut {d}"));
        }
        if !p.aide.is_empty() {
            texte.push_str(&format!(". {}", p.aide));
        }
        texte.push('\n');
        texte.push_str(&decrire_parametres(&p.champs, &format!("{retrait}  ")));
    }
    texte
}

fn lire_modele(room: &Room, args: &Value) -> Result<String, String> {
    let (niveau, m) = trouver(room, text_arg(args, "modele")?)?;
    let mut texte = tr!(
        "Modèle « {} » ({}, {}, version {}).\n",
        m.nom,
        m.id,
        niveau.libelle(),
        m.version
    );
    for t in [&m.description, &m.aide] {
        if !t.is_empty() {
            texte.push_str(&format!("{t}\n"));
        }
    }
    if let Some(c) = &m.canevas {
        texte.push_str(&tr!(
            "Pose avec creer_carte (modele, canevas) :\n{}",
            decrire_contenu(c, "")
        ));
        return Ok(texte);
    }
    if !m.parametres.is_empty() {
        texte.push_str(&tr!(
            "Paramètres :\n{}",
            decrire_parametres(&m.parametres, "")
        ));
    }
    if args["code"] == true {
        let mut manifeste = m.manifeste.clone();
        if let Some(langues) = binome_core::cartes::resumer_textes(&mut manifeste) {
            texte.push_str(&tr!("Textes traduits : {langues}\n"));
        }
        texte.push_str(&tr!(
            "Manifeste : {}\n--- html ---\n{}\n--- css ---\n{}\n--- js ---\n{}",
            manifeste,
            m.html,
            m.css,
            m.js
        ));
        if !m.rust.is_empty() {
            texte.push_str(&format!("\n--- rust ---\n{}", m.rust));
        }
        if !m.backend.is_empty() {
            texte.push_str(&format!("\n--- backend ---\n{}", m.backend));
        }
    }
    Ok(texte)
}

pub(crate) fn decrire_contenu(c: &Contenu, retrait: &str) -> String {
    let mut texte = String::new();
    for n in &c.notes {
        texte.push_str(&tr!("{retrait}- note : {n}\n"));
    }
    for carte in &c.cartes {
        texte.push_str(&tr!(
            "{retrait}- carte « {} » ({})\n",
            carte.titre,
            carte.modele
        ));
    }
    for s in &c.canevas {
        texte.push_str(&tr!("{retrait}- sous-canevas « {} »\n", s.nom));
        texte.push_str(&decrire_contenu(&s.contenu, &format!("{retrait}  ")));
    }
    for cadre in &c.cadres {
        texte.push_str(&tr!("{retrait}- cadre « {} »\n", cadre.titre));
        texte.push_str(&decrire_contenu(&cadre.contenu, &format!("{retrait}  ")));
    }
    texte
}

/// L'argument `parametres` : un objet, ou rien.
fn parametres_arg(args: &Value) -> Result<Map<String, Value>, String> {
    match args.get("parametres") {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(m)) => Ok(m.clone()),
        Some(_) => {
            Err(tr!("Argument « parametres » invalide (objet {{ nom: valeur }} attendu).").into())
        }
    }
}

/// Où et comment poser une copie d'un modèle.
struct Pose<'a> {
    canevas: &'a str,
    place: (f64, f64),
    taille: (Option<f64>, Option<f64>),
    titre: Option<&'a str>,
    parametres: Map<String, Value>,
    createur: Option<&'a str>,
}

/// Pose un modèle (carte ou canevas) : les ids des éléments posés.
fn poser_modele(
    room: &Room,
    actor: &Actor,
    modele: &(Niveau, Modele),
    pose: &Pose,
) -> Result<Vec<String>, String> {
    let titre = pose
        .titre
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(&modele.1.nom);
    let tous = room.modeles();
    // Les refus de `creer_canevas` sont déjà des phrases : ils passent par ici.
    let mut refus = None;
    let r = if let Some(contenu) = &modele.1.canevas {
        if !pose.parametres.is_empty() {
            return Err(tr!("Un modèle de canevas n'a pas de paramètres.").into());
        }
        room.edit(actor, tr!("modèle de canevas posé"), |doc| {
            modeles::creer_canevas(doc, pose.canevas, pose.place, contenu, &tous, pose.createur)
                .map_err(|e| {
                    refus = Some(e.clone());
                    binome_core::CoreError::NotFound(e)
                })
        })
    } else {
        let copie = modeles::composer(modele, &pose.parametres)?;
        let (w, h) = pose.taille;
        let cadre = (
            pose.place.0,
            pose.place.1,
            w.unwrap_or(modele.1.largeur),
            h.unwrap_or(modele.1.hauteur),
        );
        room.edit(actor, tr!("carte créée d'après un modèle"), |doc| {
            modeles::creer_carte(doc, pose.canevas, cadre, titre, &copie, pose.createur)
                .map(|id| vec![id])
        })
    };
    r.map_err(|e| refus.unwrap_or_else(|| tr!("Création impossible : {e}")))
}

/// Note une idée dite à voix haute dans la carte Idées du projet : la première
/// trouvée, ou une nouvelle sur le canevas principal. Rend l'id de la carte.
pub(crate) fn noter_idee(
    room: &Room,
    actor: &Actor,
    texte: &str,
    brut: &str,
) -> Result<String, String> {
    if room.lecture_seule() || room.chat().is_archived() {
        return Err(dire(ARCHIVED_TOOL_TEXT).into());
    }
    const MODELE: &str = "idees";
    let existante = room.read(|doc| {
        ops::canvases(doc)
            .iter()
            .flat_map(|(id, ..)| ops::elements_of(doc, id))
            .find(|e| modeles::lien(doc, e).is_some_and(|l| l.id == MODELE))
    });
    let carte = match existante {
        Some(id) => id,
        None => {
            let modele = trouver(room, MODELE)?;
            let taille = (modele.1.largeur, modele.1.hauteur);
            let place =
                room.read(|doc| place(doc, binome_core::schema::ROOT_CANVAS, None, None, taille));
            let pose = Pose {
                canevas: binome_core::schema::ROOT_CANVAS,
                place,
                taille: (None, None),
                titre: None,
                parametres: Map::new(),
                createur: None,
            };
            poser_modele(room, actor, &modele, &pose)?.remove(0)
        }
    };
    let le = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let mut idee = json!({ "texte": texte, "tri": "nouvelle", "le": le });
    if brut != texte {
        idee["brut"] = json!(brut);
    }
    let cle = format!("idee:{}", binome_core::new_id());
    room.edit(actor, tr!("idée notée"), |doc| {
        binome_core::cartes::ecrire_etat(doc, &carte, &cle, Some(&idee))
    })
    .map_err(|e| tr!("Idée non notée : {e}"))?;
    Ok(carte)
}

/// La place que prend un modèle une fois posé.
fn encombrement(room: &Room, modele: &Modele) -> (f64, f64) {
    let tous: Vec<Modele> = room.modeles().into_iter().map(|(_, m)| m).collect();
    modele.taille(&tous)
}

/// Pose une carte de ce modèle à la première place libre du canevas principal ;
/// rend son id.
fn poser_au_principal(
    room: &Room,
    actor: &Actor,
    createur: Option<&str>,
    id: &str,
    titre: Option<&str>,
    parametres: Map<String, Value>,
) -> Result<String, String> {
    let modele = trouver(room, id)?;
    let canevas = binome_core::schema::ROOT_CANVAS;
    let taille = encombrement(room, &modele.1);
    let pose = Pose {
        canevas,
        place: room.read(|doc| place(doc, canevas, None, None, taille)),
        taille: (None, None),
        titre,
        parametres,
        createur,
    };
    poser_modele(room, actor, &modele, &pose)?
        .into_iter()
        .next()
        .ok_or_else(|| tr!("Le modèle « {id} » est vide."))
}

/// Pose une carte Aperçu de la recette `recette`.
pub(crate) fn poser_apercu(
    room: &Room,
    actor: &Actor,
    createur: Option<&str>,
    recette: &str,
) -> Result<(), String> {
    let parametres = Map::from_iter([("recette".to_string(), json!(recette))]);
    poser_au_principal(room, actor, createur, "apercu", None, parametres).map(|_| ())
}

/// Pose une carte de ce modèle avec cet état ; rend son id.
pub(crate) fn poser_rempli(
    room: &Room,
    actor: &Actor,
    id: &str,
    titre: &str,
    etat: &Map<String, Value>,
) -> Result<String, String> {
    if trouver(room, id)?.1.canevas.is_some() {
        return Err(tr!(
            "« {id} » est un modèle de canevas : il en faut un de carte."
        ));
    }
    let carte = poser_au_principal(room, actor, None, id, Some(titre), Map::new())?;
    room.edit(actor, tr!("état de la carte"), |doc| {
        etat.iter()
            .try_for_each(|(c, v)| binome_core::cartes::ecrire_etat(doc, &carte, c, Some(v)))
    })
    .map_err(|e| tr!("La carte n'a pas pu être remplie : {e}"))?;
    Ok(carte)
}

/// Pose la carte Navigateur au nom de l'agent, si le projet n'en a pas.
pub(crate) fn poser_navigateur(room: &Room, agent_id: &str) -> Result<(), String> {
    const MODELE: &str = "navigateur";
    let existe = room.read(|doc| {
        ops::canvases(doc)
            .iter()
            .flat_map(|(id, ..)| ops::elements_of(doc, id))
            .any(|e| binome_core::cartes::lire(doc, &e).is_ok_and(|c| c.manifeste.navigateur))
    });
    if existe {
        return Ok(());
    }
    let (_, actor) = room.chat().caller(agent_id)?;
    poser_au_principal(room, &actor, Some(agent_id), MODELE, None, Map::new()).map(|_| ())
}

/// `creer_carte` avec `modele`.
pub(crate) fn creer(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    if ["html", "css", "js", "rust", "backend", "manifeste"]
        .iter()
        .any(|c| args.get(*c).is_some_and(|v| !v.is_null()))
    {
        return Err(tr!("Avec modele, le code vient du modèle : règle parametres, puis adapte la carte avec modifier_carte.").into());
    }
    let actor = room.chat().caller(agent_id).map(|(_, a)| a)?;
    let modele = trouver(room, text_arg(args, "modele")?)?;
    let (x, y) = (num_arg(args, "x")?, num_arg(args, "y")?);
    let taille = (num_arg(args, "largeur")?, num_arg(args, "hauteur")?);
    crate::chat::canvas::check_size(taille.0)?;
    crate::chat::canvas::check_size(taille.1)?;
    let voulu = opt_text_arg(args, "canevas")?;
    let (w, h) = encombrement(room, &modele.1);
    let prise = (taille.0.unwrap_or(w), taille.1.unwrap_or(h));
    let (canevas, nom, place) = room.read(|doc| {
        let canevas = resolve_canvas(doc, voulu)?;
        let nom = ops::canvas_name(doc, &canevas).unwrap_or_default();
        let place = place(doc, &canevas, x, y, prise);
        Ok::<_, String>((canevas, nom, place))
    })?;
    let ids = poser_modele(
        room,
        &actor,
        &modele,
        &Pose {
            canevas: &canevas,
            place,
            taille,
            titre: opt_text_arg(args, "titre")?,
            parametres: parametres_arg(args)?,
            createur: Some(agent_id),
        },
    )?;
    let ou = tr!("sur « {nom} » en ({}, {})", whole(place.0), whole(place.1));
    if modele.1.canevas.is_some() {
        return Ok(tr!(
            "Modèle {} posé {ou} : {} éléments (voir lire_canevas).",
            modele.1.id,
            ids.len()
        ));
    }
    let mut texte = tr!(
        "Carte {} créée {ou} d'après le modèle {}.{}",
        ids[0],
        modele.1.id,
        room.read(|doc| avertir_recouvrement(doc, &ids[0]))
    );
    if !modele.1.aide.is_empty() {
        texte.push_str(&format!("\n{}", modele.1.aide));
    }
    Ok(texte)
}

/// Change les paramètres d'une carte, ou (`maj`) la passe à la version
/// d'aujourd'hui de son modèle : son code est alors remplacé.
pub(crate) fn regler_carte(
    room: &Room,
    actor: &Actor,
    id: &str,
    parametres: &Map<String, Value>,
    maj: bool,
) -> Result<String, String> {
    let lien = room.read(|doc| modeles::lien(doc, id)).ok_or(tr!(
        "Cette carte ne vient pas d'un modèle : elle n'a pas de paramètres."
    ))?;
    let modele = room.modele_de(&lien).ok_or_else(|| {
        tr!(
            "Le modèle « {} » n'existe plus : adapte le code de la carte.",
            lien.id
        )
    })?;
    if maj {
        room.cartes.annoncer(
            id,
            &tr!("modèle {}, version {}", modele.1.id, modele.1.version),
        );
    }
    let mut refus = None;
    let r = room.edit(actor, tr!("carte et son modèle"), |doc| {
        modeles::appliquer(doc, id, &modele, parametres, maj).map_err(|e| {
            refus = Some(e.clone());
            binome_core::CoreError::NotFound(e)
        })
    });
    // Un résumé que le changement n'a pas consommé ne sert pas plus tard.
    room.cartes.resume(id);
    r.map_err(|e| refus.unwrap_or_else(|| e.to_string()))?;
    Ok(if maj {
        tr!(
            "Carte {id} passée à la version {} du modèle {}.",
            modele.1.version,
            modele.1.id
        )
    } else {
        tr!("Carte {id} réglée.")
    })
}

/// Une carte qui se montre prend le code du plugin allumé ici, s'il a changé
/// depuis (`docs/plugins.md` § 7). Rien ne bouge si on a touché à son code, ou si
/// elle n'aurait plus les mêmes droits : l'humain décide alors.
pub(crate) fn suivre_le_plugin(room: &Room, id: &str) {
    if ouvert(room).is_err() {
        return;
    }
    let Some((lien, carte, valeurs)) = room.read(|doc| {
        let carte = binome_core::cartes::lire(doc, id).ok()?;
        let lien = modeles::intacte(doc, &carte).filter(|l| l.niveau == Niveau::Plugin)?;
        Some((lien, carte, modeles::valeurs(doc, id)))
    }) else {
        return;
    };
    let Some((_, m)) = room.modele_de(&lien) else {
        return;
    };
    if modeles::empreinte(&m.code()) != lien.empreinte
        && m.manifeste(&valeurs).is_ok_and(|n| n == carte.manifeste)
        && let Err(e) = regler_carte(room, &Actor::system(), id, &Map::new(), true)
    {
        tracing::warn!("carte pas mise à jour avec son plugin : {e}");
    }
}

/// La part « modèle » de `modifier_carte` ; `None` si rien ne la demande.
pub(crate) fn modifier(
    room: &Room,
    actor: &Actor,
    id: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    let maj = args["mettre_a_jour"] == true;
    let donnes = args.get("parametres").is_some_and(|v| !v.is_null());
    (maj || donnes)
        .then(|| parametres_arg(args).and_then(|p| regler_carte(room, actor, id, &p, maj)))
}

/// Ce que `lire_carte` dit du modèle d'une carte, et si son code est encore
/// celui du modèle.
pub(crate) fn decrire_carte(room: &Room, id: &str) -> Option<(String, bool)> {
    let (lien, valeurs) =
        room.read(|doc| Some((modeles::lien(doc, id)?, modeles::valeurs(doc, id))))?;
    let actuel = room.modele_de(&lien);
    let niveau = lien.niveau.libelle();
    let mut texte = if lien.modifiee {
        tr!(
            "Modèle : {} ({niveau}, version {}, code modifié)",
            lien.id,
            lien.version
        )
    } else {
        tr!("Modèle : {} ({niveau}, version {})", lien.id, lien.version)
    };
    let derniere = actuel
        .as_ref()
        .is_some_and(|(_, m)| m.version == lien.version);
    match &actuel {
        None => texte.push_str(tr!(", modèle effacé")),
        Some((_, m)) if !derniere => texte.push_str(&tr!(
            ", version {} disponible (modifier_carte avec mettre_a_jour, qui remplace le code)",
            m.version
        )),
        _ => {}
    }
    texte.push_str(&tr!("\nParamètres : {}\n", Value::Object(valeurs)));
    if let Some((_, m)) = actuel.as_ref().filter(|(_, m)| !m.aide.is_empty()) {
        texte.push_str(&tr!("Mode d'emploi : {}\n", m.aide));
    }
    Some((texte, derniere && !lien.modifiee))
}

/// Garder une carte comme modèle.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Demande {
    carte: String,
    nom: String,
    #[serde(default)]
    description: String,
    niveau: Niveau,
}

fn garder(room: &Room, actor: &Actor, d: &Demande) -> Result<Modele, String> {
    let nom = d.nom.trim();
    let id = modeles::identifiant(nom);
    if id.is_empty() || nom.chars().count() > MAX_NOM {
        return Err(tr!(
            "Donne au modèle un nom de {MAX_NOM} caractères au plus, avec une lettre ou un chiffre."
        ));
    }
    let description = d.description.trim();
    if description.chars().count() > MAX_DESCRIPTION {
        return Err(tr!(
            "La description fait {MAX_DESCRIPTION} caractères au plus."
        ));
    }
    let carte: Carte = carte_ou_erreur(room, &d.carte)?;
    let (lien, valeurs) = room.read(|doc| {
        (
            modeles::lien(doc, &d.carte),
            modeles::valeurs(doc, &d.carte),
        )
    });
    let origine = lien.and_then(|l| room.modele_de(&l)).map(|(_, m)| m);
    let avant = remplace(room, d.niveau, &id, false)?;
    let description = match (&avant, description) {
        (Some(m), "") => &m.description,
        _ => description,
    };
    let version = avant.as_ref().map_or(1, |m| m.version + 1);
    let modele = Modele::de_carte(
        &carte,
        &valeurs,
        origine.as_ref(),
        (&id, nom, description),
        version,
    );
    ranger(room, actor, d.niveau, modele)
}

/// Le modèle que celui-ci va remplacer. Une carte et un flux ne se remplacent
/// pas l'un l'autre.
pub(crate) fn remplace(
    room: &Room,
    niveau: Niveau,
    id: &str,
    flux: bool,
) -> Result<Option<Modele>, String> {
    let avant = room
        .tous_les_modeles()
        .into_iter()
        .find(|(n, m)| *n == niveau && m.id == id)
        .map(|(_, m)| m);
    match avant {
        Some(m) if m.flux.is_some() != flux => {
            let quoi = if flux { "carte" } else { "flux" };
            Err(tr!(
                "« {} » est déjà le nom d'un modèle de {quoi} : choisis-en un autre.",
                m.nom
            ))
        }
        avant => Ok(avant),
    }
}

/// Garde ce modèle dans le projet, ou pour tous.
pub(crate) fn ranger(
    room: &Room,
    actor: &Actor,
    niveau: Niveau,
    modele: Modele,
) -> Result<Modele, String> {
    // Relu comme il le sera à la prochaine ouverture.
    let modele = Modele::lire(&json!(modele))?;
    match niveau {
        Niveau::Livre => return Err(tr!("Les modèles livrés ne changent pas.").into()),
        Niveau::Plugin => return Err(tr!("Les modèles d'un plugin ne changent pas.").into()),
        Niveau::Commun => room
            .chat()
            .store()
            .enregistrer_modele(&modele)
            .map_err(|e| e.to_string()),
        Niveau::Projet => room
            .edit(actor, tr!("modèle enregistré"), |doc| {
                modeles::enregistrer(doc, &modele)
            })
            .map_err(|e| e.to_string()),
    }
    .map_err(|e| tr!("Enregistrement impossible : {e}"))?;
    Ok(modele)
}

// --- L'interface -------------------------------------------------------------

fn refus(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::BAD_REQUEST, texte.into())
}

pub(crate) use crate::acteur::humain;

pub(crate) fn ouvert(room: &Room) -> Result<(), Refus> {
    if room.lecture_seule() || room.chat().is_archived() {
        return Err(Refus(
            StatusCode::FORBIDDEN,
            dire(ARCHIVED_TOOL_TEXT).into(),
        ));
    }
    Ok(())
}

/// `GET /api/projects/{id}/modeles` : tous les modèles, sans leur code.
pub(crate) async fn lister(
    State(s): State<AppState>,
    Path(projet): Path<String>,
) -> Result<Json<Value>, Refus> {
    let room = s.room(&projet)?;
    let liste: Vec<Value> = room
        .modeles()
        .into_iter()
        .map(|(niveau, m)| {
            let (largeur, hauteur) = encombrement(&room, &m);
            json!({
                "niveau": niveau, "id": m.id, "nom": m.nom, "version": m.version,
                "description": m.description, "parametres": m.parametres,
                "canevas": m.canevas.is_some(), "largeur": largeur, "hauteur": hauteur,
            })
        })
        .collect();
    Ok(Json(json!(liste)))
}

/// `POST /api/projects/{id}/modeles` : garde une carte comme modèle.
pub(crate) async fn enregistrer(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Json(d): Json<Demande>,
) -> Result<Json<Value>, Refus> {
    let room = s.room(&projet)?;
    ouvert(&room)?;
    let m = garder(&room, &humain(), &d).map_err(refus)?;
    Ok(Json(json!({ "id": m.id, "version": m.version })))
}

fn exact(
    liste: Vec<(Niveau, Modele)>,
    niveau: Niveau,
    id: &str,
) -> Result<(Niveau, Modele), Refus> {
    liste
        .into_iter()
        .find(|(n, m)| *n == niveau && m.id == id)
        .ok_or_else(|| Refus(StatusCode::NOT_FOUND, tr!("Modèle introuvable : « {id} ».")))
}

/// `DELETE /api/projects/{id}/modeles/{niveau}/{modele}` : carte ou flux.
pub(crate) async fn effacer(
    State(s): State<AppState>,
    Path((projet, niveau, id)): Path<(String, Niveau, String)>,
) -> Result<StatusCode, Refus> {
    let room = s.room(&projet)?;
    ouvert(&room)?;
    exact(room.tous_les_modeles(), niveau, &id)?;
    match niveau {
        Niveau::Livre => return Err(refus(tr!("Les modèles livrés ne s'effacent pas."))),
        Niveau::Plugin => {
            return Err(refus(tr!(
                "Les modèles d'un plugin partent avec lui : éteins-le."
            )));
        }
        Niveau::Commun => s
            .store()
            .effacer_modele(&id)
            .map_err(|e| refus(e.to_string()))?,
        Niveau::Projet => room
            .edit(&humain(), tr!("modèle effacé"), |doc| {
                modeles::effacer(doc, &id)
            })
            .map_err(|e| refus(e.to_string()))?,
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct DemandePose {
    canevas: String,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    /// Le titre de la carte ; absent : le nom du modèle.
    titre: Option<String>,
    #[serde(default)]
    parametres: Map<String, Value>,
}

/// `POST …/modeles/{niveau}/{modele}/poser { canevas, x, y, titre?, parametres? }` :
/// l'humain pose une copie ; rend les ids des éléments posés.
pub(crate) async fn poser(
    State(s): State<AppState>,
    Path((projet, niveau, id)): Path<(String, Niveau, String)>,
    Json(d): Json<DemandePose>,
) -> Result<Json<Value>, Refus> {
    let room = s.room(&projet)?;
    ouvert(&room)?;
    let modele = exact(room.modeles(), niveau, &id)?;
    let pose = Pose {
        canevas: &d.canevas,
        place: (d.x, d.y),
        taille: (None, None),
        titre: d.titre.as_deref(),
        parametres: d.parametres,
        createur: None,
    };
    let choisis = pose.parametres.clone();
    let ids = poser_modele(&room, &humain(), &modele, &pose).map_err(refus)?;
    if let [carte] = &ids[..] {
        confier(&room, carte, &modele.1, &choisis);
    }
    Ok(Json(json!({ "elements": ids })))
}

/// Les fichiers que l'humain vient de choisir pour cette carte.
fn confier(room: &Room, carte: &str, modele: &Modele, envoyes: &Map<String, Value>) {
    let r = room.edit(&humain(), tr!("fichier confié à une carte"), |doc| {
        modeles::confier(doc, carte, modele, envoyes)
    });
    if let Err(e) = r {
        tracing::warn!("fichier non confié à la carte : {e}");
    }
}

#[derive(Deserialize)]
pub(crate) struct DemandeReglage {
    #[serde(default)]
    parametres: Map<String, Value>,
    /// Passe aussi la carte à la version d'aujourd'hui du modèle.
    #[serde(default)]
    maj: bool,
}

/// `POST …/cartes/{carte}/modele { parametres?, maj? }`.
pub(crate) async fn regler(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(d): Json<DemandeReglage>,
) -> Result<StatusCode, Refus> {
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    ouvert(&room)?;
    regler_carte(&room, &humain(), &carte, &d.parametres, d.maj).map_err(refus)?;
    let lien = room.read(|doc| modeles::lien(doc, &carte));
    if let Some((_, m)) = lien.and_then(|l| room.modele_de(&l)) {
        confier(&room, &carte, &m, &d.parametres);
    }
    Ok(StatusCode::NO_CONTENT)
}
