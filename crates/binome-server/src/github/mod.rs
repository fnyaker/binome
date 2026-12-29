//! Les demandes de fusion de GitHub dans la carte Code (voir `docs/code.md`,
//! § 7). Tout part du moteur, avec l'accès que l'humain a relié
//! ([`crate::connexions`]) : ni l'interface ni les agents ne voient le jeton.

pub(crate) mod api;
mod client;
mod demandes;
mod lecture;

/// Le nom du service dans la garde des connexions.
pub(crate) const SERVICE: &str = "github";
/// L'API de github.com.
pub(crate) const API: &str = "https://api.github.com";

impl crate::AppState {
    /// Un autre GitHub que le vrai (tests).
    pub fn set_github(&self, api: impl Into<String>) {
        *self.inner.github.lock().unwrap() = api.into();
    }

    fn github(&self) -> String {
        self.inner.github.lock().unwrap().clone()
    }
}
