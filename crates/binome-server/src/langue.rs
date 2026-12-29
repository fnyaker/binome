//! La langue de Binome (voir `docs/langues.md`) : une seule à la fois, pour la
//! page, les messages du moteur et ce que lisent les agents. Le premier
//! navigateur qui ouvre Binome la choisit ; les réglages la changent.

use axum::http::{HeaderMap, header};
use binome_langue::{choisir, connue, langue, preferee, tr};
use binome_store::settings::Settings;

use crate::AppState;

/// Sans réglage, avant qu'un navigateur ait dit la sienne.
const PAR_DEFAUT: &str = "en";

/// Refuse une langue que Binome ne parle pas.
pub fn verifier(code: Option<&str>) -> Result<(), String> {
    match code {
        Some(c) if !connue(c) => Err(tr!("Binome ne parle pas la langue « {c} ».")),
        _ => Ok(()),
    }
}

/// Prend la langue des réglages, s'ils en disent une.
pub fn poser(reglages: &Settings) {
    if let Some(code) = &reglages.language {
        choisir(code);
    }
}

/// La langue au lancement du programme : celle des réglages, sinon celle du
/// système (`fr_FR.UTF-8`). Un PC relié à un serveur n'ouvre jamais la page qui
/// la fixerait.
pub fn de_depart(reglages: &Settings, systeme: Option<&str>) {
    let code = systeme.and_then(|s| s.split(['_', '.', '@']).next());
    choisir(code.filter(|c| connue(c)).unwrap_or(PAR_DEFAUT));
    poser(reglages);
}

/// La langue de la page qu'un navigateur ouvre. Le premier qui en demande une
/// que Binome parle la fixe, pour que la page, le moteur et les agents parlent
/// la même, et qu'un autre appareil ne la change pas.
pub fn de_la_page(s: &AppState, entetes: &HeaderMap) -> &'static str {
    let demandee = entetes
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .and_then(preferee);
    if let Some(code) = demandee
        && let Ok(mut reglages) = s.store().settings()
        && reglages.language.is_none()
    {
        reglages.language = Some(code.to_string());
        match s.store().save_settings(&reglages) {
            Ok(()) => poser(&reglages),
            Err(e) => tracing::warn!("langue non enregistrée : {e}"),
        }
    }
    langue().code
}

/// La page, avec sa langue : l'interface l'y lit (`web/src/entree.ts`).
pub fn dans_la_page(page: &[u8], code: &str) -> Vec<u8> {
    match std::str::from_utf8(page) {
        Ok(p) => p
            .replacen("<html lang=\"fr\"", &format!("<html lang=\"{code}\""), 1)
            .into_bytes(),
        Err(_) => page.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_langue_inconnue_se_refuse() {
        assert_eq!(verifier(None), Ok(()));
        assert_eq!(verifier(Some("en")), Ok(()));
        assert_eq!(
            verifier(Some("tlh")),
            Err("Binome ne parle pas la langue « tlh ».".into())
        );
    }

    #[test]
    fn la_page_porte_sa_langue() {
        let page = b"<html lang=\"fr\"><p lang=\"fr\">";
        assert_eq!(
            dans_la_page(page, "en"),
            b"<html lang=\"en\"><p lang=\"fr\">"
        );
        assert_eq!(dans_la_page(b"\xff", "en"), b"\xff");
    }
}
