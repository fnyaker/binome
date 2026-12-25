//! L'avis de l'humain sur un aperçu (voir `docs/apercu.md` § 5) : l'agent le
//! demande avec `demander_avis`, l'humain répond dans la carte, et sa réponse
//! arrive à l'agent par le fil, comme un message.

use binome_core::Actor;
use binome_core::protocol::{ChoixAvis, ImageRef};
use binome_core::recettes::MONTRER;
use binome_core::schema;
use binome_store::ProjectAgent;
use serde_json::{Value, json};

use super::Execution;
use crate::chat::MAIN_CHANNEL;
use crate::mcp::opt_text_arg;
use crate::room::Room;

/// Une question plus longue ne tient pas dans la carte.
const QUESTION_MAX: usize = 500;

/// L'avis qu'un agent attend.
#[derive(Debug)]
pub(super) struct Demande {
    agent: String,
    /// Ce qu'il veut savoir ; vide : l'avis en général.
    pub(super) question: String,
}

/// À qui va l'avis : l'agent qui le demande, sinon celui qui a lancé
/// l'application, sinon l'agent par défaut.
pub(super) fn interlocuteur<'a>(
    agents: &'a [ProjectAgent],
    demande: Option<&Demande>,
    e: &Execution,
) -> Option<&'a ProjectAgent> {
    let id = |id: &str| agents.iter().find(|a| a.id == id);
    demande
        .and_then(|d| id(&d.agent))
        .or_else(|| e.agent.as_deref().and_then(id))
        .or_else(|| agents.first())
}

/// Le message que l'agent reçoit.
fn message(agent: Option<&str>, recette: &str, choix: ChoixAvis, texte: &str) -> String {
    let nom = agent.map(|a| format!("@{a} ")).unwrap_or_default();
    let apercu = if recette == MONTRER {
        "l'aperçu".to_string()
    } else {
        format!("l'aperçu « {recette} »")
    };
    let avis = match choix {
        ChoixAvis::Bon => format!("Mon avis sur {apercu} : c'est bon."),
        ChoixAvis::Changer => format!("Mon avis sur {apercu} : à changer."),
        ChoixAvis::Annuler => format!(
            "Mon avis sur {apercu} : annule ton dernier changement. Remets l'application comme elle était avant, sans toucher au reste, puis dis-moi ce que tu as remis."
        ),
    };
    match texte.trim() {
        "" => format!("{nom}{avis}"),
        t => format!("{nom}{avis}\n\n{t}"),
    }
}

impl Room {
    /// Une carte montre-t-elle déjà la recette `nom` ?
    fn carte_apercu(&self, nom: &str) -> bool {
        self.read(|doc| {
            let elements = doc.get_map(schema::ELEMENTS).get_deep_value();
            serde_json::to_value(elements)
                .unwrap_or_default()
                .as_object()
                .is_some_and(|e| e.values().any(|e| e["manifeste"]["apercu"] == nom))
        })
    }

    /// Outil `demander_avis` : la carte Aperçu passe à « avis demandé ».
    pub(super) fn demander_avis(&self, agent: &str, args: &Value) -> Result<String, String> {
        let nom = opt_text_arg(args, "recette")?.unwrap_or(MONTRER);
        let question = opt_text_arg(args, "question")?.unwrap_or_default().trim();
        if question.chars().count() > QUESTION_MAX {
            return Err(format!("« question » a {QUESTION_MAX} caractères au plus."));
        }
        let nom_agent = self.chat().caller(agent)?.1.name;
        if self.recette_montree(nom).is_none() {
            return Err(format!(
                "Aucune application ne répond : lance d'abord la recette « {nom} »."
            ));
        }
        let mut texte = String::new();
        if !self.carte_apercu(nom) {
            let carte = json!({ "modele": "apercu", "parametres": { "recette": nom } });
            crate::modeles::creer(self, agent, &carte)?;
            texte.push_str("Une carte Aperçu a été posée sur le canevas. ");
        }
        self.atelier.table.lock().unwrap().avis.insert(
            nom.into(),
            Demande {
                agent: agent.into(),
                question: question.into(),
            },
        );
        self.annoncer_recettes();
        let suite = match question {
            "" => String::new(),
            q => format!(" {q}"),
        };
        self.chat().say_system(&format!(
            "{nom_agent} demande ton avis sur l'aperçu.{suite} Réponds dans la carte Aperçu."
        ));
        texte.push_str(
            "L'avis est demandé dans la carte Aperçu. Finis ton tour : la réponse de l'humain t'arrivera dans le fil.",
        );
        Ok(texte)
    }

    /// L'humain donne son avis sur l'aperçu de `nom` : un message de lui dans
    /// le fil, pour l'agent concerné.
    pub(crate) fn donner_avis(
        &self,
        actor: &Actor,
        nom: &str,
        choix: ChoixAvis,
        texte: &str,
        images: Vec<ImageRef>,
    ) {
        let Some(e) = self.derniere_execution(nom) else {
            return;
        };
        let demande = self.atelier.table.lock().unwrap().avis.remove(nom);
        let agents = self.chat().project().map(|p| p.agents).unwrap_or_default();
        let agent = interlocuteur(&agents, demande.as_ref(), &e).map(|a| a.name.as_str());
        let texte = message(agent, nom, choix, texte);
        self.chat()
            .say(actor, MAIN_CHANNEL, &texte, Vec::new(), images);
        self.annoncer_recettes();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_opinion_is_a_plain_message_for_its_agent() {
        assert_eq!(
            message(Some("Œil"), MONTRER, ChoixAvis::Bon, " "),
            "@Œil Mon avis sur l'aperçu : c'est bon."
        );
        assert_eq!(
            message(None, "site", ChoixAvis::Changer, " Plus grand.\n"),
            "Mon avis sur l'aperçu « site » : à changer.\n\nPlus grand."
        );
        assert!(
            message(None, MONTRER, ChoixAvis::Annuler, "")
                .contains("annule ton dernier changement")
        );
    }
}
