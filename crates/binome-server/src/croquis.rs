//! La carte Croquis (docs/reperes.md § 6) : `dessiner_croquis` pour les
//! agents, et la feuille en mots, pour eux comme pour l'interface. Les règles
//! sont dans [`binome_core::croquis`].

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use binome_core::cartes::{self, Carte};
use binome_core::croquis::{self, FORMES, HAUTEUR, LARGEUR, MAX_PAR_APPEL};
use binome_core::modeles;
use binome_langue::tr;
use serde_json::{Value, json};

use crate::AppState;
use crate::cartes::api::{Refus, salle_et_carte};
use crate::cartes::outils::carte_ou_erreur;
use crate::mcp::text_arg;
use crate::room::Room;

pub(crate) fn tool_list() -> Vec<Value> {
    let x = json!({ "type": "number", "minimum": 0, "maximum": LARGEUR });
    let y = json!({ "type": "number", "minimum": 0, "maximum": HAUTEUR });
    vec![json!({
        "name": "dessiner_croquis",
        "description": tr!("Dessine sur une carte Croquis, que l'humain voit et complète en direct : un schéma, une explication, une correction sur son dessin. La feuille fait 1200 × 800, x vers la droite, y vers le bas ; lire_carte donne ce qui y est déjà, avec les ids. Si une forme est refusée, rien n'est dessiné."),
        "inputSchema": {
            "type": "object",
            "properties": {
                "carte": { "type": "string", "description": tr!("L'id de la carte Croquis (creer_carte avec modele « croquis » en pose une).") },
                "traits": {
                    "type": "array",
                    "maxItems": MAX_PAR_APPEL,
                    "description": tr!("Les formes, du fond au devant. ligne et fleche vont de (x, y) à (x2, y2) ; rectangle et ellipse ont leur coin en haut à gauche en (x, y), une largeur et une hauteur ; texte part de (x, y), son coin en haut à gauche, et une lettre y fait environ 13 × 34 (fin) ou 21 × 53 (epais)."),
                    "items": {
                        "type": "object",
                        "properties": {
                            "forme": { "type": "string", "enum": FORMES },
                            "x": x, "y": y, "x2": x, "y2": y,
                            "largeur": { "type": "number", "minimum": 1, "maximum": LARGEUR },
                            "hauteur": { "type": "number", "minimum": 1, "maximum": HAUTEUR },
                            "texte": { "type": "string", "description": tr!("500 caractères au plus ; un retour à la ligne en fait une autre.") },
                            "couleur": { "type": "string", "enum": ["encre", "rouge", "bleu", "vert", "ambre"], "description": tr!("Par défaut encre : la couleur du texte, dans les deux thèmes.") },
                            "epaisseur": { "type": "string", "enum": ["fin", "epais"] }
                        },
                        "required": ["forme", "x", "y"]
                    }
                },
                "effacer": {
                    "description": tr!("Avant de dessiner : true efface ce que tu as dessiné toi-même ici ; une liste d'ids efface ces formes-là, d'où qu'elles viennent."),
                    "anyOf": [{ "type": "boolean" }, { "type": "array", "items": { "type": "string" } }]
                }
            },
            "required": ["carte"]
        }
    })]
}

/// La feuille en mots ; `None` : ce n'est pas une carte Croquis.
pub(crate) fn en_mots(room: &Room, c: &Carte) -> Option<String> {
    if !c.manifeste.croquis {
        return None;
    }
    let valeurs = room.read(|doc| modeles::valeurs(doc, &c.element.id));
    let fond = valeurs.get("fond").and_then(Value::as_str);
    let traits = croquis::lire(&c.etat);
    Some(croquis::decrire(&traits, fond.unwrap_or_default()))
}

fn combien(n: usize, fait: &str) -> String {
    let s = if n > 1 { "s" } else { "" };
    format!("{n} forme{s} {fait}{s}")
}

fn dessiner(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "carte")?;
    let (_, acteur) = room.chat().caller(agent_id)?;
    let c = carte_ou_erreur(room, id)?;
    if !c.manifeste.croquis {
        return Err(tr!(
            "La carte {id} n'est pas un croquis. creer_carte avec modele « croquis » en pose un."
        ));
    }
    let traits = croquis::lire(&c.etat);
    let plan = croquis::planifier(&traits, &args["traits"], &args["effacer"], &acteur.id)?;
    room.edit(&acteur, tr!("croquis dessiné"), |doc| {
        for t in &plan.efface {
            cartes::ecrire_etat(doc, id, &croquis::cle(t), None)?;
        }
        for (t, v) in &plan.ajoute {
            cartes::ecrire_etat(doc, id, &croquis::cle(t), Some(v))?;
        }
        Ok(())
    })
    .map_err(|e| tr!("Dessin impossible : {e}"))?;
    let mut dits = Vec::new();
    if !plan.efface.is_empty() {
        dits.push(combien(plan.efface.len(), tr!("effacée")));
    }
    if !plan.ajoute.is_empty() {
        let ids: Vec<&str> = plan.ajoute.iter().map(|(id, _)| id.as_str()).collect();
        let faites = combien(ids.len(), tr!("dessinée"));
        dits.push(format!("{faites} ({})", ids.join(", ")));
    }
    let titre = &c.element.text;
    Ok(tr!(
        "« {titre} » ({id}) : {}. La feuille en porte {}.",
        dits.join(", "),
        plan.total
    ))
}

/// Exécute l'outil s'il est d'ici.
pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    nom: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    (nom == "dessiner_croquis").then(|| dessiner(room, agent_id, args))
}

/// Les formes en mots : ce que l'interface joint pour un agent.
async fn mots(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    let texte = en_mots(&room, &c).ok_or(Refus(
        StatusCode::BAD_REQUEST,
        tr!("Cette carte n'est pas un croquis.").into(),
    ))?;
    Ok(Json(json!({ "texte": texte })))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/projects/{id}/cartes/{carte}/croquis", get(mots))
}
