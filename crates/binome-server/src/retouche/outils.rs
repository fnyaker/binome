//! Les outils d'images des agents (docs/images.md § 6). Un agent lit et écrit
//! dans ses dossiers à lui ; un modèle qui n'est pas sur ce PC demande l'accord
//! de l'humain, à qui l'on montre ce qui part et où.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use binome_core::protocol::ApprovalKind;
use binome_images::{Format, MAX_OPERATIONS, lire_pile};
use binome_langue::tr;
use binome_store::modeles_image::ModeleImage;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::fichiers::{self, Cible};
use super::script::MAX_SCRIPT;
use super::service::Forme;
use super::{Creation, Etat, Modification, QUALITE, Qui, Scripte, Travail, api, cible_de};
use crate::AppState;
use crate::chat::Instance;
use crate::code::Echec;
use crate::mcp::{opt_text_arg, text_arg};
use crate::recettes::outils::Rendu;
use crate::room::Room;

/// Le pont des agents abandonne à 120 secondes, accord de l'humain compris ;
/// cet accord, à 100 : il en reste pour rendre au moins l'id du travail.
const PATIENCE: Duration = Duration::from_secs(110);
/// L'image rendue à l'agent, réduite à ce côté.
const COTE_VU: u32 = 1024;

const NOMS: [&str; 4] = [
    "creer_image",
    "retoucher_image",
    "retoucher_par_modele",
    "suivre_image",
];

pub(crate) fn tool_list() -> Vec<Value> {
    let zone = json!({
        "type": "array", "items": { "type": "number", "minimum": 0, "maximum": 1 }, "minItems": 4, "maxItems": 4,
        "description": tr!("[x, y, largeur, hauteur] de 0 à 1, x vers la droite, y vers le bas.")
    });
    let modele = json!({ "type": "string", "description": tr!("Le nom d'un modèle réglé par l'humain ; sans lui, le premier.") });
    let vers = json!({ "type": "string", "description": tr!("Le fichier à écrire (.png, .jpg, .webp) : un nom libre, ou « chemin » lui-même pour le remplacer. Absent : un nom libre à côté.") });
    let carte = json!({ "type": "string", "description": tr!("L'id d'une carte Image, qui passera sur le résultat.") });
    let source = json!({ "type": "string", "description": tr!("L'image du projet : relatif au dossier de travail, ou /dossiers/<nom>/….") });
    vec![
        json!({
            "name": "creer_image",
            "description": tr!("Crée une image d'après une description, avec un modèle d'images réglé par l'humain. Un service en ligne peut coûter : son accord est demandé. Décris le sujet, le style, le cadrage, la lumière. Pour un schéma ou un logo simple, écris plutôt un SVG. Rend l'image ; si elle tarde, un id pour suivre_image."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "description": { "type": "string" },
                    "chemin": { "type": "string", "description": tr!("Le fichier à écrire, libre. Absent : images/<premiers mots>.png.") },
                    "format": { "type": "string", "enum": ["carre", "paysage", "portrait"], "description": tr!("Par défaut carre.") },
                    "transparent": { "type": "boolean", "description": tr!("Fond transparent, si le modèle sait le faire.") },
                    "modele": modele, "carte": carte
                },
                "required": ["description"]
            }
        }),
        json!({
            "name": "retoucher_image",
            "description": tr!("Retouche une image par des calculs exacts, sans rien inventer : donne « operations » (appliquées dans l'ordre), ou « script ». À préférer à retoucher_par_modele dès que ça suffit. Un réglage va de -100 à 100. Lit PNG, JPEG, WebP, GIF, BMP, TIFF. Rend l'image obtenue."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chemin": source,
                    "operations": {
                        "type": "array", "maxItems": MAX_OPERATIONS,
                        "description": tr!("recadrer {{zone}} ; tourner {{degres}} ; retourner {{sens: horizontal|vertical}} ; redimensionner {{largeur, hauteur}} (une seule garde les proportions) ; lumiere {{exposition, contraste, ombres, hautesLumieres, zone?}} ; couleurs {{saturation, temperature, zone?}} (saturation -100 : noir et blanc) ; nettete {{force 0-100, zone?}} ; flou {{force 0-100, zone?}} ; cacher {{zone, couleur?}} (un rectangle plein : pour un secret) ; fondTransparent {{couleur?, tolerance? 0-100}} (efface un fond uni) ; fondUni {{couleur}}. Exemple : [{{ \"op\": \"recadrer\", \"zone\": [0, 0, 1, 0.5] }}, {{ \"op\": \"lumiere\", \"exposition\": 20 }}]."),
                        "items": { "type": "object", "properties": { "op": { "type": "string" }, "zone": zone }, "required": ["op"] }
                    },
                    "script": { "type": "string", "maxLength": MAX_SCRIPT, "description": tr!("À la place des opérations. Lit l'image dans $ENTREE (un PNG), écrit dans $SORTIE. Conteneur sans réseau : ImageMagick (convert), Python avec Pillow, NumPy et scikit-image.") },
                    "langage": { "type": "string", "enum": ["sh", "python"], "description": tr!("Du script. Par défaut sh.") },
                    "vers": vers, "carte": carte
                },
                "required": ["chemin"]
            }
        }),
        json!({
            "name": "retoucher_par_modele",
            "description": tr!("Fait redessiner une image par un modèle d'images : enlever un objet, changer une matière, un style. Il invente et peut abîmer des détails : donne « zone » pour que le reste ne change pas d'un pixel. Un service en ligne peut coûter et reçoit l'image : l'accord de l'humain est demandé. Regarde le résultat avant de le garder."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chemin": source,
                    "description": { "type": "string", "description": tr!("Ce qui change, et ce qui reste.") },
                    "zone": zone, "modele": modele, "vers": vers, "carte": carte
                },
                "required": ["chemin", "description"]
            }
        }),
        json!({
            "name": "suivre_image",
            "description": tr!("Attend une image longue à venir, et la rend."),
            "inputSchema": {
                "type": "object",
                "properties": { "travail": { "type": "string", "description": tr!("L'id rendu par l'outil.") } },
                "required": ["travail"]
            }
        }),
    ]
}

