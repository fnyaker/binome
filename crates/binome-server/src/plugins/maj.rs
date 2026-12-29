//! Les plugins publiés avec Binome se mettent à jour seuls (`docs/plugins.md`
//! § 7), avec la vérification du jour. Une version qui demande plus de droits
//! attend l'accord de l'humain.

use std::io::BufReader;

use binome_langue::tr;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::catalogue::Propose;
use super::depot::{Depot, Installe};
use super::paquet::Fiche;
use super::{joindre, permise, recevoir};
use crate::AppState;
use crate::echange::archive::MAX_RECU;

const MAX_CATALOGUE: u64 = 1024 * 1024;

/// Ce qu'une mise à jour qui attend demande de plus que la version installée.
pub(crate) fn en_plus(depot: &Depot, p: &Propose) -> Vec<String> {
    let avant = depot.remplacee_par(p);
    let neuf = depot.en_attente(&p.empreinte);
    avant
        .zip(neuf)
        .map_or(Vec::new(), |(avant, neuf)| neuf.droits_en_plus(&avant))
}

/// Cette version peut-elle venir seule ? Il faut avoir lu ses droits : pendant
/// que la page reprend le même paquet, il n'est un instant plus là.
pub(crate) fn sans_accord(depot: &Depot, p: &Propose) -> bool {
    depot
        .remplacee_par(p)
        .zip(depot.en_attente(&p.empreinte))
        .is_some_and(|(avant, neuf)| neuf.droits_en_plus(&avant).is_empty())
}

/// Installe un paquet mis de côté ; s'il en remplace un, ses projets le suivent.
pub(crate) fn installer(
    depot: &Depot,
    proposes: &[Propose],
    empreinte: &str,
) -> Result<Installe, String> {
    let avant = proposes
        .iter()
        .find(|p| p.empreinte == empreinte)
        .and_then(|p| depot.remplacee_par(p));
    let le = OffsetDateTime::now_utc().format(&Rfc3339);
    let i = depot.installer(empreinte, le.unwrap_or_default())?;
    if let Some(avant) = avant {
        depot.remplacer(&avant, &i.fiche)?;
    }
    tracing::info!(plugin = %i.fiche.nom, version = %i.fiche.version, "plugin installé");
    Ok(i)
}

/// Télécharge un plugin proposé et le met de côté ; il doit être exactement celui
/// annoncé.
pub(crate) async fn prendre(s: &AppState, p: Propose) -> Result<Fiche, String> {
    let url = reqwest::Url::parse(&p.adresse).map_err(|e| e.to_string())?;
    let vers = tempfile::tempfile_in(s.store().root()).map_err(|e| e.to_string())?;
    let f = recevoir(joindre(url).await?, vers, MAX_RECU).await?;
    let s = s.clone();
    let lu = tokio::task::spawn_blocking(move || {
        let depot = Depot::de(s.store());
        let fiche = depot.examiner_zip(BufReader::new(f), Some(p.adresse))?;
        if fiche.empreinte != p.empreinte {
            depot.oublier(&fiche.empreinte);
            return Err(
                tr!("Ce qui est arrivé n'est pas le plugin annoncé : il est refusé.").into(),
            );
        }
        Ok(fiche)
    });
    lu.await.map_err(|e| e.to_string())?
}

impl AppState {
    /// Lit le catalogue publié sous `base` ; sans réponse, l'ancien reste. Rien
    /// n'y est encore : ce n'est pas une panne.
    pub(crate) async fn lire_catalogue(&self, base: &str) -> Result<(), String> {
        let url = reqwest::Url::parse(&format!("{base}/catalogue.json"))
            .ok()
            .filter(permise)
            .ok_or(tr!("l'adresse du catalogue n'est pas sûre"))?;
        let r = joindre(url).await?;
        if r.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(());
        }
        let vers = tempfile::tempfile().map_err(|e| e.to_string())?;
        let mut f = recevoir(r, vers, MAX_CATALOGUE).await?;
        std::io::Seek::rewind(&mut f).map_err(|e| e.to_string())?;
        let mut lus: Vec<Propose> = serde_json::from_reader(BufReader::new(f))
            .map_err(|_| tr!("le catalogue publié est illisible").to_string())?;
        lus.retain(|p| p.fiable(base));
        Depot::de(self.store()).garder_catalogue(&lus)?;
        self.poser_plugins_proposes(lus);
        Ok(())
    }

    /// Met à jour les plugins installés qui ont plus récent dans le catalogue ;
    /// rend ce qui n'a pas marché.
    pub(crate) async fn mettre_les_plugins_a_jour(&self) -> Vec<String> {
        let _un = self.maj().plugins.lock().await;
        let mut erreurs = Vec::new();
        for p in self.plugins_proposes().iter() {
            if let Err(e) = self.mettre_a_jour(p).await {
                tracing::warn!(plugin = %p.nom, "mise à jour manquée : {e}");
                erreurs.push(tr!("Mise à jour de {} : {e}", p.titre));
            }
        }
        erreurs
    }

    async fn mettre_a_jour(&self, p: &Propose) -> Result<(), String> {
        let depot = Depot::de(self.store());
        if depot.remplacee_par(p).is_none() {
            return Ok(());
        }
        // Déjà là : il attend depuis hier un accord, ou une fin.
        if depot.en_attente(&p.empreinte).is_none() {
            prendre(self, p.clone()).await?;
        }
        if sans_accord(&depot, p) {
            installer(&depot, std::slice::from_ref(p), &p.empreinte)?;
        }
        Ok(())
    }
}
