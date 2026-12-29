//! Les propositions : l'humain montre à un agent ce qu'il voudrait changer
//! dans un fichier ; l'agent accepte, et Binome fusionne, ou refuse.

use binome_langue::tr;
use binome_store::versions::{EtatProposition, Proposition};

use super::actions::{Base, verifier_taille};
use super::lecture::situer_pour_ecrire;
use super::tours::maintenant;
use super::{Code, Echec, fusion, introuvable, invalide};

/// Le mot qui accompagne une proposition, en caractères.
const MAX_COMMENTAIRE: usize = 4000;
/// La réponse de l'agent, en caractères.
const MAX_REPONSE: usize = 1000;
/// La différence envoyée à l'agent, en caractères.
const MAX_DIFFERENCE: usize = 20_000;

/// Ce que l'humain propose.
pub(crate) struct Demande<'a> {
    pub(crate) chemin: &'a str,
    /// Le texte d'où il est parti ; `None` : un fichier à créer.
    pub(crate) base: Option<&'a Base>,
    pub(crate) texte: &'a str,
    pub(crate) commentaire: &'a str,
    /// L'id et le nom de l'agent.
    pub(crate) agent: (&'a str, &'a str),
    pub(crate) nom: &'a str,
}

/// La décision d'un agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    Appliquer,
    Refuser,
}

fn couper(texte: &str, max: usize) -> String {
    texte.trim().chars().take(max).collect()
}

fn inconnue(id: i64) -> Echec {
    introuvable(tr!("Aucune proposition n° {id}."))
}

/// Ce que l'agent reçoit.
fn message(p: &Proposition, agent: &str, difference: &str) -> String {
    let mut texte = if p.base.is_none() {
        tr!(
            "@{agent} Je te propose de créer `{}` (proposition n° {}).",
            p.chemin,
            p.id
        )
    } else {
        tr!(
            "@{agent} Je te propose un changement dans `{}` (proposition n° {}).",
            p.chemin,
            p.id
        )
    };
    if !p.commentaire.is_empty() {
        texte.push_str(&format!("\n\n{}", p.commentaire));
    }
    // Un texte qui contient des ``` ne ferme pas le bloc.
    let mut cloture = String::from("```");
    while difference.contains(&cloture) {
        cloture.push('`');
    }
    texte.push_str(&tr!(
        "\n\n{cloture}diff\n{difference}\n{cloture}\n\nRéponds avec l'outil repondre_proposition : id {}, decision « appliquer » (Binome l'écrit dans le fichier) ou « refuser », et un mot d'explication.",
        p.id
    ));
    texte
}

impl Code {
    pub(crate) fn propositions(&self) -> Result<Vec<Proposition>, Echec> {
        self.avec(|h| Ok(h.propositions()?))
    }

    /// Range une proposition. Rend aussi le message à donner à l'agent.
    pub(crate) fn proposer(&self, d: &Demande) -> Result<(Proposition, String), Echec> {
        verifier_taille(d.texte)?;
        let avant = d.base.map_or("", |b| b.texte.as_str());
        verifier_taille(avant)?;
        let r = self.reglages_pour_ecrire()?;
        let lieu = situer_pour_ecrire(&r.racines, d.chemin)?;
        if d.base.is_some_and(|b| b.texte == d.texte) {
            return Err(invalide(tr!("Cette proposition ne change rien.")));
        }
        let (plus, moins) = fusion::compter(avant, d.texte);
        let mut p = Proposition {
            id: 0,
            chemin: lieu.chemin(),
            commentaire: couper(d.commentaire, MAX_COMMENTAIRE),
            agent: d.agent.0.to_string(),
            etat: EtatProposition::Attente,
            reponse: None,
            quand: maintenant(),
            plus,
            moins,
            nom: d.nom.trim().to_string(),
            base: d.base.map(|b| b.texte.clone()),
            texte: d.texte.to_string(),
        };
        p.id = self.avec(|h| Ok(h.proposer(&p)?))?;
        self.annoncer(Some(Vec::new()), false, true);
        let difference = fusion::difference(avant, d.texte, MAX_DIFFERENCE);
        let message = message(&p, d.agent.1, difference.trim_end());
        Ok((p, message))
    }

    /// L'agent `agent` répond à une proposition qui lui est faite.
    pub(crate) fn repondre(
        &self,
        agent: &str,
        id: i64,
        decision: Decision,
        mot: &str,
    ) -> Result<Proposition, Echec> {
        let p = self.avec(|h| h.proposition(id)?.ok_or_else(|| inconnue(id)))?;
        if p.agent != agent {
            return Err(invalide(tr!(
                "Cette proposition est faite à un autre agent."
            )));
        }
        if p.etat != EtatProposition::Attente {
            return Err(invalide(tr!("Cette proposition n'attend plus de réponse.")));
        }
        let etat = match decision {
            Decision::Refuser => EtatProposition::Refusee,
            Decision::Appliquer => {
                self.appliquer(&p.chemin, &p.texte, p.base.as_deref(), &p.nom)
                    .map_err(|e| match e {
                        Echec::Conflit(_) => invalide(tr!(
                            "« {} » a changé depuis, au même endroit : rien n'est écrit, la proposition attend toujours. Reprends toi-même ce qu'elle apporte dans le fichier, puis réponds « refuser » en disant ce que tu as repris.",
                            p.chemin
                        )),
                        refus => refus,
                    })?;
                EtatProposition::Appliquee
            }
        };
        let mot = couper(mot, MAX_REPONSE);
        let mot = (!mot.is_empty()).then_some(mot);
        self.avec(|h| Ok(h.repondre(id, etat, mot.as_deref())?))?;
        self.annoncer(Some(Vec::new()), false, true);
        Ok(Proposition {
            etat,
            reponse: mot,
            ..p
        })
    }

    /// L'humain retire une proposition en attente, ou efface une ancienne.
    pub(crate) fn retirer_proposition(&self, id: i64) -> Result<(), Echec> {
        self.reglages_pour_ecrire()?;
        self.avec(|h| {
            let p = h.proposition(id)?.ok_or_else(|| inconnue(id))?;
            if p.etat == EtatProposition::Attente {
                h.repondre(id, EtatProposition::Retiree, None)?;
            } else {
                h.effacer_proposition(id)?;
            }
            Ok(())
        })?;
        self.annoncer(Some(Vec::new()), false, true);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
