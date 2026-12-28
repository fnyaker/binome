//! L'outil MCP `diagnostics`.

use binome_langue::tr;
use serde_json::{Value, json};

use super::{Etat, Rapport};
use crate::code::api::Erreur;
use crate::mcp::text_arg;
use crate::room::Room;

const NOM: &str = "diagnostics";

pub(crate) fn tool_list() -> Vec<Value> {
    vec![json!({
        "name": NOM,
        "description": tr!("Les erreurs et avertissements qu'un serveur de langage (rust-analyzer, pyright, typescript…) trouve dans un fichier du projet, sans rien compiler : utile après l'avoir modifié. Rust, Python, TypeScript et JavaScript. Ne remplace ni la compilation ni les tests. L'humain doit l'avoir allumé."),
        "inputSchema": {
            "type": "object",
            "properties": { "chemin": { "type": "string", "description": tr!("Relatif au projet : src/a.rs.") } },
            "required": ["chemin"]
        }
    })]
}

/// Ce que lit l'agent.
fn dire(r: &Rapport) -> Result<String, String> {
    let raison = || r.raison.clone().unwrap_or_default();
    let mut lignes: Vec<String> = r
        .constats
        .iter()
        .map(|c| {
            let source = match c.source.as_str() {
                "" => String::new(),
                s => format!(" ({s})"),
            };
            format!(
                "{}:{}:{} {} : {}{source}",
                r.chemin,
                c.ligne,
                c.colonne,
                c.gravite.nom(),
                c.texte
            )
        })
        .collect();
    match r.etat {
        Etat::Coupe => Err(tr!("Les diagnostics du code sont coupés. L'humain peut les allumer dans les réglages, « Code et terminal » : fais sans.").into()),
        Etat::Sans => Err(tr!("« {} » n'est ni du Rust, ni du Python, ni du TypeScript, ou il est hors du projet.", r.chemin)),
        Etat::Absent | Etat::Erreur => Err(raison()),
        Etat::Analyse => {
            lignes.push(tr!("Le serveur lit encore le projet : redemande dans quelques secondes.").into());
            Ok(lignes.join("\n"))
        }
        Etat::Pret if lignes.is_empty() => Ok(tr!("Rien à signaler dans « {} ».", r.chemin)),
        Etat::Pret => Ok(lignes.join("\n")),
    }
}

/// Répond à l'outil `nom` s'il est d'ici.
pub(crate) async fn call(room: &Room, nom: &str, args: &Value) -> Option<Result<String, String>> {
    if nom != NOM {
        return None;
    }
    let chemin = match text_arg(args, "chemin") {
        Ok(c) => c,
        Err(e) => return Some(Err(e)),
    };
    let r = room.diagnostiquer(chemin).await;
    Some(match r {
        Ok(r) => dire(&r),
        Err(Erreur::Code(e)) => Err(e.texte()),
        Err(Erreur::Projet(_)) => Err(tr!("Projet introuvable.").into()),
    })
}

#[cfg(test)]
mod tests {
    use super::super::client::{Constat, Gravite};
    use super::*;

    #[test]
    fn an_agent_reads_one_line_per_remark() {
        let c = |source: &str| Constat {
            ligne: 3,
            colonne: 5,
            fin_ligne: 3,
            fin_colonne: 9,
            gravite: Gravite::Avertissement,
            texte: "inutile".into(),
            source: source.into(),
        };
        let mut r = Rapport {
            chemin: "a.py".into(),
            etat: Etat::Pret,
            raison: None,
            empreinte: String::new(),
            constats: vec![c("Pyright x"), c("")],
        };
        let deux = "a.py:3:5 avertissement : inutile (Pyright x)\na.py:3:5 avertissement : inutile";
        assert_eq!(dire(&r).unwrap(), deux);
        r.etat = Etat::Analyse;
        let lu = dire(&r).unwrap();
        assert!(lu.starts_with(deux) && lu.contains("redemande"), "{lu}");
        r.constats.clear();
        r.etat = Etat::Pret;
        assert_eq!(dire(&r).unwrap(), "Rien à signaler dans « a.py ».");
        r.etat = Etat::Coupe;
        assert!(dire(&r).unwrap_err().contains("coupés"));
        r.etat = Etat::Sans;
        assert!(dire(&r).unwrap_err().contains("« a.py »"));
        r.raison = Some("Tombé.".into());
        for e in [Etat::Absent, Etat::Erreur] {
            r.etat = e;
            assert_eq!(dire(&r).unwrap_err(), "Tombé.");
        }
    }
}
