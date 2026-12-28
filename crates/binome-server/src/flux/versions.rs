//! Les versions d'un flux (voir `docs/flux.md`, § 7) : chaque modification est
//! gardée avec son auteur, se compare au flux d'aujourd'hui et se reprend.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use binome_core::{Actor, ActorKind};
use binome_flux::Flux;
use binome_flux::doc::{self, Fiche};
use binome_flux::ecarts::{ecarts, resume};
use binome_langue::tr;
use binome_store::flux_versions::{Nouvelle, VersionFlux};
use binome_store::heritage::FLOW_VERSIONS;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::AppState;
use crate::cartes::api::Refus;
use crate::room::Room;

/// Les gestes d'un même humain dans ce délai ne font qu'une version.
const SUITE: time::Duration = time::Duration::minutes(5);
/// Ce que le journal garde d'un retour, dans toutes les langues ; [`montree`]
/// le traduit.
// pas-un-texte : un code du journal
const RETOUR: &str = "retour à la version";

/// Les flux tels qu'ils sont rangés, et ce qui a changé depuis.
#[derive(Default)]
pub(crate) struct Suivi {
    rangees: Vec<Fiche>,
    vues: Vec<Fiche>,
    /// Qui a changé `vues` ; absent : rien n'attend d'être rangé.
    auteur: Option<Actor>,
}

/// Le flux d'une version.
fn lire(v: &VersionFlux) -> Option<Flux> {
    Flux::lire(&serde_json::from_str(&v.json).ok()?).ok()
}

/// Cette version vient-elle d'être faite par la même main ?
fn se_suit(v: &VersionFlux, auteur: &Actor, maintenant: OffsetDateTime) -> bool {
    let recente = OffsetDateTime::parse(&v.at, &Rfc3339).is_ok_and(|t| maintenant - t < SUITE);
    recente
        && auteur.kind == ActorKind::Human
        && v.actor_id == auteur.id
        && !v.summary.starts_with(RETOUR)
}

/// La version `n` à laquelle ce geste revient.
fn revenue_a(geste: &str) -> Option<&str> {
    geste.strip_prefix(RETOUR)?.strip_prefix(' ')
}

/// Une version telle que l'humain la lit.
fn montree(mut v: VersionFlux) -> VersionFlux {
    if let Some(n) = revenue_a(&v.summary) {
        v.summary = tr!("retour à la version {n}");
    }
    v
}

impl Room {
    /// À l'ouverture : les flux d'aujourd'hui, dont rien n'est à ranger.
    pub(super) fn suivre_les_versions(&self) {
        let fiches = self.fiches_flux();
        *self.flux.versions.lock().unwrap() = Suivi {
            vues: fiches.clone(),
            rangees: fiches,
            auteur: None,
        };
    }

    /// `auteur` vient de changer un flux. Ce qu'un autre avait fait juste avant
    /// se range d'abord, à son nom.
    pub(crate) fn flux_touche(&self, auteur: &Actor) {
        let fiches = self.fiches_flux();
        let mut suivi = self.flux.versions.lock().unwrap();
        if suivi.auteur.as_ref().is_some_and(|a| a.id != auteur.id) {
            self.ranger(&mut suivi, None);
        }
        // Un accord se range tout de suite : il vaut pour ce contenu-là, et une
        // modification qui le suivrait de près le ferait oublier.
        let accord = fiches.iter().any(|f| {
            let avant = suivi.vues.iter().find(|a| a.id == f.id);
            avant.is_some_and(|a| a.a_valider != f.a_valider)
        });
        suivi.vues = fiches;
        suivi.auteur = Some(auteur.clone());
        if accord {
            self.ranger(&mut suivi, None);
        }
    }

    /// Le calme est revenu : ce qui a changé fait une version.
    pub(super) fn ranger_les_versions(&self) {
        self.ranger(&mut self.flux.versions.lock().unwrap(), None);
    }

