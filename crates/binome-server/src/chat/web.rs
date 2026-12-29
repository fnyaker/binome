//! Lire le web sans demander chaque site (`docs/recherche.md` § 3) : ce que
//! l'humain accorde aux chercheurs d'une recherche, le temps qu'elle dure. Le
//! PC, le réseau local et les domaines bloqués restent fermés.

use binome_store::reseau::{Rules, Verdict};

use super::{Chat, Inner};
use crate::reseau::{est_du_reseau_local, est_le_pc};

/// Un site d'Internet, ni le PC ni le réseau local.
fn public(host: &str) -> bool {
    !est_le_pc(host) && !est_du_reseau_local(host)
}

/// Le site qu'un harness veut lire, d'après le titre de sa demande.
fn site(titre: &str) -> Option<String> {
    let url = titre
        .split_whitespace()
        .find_map(|mot| reqwest::Url::parse(mot.trim_matches(['"', '`'])).ok())?;
    let host = url
        .host_str()
        .filter(|_| url.scheme().starts_with("http"))?;
    Some(host.trim_matches(['[', ']']).to_string())
}

impl Chat {
    /// Cet agent jetable lit le web jusqu'à ce qu'il parte.
    pub(crate) fn ouvrir_le_web(&self, agent_id: &str) {
        let mut agents = self.inner.lit_le_web.lock().unwrap();
        agents.insert(agent_id.to_string());
    }
}

impl Inner {
    /// Ce site, dans aucune liste, est-il ouvert à cet agent ?
    pub(super) fn web_ouvert(&self, agent_id: &str, host: &str) -> bool {
        public(host) && self.lit_le_web.lock().unwrap().contains(agent_id)
    }

    /// La demande d'un harness pour chercher sur le web, ou y lire une page,
    /// est-elle accordée d'avance ? `titre` dit laquelle.
    pub(super) fn web_accorde(&self, agent_id: &str, outil: &str, titre: &str) -> bool {
        match outil {
            "WebSearch" => self.lit_le_web.lock().unwrap().contains(agent_id),
            "WebFetch" => site(titre)
                .is_some_and(|h| self.web_ouvert(agent_id, &h) && !self.site_bloque(agent_id, &h)),
            _ => false,
        }
    }

    /// L'humain a-t-il mis ce site en liste noire ? Dans le doute, oui.
    fn site_bloque(&self, agent_id: &str, host: &str) -> bool {
        let Ok(projet) = self.store.project(&self.project_id) else {
            return true;
        };
        let Some(agent) = projet.agents.iter().find(|a| a.id == agent_id) else {
            return true;
        };
        let droits = self.effective(&projet, Some(&agent.overrides));
        Rules::of(&droits, &agent.harness).verdict(host) == Verdict::Blocked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_to_read_is_found_in_the_title() {
        for (titre, attendu) in [
            ("Fetch https://exemple.fr/a?b=1", Some("exemple.fr")),
            ("`http://exemple.fr`", Some("exemple.fr")),
            ("\"https://exemple.fr:8443/x\"", Some("exemple.fr")),
            ("Fetch http://[::1]/", Some("::1")),
            ("Fetch", None),
            ("Fetch exemple.fr", None),
            ("ftp://exemple.fr/a", None),
            ("file:///etc/passwd", None),
        ] {
            assert_eq!(site(titre).as_deref(), attendu, "{titre}");
        }
    }

    #[test]
    fn the_computer_and_the_local_network_are_not_the_web() {
        assert!(public("exemple.fr") && public("93.184.215.14"));
        for host in [
            "localhost",
            "127.0.0.1",
            "::1",
            "192.168.1.1",
            "imprimante.local",
        ] {
            assert!(!public(host), "{host}");
        }
    }
}
