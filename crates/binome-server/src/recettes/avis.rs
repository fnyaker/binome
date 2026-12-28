//! L'avis de l'humain sur un aperçu (voir `docs/apercu.md` § 5) : l'agent le
//! demande avec `demander_avis`, l'humain répond dans la carte, et sa réponse
//! arrive à l'agent par le fil, comme un message.

use std::collections::BTreeSet;
use std::sync::Arc;

use binome_core::Actor;
use binome_core::protocol::{ChoixAvis, ImageRef};
use binome_core::recettes::MONTRER;
use binome_core::schema;
use binome_store::ProjectAgent;
use binome_store::apercus::{Variante, VersionMontree};
use serde_json::Value;

use super::Execution;
use super::epreuves::nom_apercu;
use super::outils::page;
use crate::chat::Instance;
use crate::chat::MAIN_CHANNEL;
use crate::mcp::{opt_text_arg, text_arg};
use crate::room::Room;

/// Une question plus longue ne tient pas dans la carte.
const QUESTION_MAX: usize = 500;
/// Au-delà, côte à côte, on ne compare plus.
const VARIANTES_MAX: usize = 3;
const NOM_MAX: usize = 40;

pub(crate) fn rien_ne_repond(nom: &str) -> String {
    format!("Aucune application ne répond : lance d'abord la recette « {nom} ».")
}

/// L'avis qu'un agent attend.
#[derive(Debug)]
pub(super) struct Demande {
    agent: Instance,
    /// Ce qu'il veut savoir ; vide : l'avis en général.
    pub(super) question: String,
}

impl Demande {
    /// La demande faite pour une version montrée.
    pub(super) fn de(v: &VersionMontree) -> Demande {
        Demande {
            agent: Instance::de_cle(&v.agent),
            question: v.question.clone(),
        }
    }
}

/// À qui va l'avis : l'agent qui le demande, sinon celui qui a lancé
/// l'application, sinon l'agent par défaut ; chacun dans le fil où il l'a fait.
pub(super) fn interlocuteur<'a>(
    agents: &'a [ProjectAgent],
    demande: Option<&Demande>,
    e: &Execution,
) -> Option<(Instance, &'a ProjectAgent)> {
    let la = |qui: &Instance| {
        let agent = agents.iter().find(|a| a.id == qui.agent())?;
        Some((qui.clone(), agent))
    };
    demande
        .and_then(|d| la(&d.agent))
        .or_else(|| e.agent.as_ref().and_then(la))
        .or_else(|| agents.first().map(|a| (Instance::principale(&a.id), a)))
}

/// Ce que l'humain répond, en plus de son texte.
#[derive(Clone, Copy)]
pub(crate) struct Reponse<'a> {
    pub(crate) choix: ChoixAvis,
    /// La variante qu'il garde.
    pub(crate) variante: Option<&'a str>,
    /// Ce qui ne va pas est un bug.
    pub(crate) bug: bool,
}

/// Ce que Binome a remis lui-même du dernier tour de l'agent.
#[derive(Debug, Default)]
struct Retour {
    remis: BTreeSet<String>,
    /// Le fichier, et pourquoi il est resté tel quel.
    laisses: Vec<(String, String)>,
}

impl Retour {
    fn phrase(&self) -> String {
        let remis: Vec<&str> = self.remis.iter().map(String::as_str).collect();
        let mut t = format!(
            "ton dernier changement est annulé. Binome a remis comme avant : {}.",
            remis.join(", ")
        );
        if !self.laisses.is_empty() {
            let laisses: Vec<String> = self
                .laisses
                .iter()
                .map(|(c, raison)| format!("{c} ({raison})"))
                .collect();
            t.push_str(&format!(
                " Laissé tel quel, à remettre toi-même : {}.",
                laisses.join(", ")
            ));
        }
        t.push_str(" Relis ces fichiers avant d'y toucher, et ne refais pas ce changement.");
        t
    }
}

/// Le message que l'agent reçoit ; `retour` : ce qui est déjà annulé ; `tests` :
/// où en sont ceux de la version jugée.
fn message(
    agent: Option<&str>,
    recette: &str,
    choix: ChoixAvis,
    retour: Option<&Retour>,
    tests: &str,
    texte: &str,
) -> String {
    let nom = agent.map(|a| format!("@{a} ")).unwrap_or_default();
    let apercu = nom_apercu(recette);
    let avis = match choix {
        ChoixAvis::Bon => format!("Mon avis sur {apercu} : c'est bon."),
        ChoixAvis::Changer => format!("Mon avis sur {apercu} : à changer."),
        ChoixAvis::Annuler if retour.is_some() => {
            let fait = retour.map(Retour::phrase).unwrap_or_default();
            format!("Mon avis sur {apercu} : {fait}")
        }
        ChoixAvis::Annuler => format!(
            "Mon avis sur {apercu} : annule ton dernier changement. Remets l'application comme elle était avant, sans toucher au reste, puis dis-moi ce que tu as remis."
        ),
    };
    match texte.trim() {
        "" => format!("{nom}{avis}{tests}"),
        t => format!("{nom}{avis}{tests}\n\n{t}"),
    }
}