/// Un argument facultatif, lu comme les routes le lisent.
fn lu<T: for<'a> Deserialize<'a>>(
    args: &Value,
    cle: &str,
    attendu: &str,
) -> Result<Option<T>, String> {
    match &args[cle] {
        Value::Null => Ok(None),
        v => T::deserialize(v)
            .map(Some)
            .map_err(|_| tr!("Argument « {cle} » invalide ({attendu}).")),
    }
}

fn dite(e: Echec) -> String {
    e.texte()
}

/// La carte à passer sur le résultat. Une copie n'est pas le projet : la carte
/// y chercherait un fichier qui n'existe pas encore.
fn carte(room: &Room, qui: &Qui, args: &Value) -> Result<Option<String>, String> {
    let Some(id) = opt_text_arg(args, "carte")? else {
        return Ok(None);
    };
    if let Some(i) = &qui.instance {
        if room.chat().en_copie(i) {
            return Err(tr!("Tu travailles dans ta copie du projet : la carte ne verrait pas ton image. Retouche sans « carte », puis rends ta copie.").into());
        }
        if room.ailleurs(i).is_some() {
            return Err(tr!("Ce fil a son propre dossier : la carte ne verrait pas ton image tout de suite. Retouche sans « carte », puis montre-la avec montrer_fichier.").into());
        }
    }
    super::carte_image(room, id).map_err(dite)?;
    Ok(Some(id.into()))
}

/// L'image écrite, réduite, avec ce qu'il faut en savoir.
fn montrer(room: &Room, qui: &Qui, chemin: &str) -> Result<Rendu, String> {
    let source = fichiers::lire(room, qui, chemin).map_err(dite)?;
    let image = binome_images::lire(&source.octets)?.image;
    let (l, h) = image.dimensions();
    let petite = binome_images::reduire(&image, COTE_VU);
    let png = binome_images::ecrire(&petite, None, Format::Png)?;
    let reduite = if l.max(h) > COTE_VU {
        tr!(" Elle est réduite ici.")
    } else {
        ""
    };
    Ok(Rendu {
        texte: tr!("« {chemin} » est écrite : {l} × {h} pixels.{reduite}"),
        png: Some(STANDARD.encode(png)),
    })
}

