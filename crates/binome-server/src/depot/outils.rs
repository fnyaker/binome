//! Les outils MCP `commiter` et `pousser` : l'agent propose, l'humain lit les
//! fichiers et le message, ou l'adresse et les commits, puis décide (voir
//! `docs/code.md`, § 4).

use binome_core::protocol::ApprovalKind;
use serde_json::{Value, json};

use super::lecture::{Fichier, Genre};
use super::pousser::Envoi;
use super::{ABSENT, Regle, choisir};
use crate::mcp::text_arg;
use crate::room::Room;

/// Au plus tant de lignes sur la carte de validation.
const LIGNES_MAX: usize = 100;

pub(crate) fn tool_list() -> Vec<Value> {
    vec![
        json!({
            "name": "commiter",
            "description": "Fait un commit Git des fichiers donnés du dossier de travail, avec l'accord de l'humain, qui en est l'auteur (tu es noté co-auteur). Un commit, un sujet : regarde d'abord git status et git diff. Remplace git commit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "message": { "type": "string", "description": "Le message du commit : un titre court, puis au besoin une ligne vide et le détail." },
                    "fichiers": { "type": "array", "items": { "type": "string" }, "description": "Les fichiers ou dossiers à commiter, relatifs au dossier de travail ; absent : tout ce qui a changé." }
                },
                "required": ["message"]
            }
        }),
        json!({
            "name": "pousser",
            "description": "Pousse les commits de la branche en cours vers son dépôt distant, avec l'accord de l'humain et ses accès. Ne force jamais. Remplace git push.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ]
}

fn pluriel(n: usize, mot: &str) -> String {
    format!("{n} {mot}{}", if n > 1 { "s" } else { "" })
}

/// Des lignes, au plus [`LIGNES_MAX`], et combien il en manque sur `total`.
fn borner(lignes: impl Iterator<Item = String>, total: usize) -> String {
    let mut lignes: Vec<String> = lignes.take(LIGNES_MAX).collect();
    if total > lignes.len() {
        lignes.push(format!("… et {} de plus", total - lignes.len()));
    }
    lignes.join("\n")
}

/// Ce que la carte dit d'un commit : le message, puis les fichiers.
fn detail_commit(message: &str, fichiers: &[&Fichier]) -> String {
    let lignes = fichiers.iter().map(|f| match &f.de {
        Some(de) => format!("{} ({}, avant : {de})", f.chemin, f.genre.mot()),
        None => format!("{} ({})", f.chemin, f.genre.mot()),
    });
    format!("{message}\n\n{}", borner(lignes, fichiers.len()))
}

/// Ce que la carte dit d'un envoi : les commits, du plus récent au plus ancien.
fn detail_envoi(e: &Envoi) -> String {
    let lignes = e
        .commits
        .iter()
        .map(|(id, titre)| format!("{} {titre}", id.get(..7).unwrap_or(id)));
    format!(
        "Vers {}\n{} :\n{}",
        e.vers(),
        pluriel(e.avance, "commit"),
        borner(lignes, e.avance)
    )
}

/// `fichiers` : une liste de chemins ; absent ou nul : `None`.
fn fichiers_arg(args: &Value) -> Result<Option<Vec<String>>, String> {
    let refus = "Argument « fichiers » invalide (liste de chemins attendue).";
    match args.get("fichiers") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|_| refus.into()),
    }
}

/// `commiter { message, fichiers? }`.
pub(crate) async fn commiter(room: &Room, agent: &str, args: &Value) -> Result<String, String> {
    let message = text_arg(args, "message")?.trim();
    if message.is_empty() {
        return Err("Le message du commit est vide.".into());
    }
    let voulus = fichiers_arg(args)?;
    let nom = room.chat().caller(agent)?.1.name;
    if !room.a_un_depot()? {
        return Err(format!(
            "{ABSENT} L'humain le crée dans la carte Code, onglet Git."
        ));
    }
    if room.identite().await.is_none() {
        return Err("Git ne sait pas qui est l'humain : demande-lui de donner son nom et son adresse dans la carte Code, onglet Git, en faisant un premier commit.".into());
    }
    let etat = room.lire_etat().await?.etat;
    let choisis = match &voulus {
        Some(v) => choisir(&etat.fichiers, v)?,
        None => etat.fichiers.iter().collect(),
    };
    if choisis.is_empty() {
        return Err("Rien à commiter : aucun fichier n'a changé.".into());
    }
    if choisis.iter().any(|f| f.genre == Genre::Conflit) {
        return Err("Des fichiers sont en conflit : finis d'abord la fusion.".into());
    }
    let sur = etat.branche.as_deref().unwrap_or("HEAD");
    let combien = pluriel(choisis.len(), "fichier");
    room.chat()
        .approve_detail(
            agent,
            ApprovalKind::Commit,
            &format!("Commiter {combien} sur « {sur} »"),
            &detail_commit(message, &choisis),
        )
        .await?;
    // Ce que l'humain a lu, et rien de plus.
    let chemins: Vec<String> = choisis.iter().map(|f| f.chemin.clone()).collect();
    let id = room.commiter(message, &chemins, None, Some(&nom)).await?;
    let court = id.get(..7).unwrap_or(&id);
    Ok(format!("Commit {court} sur « {sur} » : {combien}."))
}

/// `pousser {}`.
pub(crate) async fn pousser(room: &Room, agent: &str, regle: &Regle) -> Result<String, String> {
    let envoi = room.preparer_envoi(regle, None).await?;
    if envoi.a_jour {
        return Ok(format!(
            "Rien à pousser : le distant a déjà « {} ».",
            envoi.branche
        ));
    }
    room.chat()
        .approve_detail(
            agent,
            ApprovalKind::Push,
            &format!("Pousser « {} »", envoi.branche),
            &detail_envoi(&envoi),
        )
        .await?;
    room.envoyer(regle, &envoi).await?;
    Ok(format!(
        "« {} » est poussée vers {}.",
        envoi.branche,
        envoi.vers()
    ))
}