/// Les variantes à montrer côte à côte : deux ou trois pages de l'application.
fn variantes(args: &Value) -> Result<Vec<Variante>, String> {
    let l = match &args["variantes"] {
        Value::Null => return Ok(Vec::new()),
        Value::Array(l) => l.as_slice(),
        _ => &[],
    };
    if !(2..=VARIANTES_MAX).contains(&l.len()) {
        return Err(format!(
            "« variantes » a 2 à {VARIANTES_MAX} variantes : [{{ nom, chemin }}]."
        ));
    }
    let mut lues: Vec<Variante> = Vec::new();
    for v in l {
        let nom = text_arg(v, "nom")?.trim();
        if nom.is_empty() || nom.chars().count() > NOM_MAX || lues.iter().any(|x| x.nom == nom) {
            return Err(format!(
                "Chaque variante a son propre « nom », de {NOM_MAX} caractères au plus."
            ));
        }
        lues.push(Variante {
            id: binome_core::new_id(),
            nom: nom.into(),
            chemin: page(Some(text_arg(v, "chemin")?))?.into(),
            image: false,
            choisie: false,
        });
    }
    Ok(lues)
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

    /// Pose une carte Aperçu pour la recette `nom`, s'il n'y en a pas. En
    /// a-t-elle été posée une ?
    pub(crate) fn montrer_carte(
        &self,
        actor: &Actor,
        createur: Option<&str>,
        nom: &str,
    ) -> Result<bool, String> {
        if self.carte_apercu(nom) {
            return Ok(false);
        }
        crate::modeles::poser_apercu(self, actor, createur, nom)?;
        Ok(true)
    }

    /// Outil `demander_avis` : la carte Aperçu passe à « avis demandé », et la
    /// version montrée est testée derrière. Rend aussi cette version.
    pub(super) async fn demander_avis(
        &self,
        agent: &Instance,
        args: &Value,
    ) -> Result<(String, VersionMontree), String> {
        let nom = opt_text_arg(args, "recette")?.unwrap_or(MONTRER);
        let question = opt_text_arg(args, "question")?.unwrap_or_default().trim();
        if question.chars().count() > QUESTION_MAX {
            return Err(format!("« question » a {QUESTION_MAX} caractères au plus."));
        }
        let variantes = variantes(args)?;
        let acteur = self.chat().caller(agent)?.1;
        let nom_agent = acteur.name.clone();
        if self.recette_montree(nom).is_none() {
            return Err(rien_ne_repond(nom));
        }
        let mut texte = String::new();
        if self.montrer_carte(&acteur, Some(agent), nom)? {
            texte.push_str("Une carte Aperçu a été posée sur le canevas. ");
        }
        self.atelier.table.lock().unwrap().avis.insert(
            nom.into(),
            Demande {
                agent: agent.clone(),
                question: question.into(),
            },
        );
        self.annoncer_recettes();
        let suite = match question {
            "" => String::new(),
            q => format!(" {q}"),
        };
        self.chat().say_system(&format!(
            "{nom_agent} demande ton avis sur l'aperçu.{suite}"
        ));
        let (version, suite) = self
            .montrer_version((agent, &nom_agent), nom, question, variantes)
            .await;
        texte.push_str(&format!("L'avis est demandé dans la carte Aperçu. {suite}"));
        Ok((texte, version))
    }

    /// Remet les fichiers comme avant le dernier tour de l'agent ; `None` : il
    /// n'a rien changé que Binome garde, ou rien n'a pu être remis.
    async fn annuler_dernier_tour(&self, agent: &Instance, humain: &str) -> Option<Retour> {
        let message = self.chat().dernier_message(agent)?;
        let (code, humain) = (Arc::clone(self.chat().code()), humain.to_string());
        let retour = tokio::task::spawn_blocking(move || {
            let mut retour = Retour::default();
            // De la plus récente à la plus ancienne, chacune part de l'autre.
            for v in code.versions_du_message(&message).unwrap_or_default() {
                let Ok(a) = code.annuler(v, None, &humain) else {
                    continue;
                };
                retour.remis.extend(a.faits);
                let laisses = a.refuses.into_iter().map(|r| (r.chemin, r.raison));
                retour.laisses.extend(laisses);
            }
            retour
        });
        retour.await.ok().filter(|r| !r.remis.is_empty())
    }

    /// L'humain donne son avis sur l'aperçu de `nom` : un message de lui dans
    /// le fil, pour l'agent concerné. « Annuler » remet d'abord les fichiers
    /// du dernier tour de cet agent, si leurs versions sont gardées.
    pub(crate) async fn donner_avis(
        &self,
        actor: &Actor,
        nom: &str,
        reponse: Reponse<'_>,
        texte: &str,
        images: Vec<ImageRef>,
    ) {
        let Some(e) = self.derniere_execution(nom) else {
            return;
        };
        let choix = reponse.choix;
        let demande = self.atelier.table.lock().unwrap().avis.remove(nom);
        let agents = self.chat().project().map(|p| p.agents).unwrap_or_default();
        let agent = interlocuteur(&agents, demande.as_ref(), &e);
        let retour = match &agent {
            Some((qui, _)) if choix == ChoixAvis::Annuler => {
                self.annuler_dernier_tour(qui, &actor.name).await
            }
            _ => None,
        };
        let tests = self.juger_versions(nom, reponse, texte).await;
        let fil = agent.as_ref().map_or(MAIN_CHANNEL, |(qui, _)| qui.fil());
        let fil = self.chat().fil_ou_principal(fil);
        let agent = agent.map(|(_, a)| a.name.as_str());
        let texte = message(agent, nom, choix, retour.as_ref(), &tests, texte);
        self.chat().say(actor, &fil, &texte, Vec::new(), images);
        self.annoncer_recettes();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_opinion_is_a_plain_message_for_its_agent() {
        assert_eq!(
            message(Some("Œil"), MONTRER, ChoixAvis::Bon, None, "", " "),
            "@Œil Mon avis sur l'aperçu : c'est bon."
        );
        assert_eq!(
            message(
                None,
                "site",
                ChoixAvis::Changer,
                None,
                " Coupés.",
                " Plus grand.\n"
            ),
            "Mon avis sur l'aperçu « site » : à changer. Coupés.\n\nPlus grand."
        );
        assert!(
            message(None, MONTRER, ChoixAvis::Annuler, None, "", "")
                .contains("annule ton dernier changement")
        );
    }

    #[test]
    fn variants_are_two_or_three_named_pages() {
        let lire = |v: Value| variantes(&json!({ "variantes": v }));
        assert_eq!(variantes(&json!({})), Ok(vec![]));
        let a = json!({ "nom": " A ", "chemin": "/a" });
        let b = json!({ "nom": "B", "chemin": "/?b" });
        let l = lire(json!([a, b])).unwrap();
        let vues: Vec<_> = l.iter().map(|v| (&*v.nom, &*v.chemin)).collect();
        assert_eq!(vues, [("A", "/a"), ("B", "/?b")]);
        assert_ne!(l[0].id, l[1].id);
        let long = |n| json!({ "nom": "x".repeat(n), "chemin": "/" });
        assert!(lire(json!([a, b, long(40)])).is_ok());
        for faux in [
            json!("a"),
            json!([]),
            json!([a]),
            json!([a, b, long(1), long(2)]),
            json!([a, a]),
            json!([a, long(41)]),
            json!([a, long(0)]),
            json!([a, { "nom": "C" }]),
            json!([a, { "nom": "C", "chemin": "http://x" }]),
        ] {
            assert!(lire(faux.clone()).is_err(), "{faux}");
        }
    }

    #[test]
    fn a_change_already_undone_is_told_to_its_agent() {
        let mut r = Retour {
            remis: ["b".into(), "a".into()].into(),
            laisses: vec![],
        };
        assert_eq!(
            message(
                Some("Œil"),
                MONTRER,
                ChoixAvis::Annuler,
                Some(&r),
                "",
                "Trop vif."
            ),
            "@Œil Mon avis sur l'aperçu : ton dernier changement est annulé. Binome a remis comme avant : a, b. Relis ces fichiers avant d'y toucher, et ne refais pas ce changement.\n\nTrop vif."
        );
        r.laisses = vec![("c".into(), "changé".into()), ("d".into(), "parti".into())];
        assert!(
            message(None, "site", ChoixAvis::Annuler, Some(&r), "", "").contains(
                ": a, b. Laissé tel quel, à remettre toi-même : c (changé), d (parti). Relis"
            )
        );
        assert_eq!(
            message(None, MONTRER, ChoixAvis::Bon, Some(&r), "", ""),
            "Mon avis sur l'aperçu : c'est bon."
        );
    }
}