/// Demande l'accord de l'humain, si le modèle n'est pas sur ce PC.
async fn accord(
    room: &Room,
    qui: &Qui,
    m: &ModeleImage,
    titre: &str,
    envoi: Option<String>,
    consigne: &str,
) -> Result<(), String> {
    if m.est_local() {
        return Ok(());
    }
    let mut detail = tr!("Service : {} ({})\nModèle : {}", m.nom, m.adresse, m.modele);
    if let Some(e) = envoi {
        detail.push_str(&tr!("\nImage envoyée : {e}"));
    }
    detail.push_str(&tr!("\nConsigne : {}", consigne.trim()));
    let chat = room.chat();
    let agent = qui.instance.as_ref().ok_or(tr!("Pas un agent."))?;
    chat.approve_detail(agent, ApprovalKind::Image, titre, &detail)
        .await
}

/// Attend la fin d'un travail de cet agent, jusqu'à `avant`.
async fn attendre(room: &Arc<Room>, qui: &Qui, id: &str, avant: Instant) -> Result<Rendu, String> {
    let absent = || tr!("Pas de travail « {id} » à toi : il a été arrêté, ou il est trop ancien.");
    loop {
        let suivi = qui.instance.as_ref();
        let suivi = suivi.and_then(|i| room.retouches.suivre(id, i));
        let (t, mut change) = suivi.ok_or_else(absent)?;
        match (t.etat, t.chemin) {
            (Etat::Fini, Some(chemin)) => {
                let (room, qui) = (Arc::clone(room), qui.clone());
                return super::calcul(move || montrer(&room, &qui, &chemin)).await;
            }
            (Etat::EnCours, _) => {}
            _ => return Err(t.raison.unwrap_or_else(absent)),
        }
        match tokio::time::timeout_at(avant, change.changed()).await {
            Ok(Ok(())) => {}
            // Retiré de la liste : l'humain l'a arrêté.
            Ok(Err(_)) => return Err(tr!("L'humain a arrêté ce travail.").into()),
            Err(_) => {
                return Ok(tr!(
                    "Toujours en cours (travail « {id} ») : rappelle suivre_image dans un moment, ou continue autre chose."
                )
                .into());
            }
        }
    }
}

async fn suite(
    room: &Arc<Room>,
    qui: &Qui,
    lance: Result<Travail, Echec>,
    avant: Instant,
) -> Result<Rendu, String> {
    let t = lance.map_err(dite)?;
    attendre(room, qui, &t.id, avant).await
}

fn vers(args: &Value, cle: &str) -> Result<String, String> {
    Ok(opt_text_arg(args, cle)?.unwrap_or_default().trim().into())
}

async fn creer(
    s: &AppState,
    room: &Arc<Room>,
    qui: Qui,
    args: &Value,
    avant: Instant,
) -> Result<Rendu, String> {
    let description = super::consigne(text_arg(args, "description")?).map_err(dite)?;
    let forme = lu(args, "format", tr!("carre, paysage ou portrait"))?.unwrap_or(Forme::Carre);
    let transparent = lu(args, "transparent", tr!("true ou false"))?.unwrap_or(false);
    let carte = carte(room, &qui, args)?;
    let vers = vers(args, "chemin")?;
    if !vers.is_empty() {
        let cible = Cible::Neuf(vers.clone());
        fichiers::verifier(room, &qui, &cible).map_err(dite)?;
    }
    let (m, service) = super::choisir(s, opt_text_arg(args, "modele")?)
        .await
        .map_err(dite)?;
    let titre = tr!("Créer une image avec « {} »", m.nom);
    accord(room, &qui, &m, &titre, None, &description).await?;
    let c = Creation {
        description,
        forme,
        transparent,
        vers,
        carte,
    };
    let lance = super::creer(room, qui.clone(), service, c);
    suite(room, &qui, lance, avant).await
}

