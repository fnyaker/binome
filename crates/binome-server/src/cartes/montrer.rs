//! `montrer_fichier` : un agent ouvre un fichier chez l'humain, dans la carte
//! Fichier qui le montre déjà, sinon dans une nouvelle (docs/fichier.md § 4).

use binome_core::fichiers::Chemin;
use binome_core::protocol::ServerMsg;
use binome_core::{bus, modeles, schema};
use binome_langue::tr;
use serde_json::{Value, json};

use super::fichiers::copie_livree;
use crate::chat::canvas::place;
use crate::code::refuser_git;
use crate::mcp::{num_arg, text_arg};
use crate::room::{ENGINE_CONN, Room};

pub(crate) fn tool_list() -> Vec<Value> {
    vec![json!({
        "name": "montrer_fichier",
        "description": tr!("Ouvre un fichier du projet chez l'humain, dans une carte Fichier qui sait le montrer : Markdown, PDF, page HTML, image, table, classeur, document, audio, vidéo, code. Sers-t'en quand tu as produit quelque chose à regarder. La carte existe déjà pour ce fichier : elle va à l'endroit donné ; sinon elle se pose à une place libre."),
        "inputSchema": {
            "type": "object",
            "properties": {
                "chemin": { "type": "string", "description": tr!("Relatif au dossier de travail (docs/rapport.pdf), ou /dossiers/<nom>/… pour un dossier supplémentaire.") },
                "page": { "type": "integer", "minimum": 1, "description": tr!("La page d'un PDF ou d'un document.") },
                "ligne": { "type": "integer", "minimum": 1, "description": tr!("La ligne d'un texte.") },
                "instant": { "type": "number", "minimum": 0, "description": tr!("Où aller dans un son ou une vidéo, en secondes.") }
            },
            "required": ["chemin"]
        }
    })]
}

/// Un numéro à partir de 1, s'il est donné.
fn numero(args: &Value, cle: &str) -> Result<Option<u32>, String> {
    match num_arg(args, cle)? {
        None => Ok(None),
        Some(n) if n >= 1.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX) => Ok(Some(n as u32)),
        Some(_) => Err(tr!("Argument « {cle} » invalide (entier à partir de 1).")),
    }
}

/// Le fichier que montre une carte Fichier, écrit comme un chemin de projet.
pub(super) fn chemin_montre(valeurs: &serde_json::Map<String, Value>) -> Option<String> {
    let chemin = Chemin::lire(valeurs.get("chemin")?.as_str()?).ok()?;
    Some(chemin.texte())
}

/// La carte Fichier qui montre déjà ce fichier.
fn carte_de(room: &Room, chemin: &str) -> Option<String> {
    room.read(|doc| {
        bus::cartes_du_projet(doc)
            .into_iter()
            .filter(|c| c.manifeste.fichier)
            .map(|c| c.element.id)
            .find(|id| chemin_montre(&modeles::valeurs(doc, id)).as_deref() == Some(chemin))
    })
}

fn montrer(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let chemin = Chemin::lire(text_arg(args, "chemin")?)?;
    let (page, ligne) = (numero(args, "page")?, numero(args, "ligne")?);
    let instant = num_arg(args, "instant")?;
    if instant.is_some_and(|i| i < 0.0) {
        return Err(tr!("Argument « instant » invalide (des secondes, à partir de 0).").into());
    }
    let (_, acteur) = room.chat().caller(agent_id)?;
    // Seulement ce que cet agent voit, une fois les liens résolus.
    refuser_git(&chemin.relatif).map_err(|e| e.texte())?;
    room.racines_de(Some(agent_id))?.lire_chemin(&chemin)?;
    let texte = chemin.texte();
    let (carte, ou) = match carte_de(room, &texte) {
        Some(id) => (id, tr!("dans sa carte")),
        None => {
            let copie = copie_livree("fichier", json!({ "chemin": texte }))?;
            let nom = chemin.relatif.rsplit('/').next().unwrap_or(&texte);
            let taille = copie.taille();
            let id = room
                .edit(&acteur, tr!("fichier montré"), |doc| {
                    let (x, y) = place(doc, schema::ROOT_CANVAS, None, None, taille);
                    let ici = (x, y, taille.0, taille.1);
                    modeles::creer_carte(doc, schema::ROOT_CANVAS, ici, nom, &copie, Some(agent_id))
                })
                .map_err(|e| tr!("Carte impossible à poser : {e}"))?;
            (id, tr!("dans une nouvelle carte du canevas principal"))
        }
    };
    room.broadcast_json(
        ENGINE_CONN,
        &ServerMsg::MontrerFichier {
            carte: carte.clone(),
            chemin: texte.clone(),
            page,
            ligne,
            instant,
        },
    );
    // Personne ne regarde : la carte l'attend, et l'agent le sait.
    let humain = |p: &binome_core::protocol::Peer| p.actor.kind == binome_core::ActorKind::Human;
    Ok(if room.peers().iter().any(humain) {
        tr!("« {texte} » est ouvert chez l'humain, {ou} ({carte}).")
    } else {
        tr!("L'humain n'a pas ce projet ouvert : « {texte} » l'attend {ou} ({carte}).")
    })
}

/// Exécute l'outil s'il est d'ici.
pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    nom: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    (nom == "montrer_fichier").then(|| montrer(room, agent_id, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_starts_at_one() {
        let lu = |v: Value| numero(&json!({ "page": v }), "page");
        assert_eq!(lu(json!(null)), Ok(None));
        assert_eq!(lu(json!(1)), Ok(Some(1)));
        assert_eq!(lu(json!(4_294_967_295_u32)), Ok(Some(u32::MAX)));
        for faux in [json!(0), json!(1.5), json!(-2), json!(4_294_967_296_u64)] {
            assert_eq!(
                lu(faux.clone()).unwrap_err(),
                "Argument « page » invalide (entier à partir de 1).",
                "{faux}"
            );
        }
        assert!(lu(json!("3")).is_err());
    }

    #[test]
    fn a_card_says_which_file_it_shows() {
        let montre = |v: Value| chemin_montre(v.as_object().unwrap());
        assert_eq!(
            montre(json!({ "chemin": "/projet/./a.md" })).as_deref(),
            Some("a.md")
        );
        assert_eq!(montre(json!({ "chemin": "" })), None);
        assert_eq!(montre(json!({ "chemin": 3 })), None);
        assert_eq!(montre(json!({})), None);
    }
}
