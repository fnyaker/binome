//! Ce que le rôle d'un agent change (voir `docs/roles.md`) : sa consigne, et
//! ses droits quand le rôle est en lecture seule.

use binome_langue::{texte, tr};
use binome_store::roles::{self, Role};
use binome_store::{ProjectAgent, ProjectInfo};

use super::flux::est_jetable;
use super::securite::WRITE_TOOLS;
use super::{Chat, Inner};

/// Les outils qui écrivent, laissés à un rôle en lecture seule : parler,
/// observer, noter, regarder une page. Tout autre outil de [`WRITE_TOOLS`]
/// lui est refusé.
const EN_LECTURE: [&str; 8] = [
    "ecrire",
    "observer_element",
    "ne_plus_observer",
    "ouvrir_canal",
    "ajouter_note",
    "essayer_carte",
    "ouvrir_page",
    "agir_page",
];

/// La réponse à un outil refusé.
pub(crate) const LECTURE_SEULE: &str = texte!(
    "Ton rôle est en lecture seule : tu ne changes ni les fichiers, ni les cartes, ni Git. Écris ce qu'il faudrait faire à l'humain ou à un autre agent."
);

/// Un rôle en lecture seule a-t-il droit à cet outil ?
pub(crate) fn permis(outil: &str) -> bool {
    !WRITE_TOOLS.contains(&outil) || EN_LECTURE.contains(&outil)
}

/// Ce que la consigne ajoute pour un rôle.
fn consigne(role: &Role) -> String {
    let mut texte = tr!("Ton rôle : {}.", role.name.trim());
    let prompt = role.prompt.trim();
    if !prompt.is_empty() {
        texte.push(' ');
        texte.push_str(prompt);
    }
    if role.read_only {
        texte.push_str(tr!(" Tu es en lecture seule : ne change ni les fichiers du projet, ni ses cartes, ni Git, même par une commande."));
    }
    texte
}

impl Inner {
    /// Le rôle d'un agent, s'il en a un qui existe encore.
    pub(super) fn role_de(&self, agent: &ProjectAgent) -> Option<Role> {
        agent.role.as_ref()?;
        let settings = self.store.settings().unwrap_or_default();
        roles::de(&settings.roles, agent.role.as_deref())
            .cloned()
            .or_else(|| {
                // Un flux livré garde ses rôles, même retirés des réglages.
                let livres = est_jetable(agent).then(roles::livres)?;
                roles::de(&livres, agent.role.as_deref()).cloned()
            })
    }

    /// Le rôle d'un agent lui interdit-il de changer le projet ?
    pub(super) fn en_lecture(&self, project: &ProjectInfo, agent_id: &str) -> bool {
        project
            .agents
            .iter()
            .find(|a| a.id == agent_id)
            .and_then(|a| self.role_de(a))
            .is_some_and(|r| r.read_only)
    }

    /// La consigne de travail, avec celle du rôle.
    pub(super) fn avec_role(&self, agent: &ProjectAgent, travail: String) -> String {
        match self.role_de(agent) {
            Some(role) => format!("{travail}\n\n{}", consigne(&role)),
            None => travail,
        }
    }
}

impl Chat {
    pub(crate) fn lecture_seule(&self, agent_id: &str) -> bool {
        self.project()
            .is_some_and(|p| self.inner.en_lecture(&p, agent_id))
    }

    /// Le rôle d'une étape de flux : un rôle des réglages, sinon un rôle livré
    /// en lecture seule, que l'humain a pu retirer des siens.
    pub(crate) fn role_d_etape(&self, base: &ProjectAgent, nom: &str) -> Result<Role, String> {
        self.role_demande(base, nom).or_else(|e| {
            let settings = self.inner.store.settings().unwrap_or_default();
            let livres = roles::livres();
            match roles::nomme(&livres, nom) {
                Some(r) if r.read_only && roles::nomme(&settings.roles, nom).is_none() => {
                    Ok(r.clone())
                }
                _ => Err(e),
            }
        })
    }

    /// Le rôle demandé pour un sous-agent copié de `base`. Une copie n'a pas
    /// plus de droits que son modèle.
    pub(super) fn role_demande(&self, base: &ProjectAgent, nom: &str) -> Result<Role, String> {
        let settings = self.inner.store.settings().unwrap_or_default();
        let Some(role) = roles::nomme(&settings.roles, nom) else {
            let noms: Vec<&str> = settings.roles.iter().map(|r| r.name.trim()).collect();
            return Err(tr!(
                "Rôle inconnu : « {} ». Rôles : {}.",
                nom.trim(),
                if noms.is_empty() {
                    tr!("aucun||rôle").into()
                } else {
                    noms.join(", ")
                }
            ));
        };
        if !role.read_only && self.inner.role_de(base).is_some_and(|r| r.read_only) {
            return Err(tr!(
                "« {} » est en lecture seule : sa copie ne peut pas être « {} », qui écrit.",
                base.name.trim(),
                role.name.trim()
            ));
        }
        Ok(role.clone())
    }

    /// Les rôles qu'un agent peut donner, pour `lister_agents`.
    pub(super) fn ligne_des_roles(&self) -> Option<String> {
        let settings = self.inner.store.settings().ok()?;
        let noms: Vec<&str> = settings.roles.iter().map(|r| r.name.trim()).collect();
        (!noms.is_empty()).then(|| tr!("Rôles à donner à un sous-agent : {}.", noms.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_only_role_talks_and_notes_but_changes_nothing() {
        for outil in ["ecrire", "ajouter_note", "lire_canevas", "lister_agents"] {
            assert!(permis(outil), "{outil}");
        }
        for outil in [
            "commiter",
            "creer_carte",
            "supprimer_element",
            "lancer_flux",
            "creer_sous_agent",
        ] {
            assert!(!permis(outil), "{outil}");
        }
        // Chaque exception est bien un outil qui écrit.
        assert!(EN_LECTURE.iter().all(|o| WRITE_TOOLS.contains(o)));
    }

    #[test]
    fn the_role_is_told_with_its_rights() {
        let mut role = Role {
            id: "x".into(),
            name: " Relecteur ".into(),
            prompt: "Relis. ".into(),
            advised: None,
            read_only: false,
        };
        assert_eq!(consigne(&role), "Ton rôle : Relecteur. Relis.");
        role.prompt.clear();
        role.read_only = true;
        let dit = consigne(&role);
        assert!(
            dit.starts_with("Ton rôle : Relecteur. Tu es en lecture seule"),
            "{dit}"
        );
    }
}