async fn par_modele(
    s: &AppState,
    room: &Arc<Room>,
    qui: Qui,
    args: &Value,
    avant: Instant,
) -> Result<Rendu, String> {
    let description = super::consigne(text_arg(args, "description")?).map_err(dite)?;
    let zone = api::zone(&args["zone"]).map_err(dite)?;
    let (chemin, vers) = (text_arg(args, "chemin")?.to_string(), vers(args, "vers")?);
    // Ce qui rate sans l'accord de l'humain se dit avant de le déranger.
    let carte = carte(room, &qui, args)?;
    super::preparer(room, &qui, &chemin, &vers, None)
        .await
        .map_err(dite)?;
    let (m, service) = super::choisir(s, opt_text_arg(args, "modele")?)
        .await
        .map_err(dite)?;
    let titre = tr!("Faire redessiner « {chemin} » par « {} »", m.nom);
    let envoi = match zone {
        Some(_) => tr!(
            "« {chemin} », un carré autour de la zone à changer (tout, si elle est trop grande)"
        ),
        None => tr!("« {chemin} », en entier"),
    };
    accord(room, &qui, &m, &titre, Some(envoi), &description).await?;
    let m = Modification {
        chemin,
        description,
        zone,
        vers,
        carte,
    };
    let lance = super::modifier(room, qui.clone(), service, m).await;
    suite(room, &qui, lance, avant).await
}

async fn retoucher(
    room: &Arc<Room>,
    qui: Qui,
    args: &Value,
    avant: Instant,
) -> Result<Rendu, String> {
    let (chemin, vers) = (text_arg(args, "chemin")?.to_string(), vers(args, "vers")?);
    let carte = carte(room, &qui, args)?;
    let script = opt_text_arg(args, "script")?;
    match (script, args["operations"].is_null()) {
        (Some(script), true) => {
            let langage = lu(args, "langage", tr!("sh ou python"))?.unwrap_or(super::Langage::Sh);
            let d = Scripte {
                chemin,
                langage,
                script: script.into(),
                vers,
                carte,
            };
            let lance = super::scripter(room, qui.clone(), d).await;
            suite(room, &qui, lance, avant).await
        }
        (None, false) => {
            let pile = lire_pile(&args["operations"])?;
            let room = Arc::clone(room);
            super::calcul(move || {
                let cible = |s: &fichiers::Source| match vers.as_str() {
                    "" => Cible::Libre(fichiers::voisin(&s.chemin)),
                    v => cible_de(s, v, &qui),
                };
                let faite = super::enregistrer(&room, &qui, &chemin, &pile, QUALITE, cible);
                let faite = faite.map_err(dite)?;
                if let Some(id) = &carte {
                    super::passer(&room, &qui, id, &faite.chemin);
                }
                montrer(&room, &qui, &faite.chemin)
            })
            .await
        }
        _ => Err(tr!("Donne « operations » ou « script », l'un ou l'autre.").into()),
    }
}

/// Exécute l'outil s'il est d'ici.
pub(crate) async fn call(
    s: &AppState,
    room: &Room,
    agent: &Instance,
    nom: &str,
    args: &Value,
) -> Option<Result<Rendu, String>> {
    if !NOMS.contains(&nom) {
        return None;
    }
    let avant = Instant::now() + PATIENCE;
    let qui = match room.chat().caller(agent) {
        Ok((_, acteur)) => Qui {
            acteur,
            instance: Some(agent.clone()),
        },
        Err(e) => return Some(Err(e)),
    };
    let room = &room.me.upgrade()?;
    Some(match nom {
        "creer_image" => creer(s, room, qui, args, avant).await,
        "retoucher_par_modele" => par_modele(s, room, qui, args, avant).await,
        "retoucher_image" => retoucher(room, qui, args, avant).await,
        _ => match text_arg(args, "travail") {
            Ok(id) => attendre(room, &qui, id, avant).await,
            Err(e) => Err(e),
        },
    })
}