    fn ranger(&self, suivi: &mut Suivi, geste: Option<&str>) {
        let Some(auteur) = suivi.auteur.take() else {
            return;
        };
        let garder = self
            .chat()
            .effective_project()
            .map_or(FLOW_VERSIONS.defaut, |p| p.flow_versions);
        for f in &suivi.vues {
            let avant = suivi.rangees.iter().find(|a| a.id == f.id);
            let rangee = self.ranger_version(avant, f, &auteur, geste, garder);
            if let Err(e) = rangee {
                tracing::warn!("version du flux non enregistrée : {e}");
            }
        }
        suivi.rangees = suivi.vues.clone();
    }

    fn ranger_version(
        &self,
        avant: Option<&Fiche>,
        f: &Fiche,
        auteur: &Actor,
        geste: Option<&str>,
        garder: u32,
    ) -> binome_store::Result<()> {
        let change = avant.map(|a| ecarts(&a.flux, &f.flux));
        let journal = self.journal();
        if change.as_ref().is_some_and(Vec::is_empty) {
            // Le même contenu : seul l'accord de l'humain a pu changer.
            if avant.is_some_and(|a| a.a_valider != f.a_valider) {
                journal.flux_version_a_valider(&f.id, f.a_valider)?;
            }
            return Ok(());
        }
        let versions = journal.flux_versions(&f.id)?;
        let derniere = versions.first();
        let meme = |v: &VersionFlux, f: &Flux| lire(v).is_some_and(|l| ecarts(&l, f).is_empty());
        let json = f.flux.interne().to_string();
        let mut neuve = Nouvelle {
            actor_id: &auteur.id,
            actor_name: &auteur.name,
            agent: auteur.kind == ActorKind::Agent,
            summary: "",
            a_valider: f.a_valider,
            json: &json,
        };
        // Un flux d'avant le suivi, ou changé pendant qu'il était éteint.
        let connue = |a: &&Fiche| !derniere.is_some_and(|v| meme(v, &a.flux));
        let manque = avant.filter(connue);
        if let Some(a) = manque {
            let etat = Nouvelle {
                actor_id: "",
                actor_name: "",
                agent: false,
                summary: tr!("état d'avant"),
                a_valider: a.a_valider,
                json: &a.flux.interne().to_string(),
            };
            journal.flux_version_ajouter(&f.id, &etat, garder)?;
        }
        let maintenant = OffsetDateTime::now_utc();
        let suite = derniere
            .filter(|v| geste.is_none() && manque.is_none() && se_suit(v, auteur, maintenant));
        if let Some(v) = suite {
            let precedente = versions.get(1).and_then(lire);
            let depuis = precedente.map(|p| ecarts(&p, &f.flux));
            if depuis.as_ref().is_some_and(Vec::is_empty) {
                return journal.flux_version_oublier(&f.id, v.n);
            }
            let dit = depuis.map_or_else(|| v.summary.clone(), |e| resume(&e));
            neuve.summary = &dit;
            return journal.flux_version_recrire(&f.id, v.n, &neuve);
        }
        let dit = match (geste, &change) {
            (Some(g), _) => g.to_string(),
            (None, Some(e)) => resume(e),
            (None, None) => tr!("création").into(),
        };
        neuve.summary = &dit;
        journal.flux_version_ajouter(&f.id, &neuve, garder)
    }

    /// L'humain remet le flux à sa version `n` : une version de plus.
    fn revenir_a(&self, humain: &Actor, flux: &str, n: u32) -> Result<(), String> {
        self.ranger_les_versions();
        let f = self.fiche_flux(flux)?;
        let lue = self.journal().flux_version(&f.id, n);
        let version = lue.ok().flatten().ok_or(tr!("Pas de version {n}."))?;
        let mut voulu = lire(&version).ok_or(tr!("Cette version ne se lit plus."))?;
        let pris = |x: &Fiche| x.id != f.id && x.flux.slug() == voulu.slug();
        if self.fiches_flux().iter().any(pris) {
            voulu.nom = f.flux.nom.clone();
        }
        // Écrite par un agent et jamais acceptée : elle attend toujours.
        let auteur = (version.agent && version.a_valider)
            .then_some((version.actor_id.as_str(), version.actor_name.as_str()));
        let geste = format!("{RETOUR} {n}");
        let montre = tr!("retour à la version {n}");
        self.edit(
            humain,
            &tr!("flux {} : {geste}", voulu.nom, geste = montre),
            |d| {
                doc::remplacer(d, &f.id, &voulu)?;
                doc::signer(d, &f.id, auteur, version.a_valider)
            },
        )
        .map_err(|e| e.to_string())?;
        self.ranger(&mut self.flux.versions.lock().unwrap(), Some(&geste));
        Ok(())
    }
}

