//! Les outils MCP `commiter` et `pousser` : l'agent propose, l'humain lit les
//! fichiers et le message, ou l'adresse et les commits, puis décide (voir
//! `docs/code.md`, § 4).

use std::sync::Arc;
use std::time::Duration;

use binome_core::Actor;
use binome_core::protocol::ApprovalKind;
use binome_langue::{dire, tr, trn};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::lecture::{Fichier, Genre};
use super::pousser::Envoi;
use super::{ABSENT, Regle, choisir};
use crate::chat::Instance;
use crate::mcp::text_arg;
use crate::room::Room;

/// Au plus tant de lignes sur la carte de validation.
const LIGNES_MAX: usize = 100;

pub(crate) fn tool_list() -> Vec<Value> {
    vec![
        json!({
            "name": "commiter",
            "description": tr!("Fait un commit Git des fichiers donnés du dossier de travail, avec l'accord de l'humain, qui en est l'auteur (tu es noté co-auteur). Un commit, un sujet : regarde d'abord git status et git diff. Remplace git commit."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "message": { "type": "string", "description": tr!("Le message du commit : un titre court, puis au besoin une ligne vide et le détail.") },
                    "fichiers": { "type": "array", "items": { "type": "string" }, "description": tr!("Les fichiers ou dossiers à commiter, relatifs au dossier de travail ; absent : tout ce qui a changé.") }
                },
                "required": ["message"]
            }
        }),
        json!({
            "name": "pousser",
            "description": tr!("Pousse les commits de la branche en cours vers son dépôt distant, avec l'accord de l'humain et ses accès. Ne force jamais. Remplace git push."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "recuperer",
            "description": tr!("Récupère les commits que le dépôt distant a en plus et fait avancer la branche en cours, avec l'accord de l'humain et ses accès. En ligne droite seulement : si les deux ont avancé, rien ne change dans les fichiers et tu apprends quoi fusionner. Remplace git pull et git fetch."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ]
}

pub(super) fn commits(n: usize) -> String {
    trn!(n, "{n} commit", "{n} commits")
}

/// Des lignes, au plus [`LIGNES_MAX`], et combien il en manque sur `total`.
fn borner(lignes: impl Iterator<Item = String>, total: usize) -> String {
    let mut lignes: Vec<String> = lignes.take(LIGNES_MAX).collect();
    if total > lignes.len() {
        lignes.push(tr!("… et {} de plus", total - lignes.len()));
    }
    lignes.join("\n")
}

/// Ce que la carte dit d'un commit : le message, puis les fichiers.
fn detail_commit(message: &str, fichiers: &[&Fichier]) -> String {
    let lignes = fichiers.iter().map(|f| match &f.de {
        Some(de) => tr!("{} ({}, avant : {de})", f.chemin, f.genre.mot()),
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
    tr!(
        "Vers {}\n{} :\n{}",
        e.vers(),
        commits(e.avance),
        borner(lignes, e.avance)
    )
}

/// `fichiers` : une liste de chemins ; absent ou nul : `None`.
fn fichiers_arg(args: &Value) -> Result<Option<Vec<String>>, String> {
    let refus = tr!("Argument « fichiers » invalide (liste de chemins attendue).");
    match args.get("fichiers") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|_| refus.into()),
    }
}

/// `commiter { message, fichiers? }`.
pub(crate) async fn commiter(
    room: &Room,
    agent: &Instance,
    args: &Value,
) -> Result<String, String> {
    let message = text_arg(args, "message")?.trim();
    if message.is_empty() {
        return Err(tr!("Le message du commit est vide.").into());
    }
    let voulus = fichiers_arg(args)?;
    room.chat().caller(agent)?;
    if !room.a_un_depot()? {
        return Err(tr!(
            "{} L'humain le crée dans la carte Code, onglet Git.",
            dire(ABSENT)
        ));
    }
    if room.identite().await.is_none() {
        return Err(tr!("Git ne sait pas qui est l'humain : demande-lui de donner son nom et son adresse dans la carte Code, onglet Git, en faisant un premier commit.").into());
    }
    let etat = room.lire_etat().await?.etat;
    let choisis = match &voulus {
        Some(v) => choisir(&etat.fichiers, v)?,
        None => etat.fichiers.iter().collect(),
    };
    if choisis.is_empty() {
        return Err(tr!("Rien à commiter : aucun fichier n'a changé.").into());
    }
    if choisis.iter().any(|f| f.genre == Genre::Conflit) {
        return Err(tr!("Des fichiers sont en conflit : finis d'abord la fusion.").into());
    }
    let sur = etat.branche.as_deref().unwrap_or("HEAD");
    let combien = trn!(choisis.len(), "{n} fichier", "{n} fichiers");
    room.chat()
        .approve_detail(
            agent,
            ApprovalKind::Commit,
            &tr!("Commiter {combien} sur « {sur} »"),
            &detail_commit(message, &choisis),
        )
        .await?;
    // Ce que l'humain a lu, et rien de plus.
    let chemins: Vec<String> = choisis.iter().map(|f| f.chemin.clone()).collect();
    let id = room.commiter(message, &chemins, None, Some(agent)).await?;
    let court = id.get(..7).unwrap_or(&id);
    Ok(tr!("Commit {court} sur « {sur} » : {combien}."))
}

/// Ce qu'un agent attend au plus quand des flux relisent son envoi : le pont
/// MCP abandonne à 120 secondes.
pub(crate) const PATIENCE: Duration = Duration::from_secs(90);

/// `pousser {}`.
pub(crate) async fn pousser(
    room: &Room,
    agent: &Instance,
    regle: &'static Regle,
    patience: Duration,
) -> Result<String, String> {
    room.version_avant_envoi()?;
    let envoi = room.preparer_envoi(regle, None).await?;
    if envoi.a_jour {
        return Ok(tr!(
            "Rien à pousser : le distant a déjà « {} ».",
            envoi.branche
        ));
    }
    if !room.envoi_relu() {
        return mener(room, agent, regle, &envoi).await;
    }
    // Des flux relisent, peut-être longtemps : l'envoi continue sans l'agent.
    let tour = Arc::clone(&room.depot.relecture)
        .try_lock_owned()
        .map_err(|_| tr!("Des flux relisent déjà ton envoi précédent : attends leur réponse."))?;
    let salle = room.me.upgrade().ok_or(tr!("Le projet est fermé."))?;
    let (id, branche) = (agent.clone(), envoi.branche.clone());
    let (dire, fin) = oneshot::channel();
    let travail = tokio::spawn(async move {
        let _tour = tour;
        let rendu = mener(&salle, &id, regle, &envoi).await;
        if let Err(rendu) = dire.send(rendu) {
            // L'agent a repris la main : on lui écrit.
            let texte = match rendu {
                Ok(t) => t,
                Err(t) => tr!("Ton envoi de « {} » : {t}", envoi.branche),
            };
            salle.chat().deliver_relais(&Actor::system(), &texte, &[id]);
        }
    });
    // L'agent arrêté pendant qu'il attend arrête aussi son envoi.
    let garde = Arreter(travail.abort_handle());
    match tokio::time::timeout(patience, fin).await {
        Ok(rendu) => rendu.map_err(|_| tr!("L'envoi a été arrêté."))?,
        Err(_) => {
            std::mem::forget(garde);
            Ok(tr!(
                "Des flux de travail relisent « {branche} » avant l'envoi. Ne pousse pas de nouveau : tu recevras un message à la fin."
            ))
        }
    }
}

/// `recuperer {}`. L'accord vient avant le réseau : l'adresse est dans le dépôt,
/// où un agent écrit.
pub(crate) async fn recuperer(
    room: &Room,
    agent: &Instance,
    regle: &Regle,
) -> Result<String, String> {
    let source = room.preparer_retrait(regle).await?;
    room.chat()
        .approve_detail(
            agent,
            ApprovalKind::Pull,
            &tr!("Récupérer « {} »", source.branche),
            &tr!(
                "Depuis {}\nEn ligne droite seulement : aucun commit et aucun fichier d'ici n'est perdu.",
                source.depuis()
            ),
        )
        .await?;
    let ecart = room.recuperer(regle, &source, true).await?;
    if ecart.diverge() {
        return Err(tr!(
            "{} Fusionne avec « git merge {} » (le distant est déjà là, sans réseau), règle les conflits, lance les tests, puis dis-le à l'humain.",
            ecart.dire(&source),
            source.suivie()
        ));
    }
    Ok(match ecart.la {
        0 => tr!("Rien à récupérer : « {} » est à jour.", source.branche),
        n => trn!(
            n,
            "{n} commit de plus : « {branche} » est au niveau du distant.",
            "{n} commits de plus : « {branche} » est au niveau du distant.",
            branche = source.branche
        ),
    })
}

/// Arrête une tâche quand on ne l'attend plus.
struct Arreter(tokio::task::AbortHandle);

impl Drop for Arreter {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Les flux d'abord, puis l'accord de l'humain, puis l'envoi.
async fn mener(
    room: &Room,
    agent: &Instance,
    regle: &Regle,
    envoi: &Envoi,
) -> Result<String, String> {
    room.relire_envoi(Some(agent), envoi).await?;
    let mut detail = detail_envoi(envoi);
    if let Some(note) = room.version_avant_envoi()? {
        detail = format!("{note}\n\n{detail}");
    }
    room.chat()
        .approve_detail(
            agent,
            ApprovalKind::Push,
            &tr!("Pousser « {} »", envoi.branche),
            &detail,
        )
        .await?;
    room.envoyer(regle, envoi).await?;
    Ok(tr!(
        "« {} » est poussée vers {}.",
        envoi.branche,
        envoi.vers()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_push_nobody_waits_for_is_stopped() {
        let travail = tokio::spawn(std::future::pending::<()>());
        drop(Arreter(travail.abort_handle()));
        let fin = tokio::time::timeout(Duration::from_secs(5), travail).await;
        assert!(fin.expect("arrêtée").unwrap_err().is_cancelled());
    }
}