fn introuvable(texte: impl ToString) -> Refus {
    Refus(StatusCode::NOT_FOUND, texte.to_string())
}

/// `GET …/flux/{flux}/versions` : la plus récente d'abord.
pub(crate) async fn lister(
    State(s): State<AppState>,
    Path((projet, flux)): Path<(String, String)>,
) -> Result<Json<Vec<VersionFlux>>, Refus> {
    let room = s.room_prete(&projet).await?;
    let f = room.fiche_flux(&flux).map_err(introuvable)?;
    room.ranger_les_versions();
    let versions = room.journal().flux_versions(&f.id);
    let versions = versions.map_err(introuvable)?;
    Ok(Json(versions.into_iter().map(montree).collect()))
}

/// `GET …/flux/{flux}/versions/{n}` : le flux tel qu'il était, et ce qui a
/// changé depuis.
pub(crate) async fn une(
    State(s): State<AppState>,
    Path((projet, flux, n)): Path<(String, String, u32)>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    let f = room.fiche_flux(&flux).map_err(introuvable)?;
    let lue = room.journal().flux_version(&f.id, n).ok().flatten();
    let v = lue.ok_or_else(|| introuvable(tr!("Pas de version {n}.")))?;
    let avant = lire(&v).ok_or_else(|| introuvable(tr!("Cette version ne se lit plus.")))?;
    Ok(Json(json!({
        "version": montree(v),
        "flux": avant.interne(),
        "ecarts": ecarts(&avant, &f.flux),
    })))
}

/// `POST …/flux/{flux}/versions/{n}/retour` (l'humain qui revient)
pub(crate) async fn retour(
    State(s): State<AppState>,
    Path((projet, flux, n)): Path<(String, String, u32)>,
    Json(humain): Json<Actor>,
) -> Result<StatusCode, Refus> {
    let room = s.room_prete(&projet).await?;
    room.revenir_a(&crate::ws::sanitize(humain), &flux, n)
        .map_err(|e| Refus(StatusCode::CONFLICT, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_human_soon_after_goes_on_with_a_version() {
        let t = OffsetDateTime::parse("2026-01-01T10:00:00Z", &Rfc3339).unwrap();
        let v = VersionFlux {
            n: 1,
            at: "2026-01-01T10:00:00Z".into(),
            actor_id: "h".into(),
            actor_name: "Maître".into(),
            agent: false,
            summary: "nom".into(),
            a_valider: false,
            json: "{}".into(),
        };
        let qui = |id: &str, kind| Actor {
            id: id.into(),
            name: "x".into(),
            kind,
        };
        let h = qui("h", ActorKind::Human);
        assert!(se_suit(&v, &h, t + SUITE - time::Duration::SECOND));
        assert!(!se_suit(&v, &h, t + SUITE));
        assert!(!se_suit(&v, &qui("i", ActorKind::Human), t));
        assert!(!se_suit(&v, &qui("h", ActorKind::Agent), t));
        let dit = |summary: &str| VersionFlux {
            summary: summary.into(),
            ..v.clone()
        };
        assert!(!se_suit(&dit("retour à la version 2"), &h, t));
        assert_eq!(revenue_a(&format!("{RETOUR} 12")), Some("12"));
        assert_eq!(revenue_a("création"), None);
        let revenue = dit("retour à la version 2");
        assert_eq!(montree(revenue.clone()), revenue);
        let sans_date = VersionFlux {
            at: "hier".into(),
            ..v
        };
        assert!(!se_suit(&sans_date, &h, t));
    }
}
