//! Les modèles de projet côté moteur (voir `docs/modeles-de-projet.md`) : créer
//! un projet d'après un modèle, y ajouter des options, le garder comme modèle ;
//! les routes de l'interface et les outils `lister_options` et
//! `appliquer_option`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use binome_core::Actor;
use binome_core::apprentissage::Reglages;
use binome_core::loro::LoroDoc;
use binome_core::modeles::{Modele, Plan, identifiant};
use binome_core::projets::{
    self, AgentDeModele, Composition, MAX_NOM, ModeleDeProjet, OptionDeProjet, Recu, Titre,
};
use binome_core::protocol::{ApprovalKind, Version};
use binome_core::schema::ROOT_CANVAS;
use binome_flux::{Flux, doc as doc_flux, livres};
use binome_store::coffre::Masque;
use binome_store::heritage::{MAX_AGENT_GUIDANCE, Overrides, ProjectOptions};
use binome_store::{ProjectAgent, ProjectInfo, Settings, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::chat::securite::ARCHIVED_TOOL_TEXT;
use crate::mcp::{opt_text_arg, text_arg};
use crate::modeles::{decrire_contenu, humain};
use crate::room::Room;
use crate::{ApiError, AppState};

/// Les modèles de projet : ceux livrés, puis ceux que l'humain garde (`true` :
/// livré). Un modèle qui nomme un flux inconnu est ignoré.
fn tous(store: &Store) -> Vec<(bool, ModeleDeProjet)> {
    let gardes = store.modeles_de_projet().into_iter().map(|m| (false, m));
    projets::livres()
        .iter()
        .map(|m| (true, m.clone()))
        .chain(gardes)
        .filter(|(_, m)| {
            let flux = flux_de(m);
            let connu = |f: &String| flux.iter().any(|(id, _)| id == f);
            m.chaque().iter().all(|(_, o, _)| o.flux.iter().all(connu))
        })
        .collect()
}

/// Les flux que les options d'un modèle peuvent nommer : les siens d'abord,
/// puis ceux livrés avec Binome.
fn flux_de(m: &ModeleDeProjet) -> Vec<(String, Flux)> {
    let siens = m.modeles.iter().filter_map(|x| {
        let f = Flux::lire(x.flux.as_ref()?).ok()?;
        Some((x.id.clone(), f))
    });
    let mut out: Vec<(String, Flux)> = siens.collect();
    for (id, f) in livres::livres() {
        if !out.iter().any(|(i, _)| i == id) {
            out.push((id.into(), f));
        }
    }
    out
}

fn trouver(store: &Store, id: &str) -> Option<ModeleDeProjet> {
    let id = id.trim();
    tous(store)
        .into_iter()
        .find(|(_, m)| m.id == id)
        .map(|(_, m)| m)
}

fn modele_ou_404(store: &Store, id: &str) -> Result<ModeleDeProjet, ApiError> {
    trouver(store, id).ok_or_else(|| ApiError::NotFound(format!("modèle de projet « {id} »")))
}

/// Les flux que nomme une composition du modèle, moins ceux dont le projet a
/// déjà le nom.
fn flux_neufs(doc: &LoroDoc, modele: &ModeleDeProjet, c: &Composition) -> Vec<Flux> {
    let mut pris: Vec<String> = doc_flux::lister(doc)
        .iter()
        .map(|f| f.flux.slug())
        .collect();
    let mut neufs = Vec::new();
    for (id, flux) in flux_de(modele) {
        if c.flux.contains(&id) && !pris.contains(&flux.slug()) {
            pris.push(flux.slug());
            neufs.push(flux);
        }
    }
    neufs
}

/// Les agents d'une composition que le projet n'a pas. Ils tournent dans le
/// harness par défaut, sinon dans celui du premier agent, avec les réglages du
/// projet : un modèle ne donne qu'un nom et un rôle.
fn agents_neufs(
    s: &Settings,
    projet: &Overrides,
    presents: &[ProjectAgent],
    voulus: &[AgentDeModele],
) -> Vec<ProjectAgent> {
    let premier = presents.iter().find(|a| !a.is_subagent());
    let Some(harness) = s
        .default_harness
        .as_ref()
        .or(premier.map(|a| &a.harness))
        .filter(|_| !voulus.is_empty())
    else {
        return Vec::new();
    };
    let consigne = s.effective(projet, None).agent_guidance;
    let mut noms: Vec<String> = presents.iter().map(|a| nom_nu(&a.name)).collect();
    let mut neufs = Vec::new();
    for v in voulus {
        if noms.contains(&nom_nu(&v.nom)) {
            continue;
        }
        noms.push(nom_nu(&v.nom));
        let mut a = ProjectAgent::new(harness, s.harness(harness));
        a.name = v.nom.trim().into();
        // Son rôle s'ajoute à la consigne des autres, sans la remplacer.
        if !v.consigne.trim().is_empty() {
            let texte = format!("{}\n\n{consigne}", v.consigne.trim());
            a.overrides.agent_guidance = Some(texte.chars().take(MAX_AGENT_GUIDANCE).collect());
        }
        neufs.push(a);
    }
    neufs
}

fn nom_nu(nom: &str) -> String {
    nom.trim().to_lowercase()
}

/// Pose une composition dans le document ; rend les ids des éléments posés.
/// `flux` : ceux à créer, et s'ils attendent l'accord de l'humain.
fn poser(
    doc: &LoroDoc,
    modele: &ModeleDeProjet,
    options: &[String],
    mut c: Composition,
    flux: &[(Flux, bool)],
    agent: Option<&Actor>,
) -> binome_core::Result<Vec<String>> {
    let modeles = projets::installer(doc, &mut c.contenu, &modele.modeles)?;
    let createur = agent.map(|a| a.id.as_str());
    let ids = projets::completer(doc, ROOT_CANVAS, &c.contenu, &modeles, createur)?;
    for (f, a_valider) in flux {
        let id = doc_flux::creer(doc, f)?;
        if let Some(a) = agent {
            doc_flux::signer(doc, &id, Some((&a.id, &a.name)), *a_valider)?;
        }
    }
    projets::retenir(doc, modele, options)?;
    Ok(ids)
}

/// Donne à ces flux les agents du projet ; le premier, à défaut du leur.
fn confier(flux: &mut [Flux], agents: &[ProjectAgent]) {
    let vrais = agents.iter().filter(|a| !a.is_subagent());
    let noms: Vec<String> = vrais.map(|a| a.name.clone()).collect();
    for f in flux {
        livres::confier(f, &noms);
    }
}

// --- Créer un projet ----------------------------------------------------------

#[derive(Deserialize)]
pub(crate) struct NouveauProjet {
    name: String,
    modele: Option<String>,
    /// Absentes : celles cochées au départ.
    options: Option<Vec<String>>,
}

/// `POST /api/projects { name, modele?, options? }`.
pub(crate) async fn creer(
    State(s): State<AppState>,
    Json(d): Json<NouveauProjet>,
) -> Result<(StatusCode, Json<ProjectInfo>), ApiError> {
    let reglages = s.store().settings()?;
    let mut agents: Vec<ProjectAgent> = reglages
        .default_harness
        .iter()
        .map(|h| ProjectAgent::new(h, reglages.harness(h)))
        .collect();
    let info = match d.modele {
        None if d.options.as_ref().is_some_and(|o| !o.is_empty()) => {
            return Err(ApiError::BadRequest(
                "Choisis le modèle dont viennent les options.".into(),
            ));
        }
        None => s.store().create_project_avec(&d.name, agents, |_| Ok(()))?,
        Some(id) => {
            let modele = modele_ou_404(s.store(), &id)?;
            let voulues = d.options.unwrap_or_else(|| modele.precochees());
            let options = modele
                .choisir(&voulues, &[])
                .map_err(ApiError::BadRequest)?;
            let c = modele.composer(&options, true);
            agents.extend(agents_neufs(
                &reglages,
                &Overrides::default(),
                &agents,
                &c.agents,
            ));
            let mut flux = flux_neufs(&LoroDoc::new(), &modele, &c);
            confier(&mut flux, &agents);
            let voulus = c.reglages.clone();
            let flux: Vec<_> = flux.into_iter().map(|f| (f, false)).collect();
            let mut info = s.store().create_project_avec(&d.name, agents, |doc| {
                poser(doc, &modele, &options, c, &flux, None).map(|_| ())
            })?;
            if !voulus.est_vide() {
                info = s.store().update_project(&info.id, |p| {
                    p.overrides.apprendre(&voulus);
                })?;
            }
            if !flux.is_empty() {
                // Ouvert tout de suite : un de ses flux peut partir seul.
                if let Err(e) = s.room_prete(&info.id).await {
                    tracing::warn!(projet = %info.id, "flux du projet : {e:?}");
                }
            }
            info
        }
    };
    tracing::info!(projet = %info.id, nom = %info.name, "projet créé");
    Ok((StatusCode::CREATED, Json(info)))
}

// --- Ajouter des options ------------------------------------------------------

/// Pourquoi des options ne s'ajoutent pas.
#[derive(Debug, PartialEq)]
enum Refus {
    /// Les options demandées ne vont pas.
    Demande(String),
    /// Le projet les a déjà.
    Deja(String),
    /// Rien ne s'écrit dans ce projet.
    Ferme,
    Panne(String),
}

impl Refus {
    fn texte(self) -> String {
        match self {
            Refus::Demande(t) | Refus::Deja(t) | Refus::Panne(t) => t,
            Refus::Ferme => ARCHIVED_TOOL_TEXT.into(),
        }
    }
}

impl From<Refus> for ApiError {
    fn from(r: Refus) -> Self {
        match r {
            Refus::Demande(t) => ApiError::BadRequest(t),
            Refus::Deja(t) => ApiError::Conflict(t),
            Refus::Ferme => ApiError::Forbidden(
                "Ce projet est archivé ou en lecture seule : rien ne s'y ajoute.".into(),
            ),
            Refus::Panne(t) => ApiError::Internal(anyhow::anyhow!(t)),
        }
    }
}

/// Ce qu'un ajout a mis dans le projet. `avant` et `apres` : les versions du
/// document autour de lui, de quoi l'annuler.
#[derive(Debug, Serialize)]
pub(crate) struct Ajout {
    elements: Vec<String>,
    agents: Vec<String>,
    flux: Vec<String>,
    /// Les réglages allumés, en mots.
    reglages: Vec<String>,
    avant: Vec<Version>,
    apres: Vec<Version>,
}

/// Les options qui restent à poser parmi celles voulues ; toutes, si `encore`.
fn a_poser(
    modele: &ModeleDeProjet,
    voulues: &[String],
    posees: &[String],
    encore: bool,
) -> Result<Vec<String>, Refus> {
    if voulues.is_empty() {
        return Err(Refus::Demande("Choisis au moins une option.".into()));
    }
    let mut options = modele.choisir(voulues, posees).map_err(Refus::Demande)?;
    options.retain(|o| encore || !posees.contains(o));
    if options.is_empty() {
        let quoi = voulues.join(", ");
        return Err(Refus::Deja(format!("Le projet a déjà : {quoi}.")));
    }
    Ok(options)
}

impl Room {
    fn accepte_des_options(&self) -> Result<(), Refus> {
        if self.lecture_seule() || self.chat().is_archived() {
            return Err(Refus::Ferme);
        }
        Ok(())
    }

    /// Allume dans le projet les réglages d'apprentissage qu'il n'a pas choisis.
    fn allumer(&self, voulus: &Reglages) -> binome_store::Result<Reglages> {
        let mut change = Reglages::default();
        if !voulus.est_vide() {
            self.chat().store().update_project(&self.id, |p| {
                change = p.overrides.apprendre(voulus);
            })?;
        }
        Ok(change)
    }

    /// Ajoute des options d'un modèle : ce qui manque, en une seule écriture.
    /// `agent` : celui qui les ajoute, sinon l'humain.
    fn ajouter_options(
        &self,
        modele: &ModeleDeProjet,
        voulues: &[String],
        encore: bool,
        agent: Option<&Actor>,
    ) -> Result<Ajout, Refus> {
        self.accepte_des_options()?;
        let posees = self.read(|d| projets::posees(d, &modele.id));
        let options = a_poser(modele, voulues, &posees, encore)?;
        let panne = |e: &dyn std::fmt::Display| Refus::Panne(format!("Ajout impossible : {e}"));
        let c = modele.composer(&options, false);
        let store = self.chat().store();
        let projet = store.project(&self.id).map_err(|e| panne(&e))?;
        let reglages = store.settings().map_err(|e| panne(&e))?;
        let neufs = agents_neufs(&reglages, &projet.overrides, &projet.agents, &c.agents);
        let mut flux = self.read(|d| flux_neufs(d, modele, &c));
        confier(&mut flux, &[projet.agents, neufs.clone()].concat());
        let flux: Vec<(Flux, bool)> = flux
            .into_iter()
            .map(|f| {
                let attend = agent.is_some_and(|a| self.chat().flux_a_valider(&a.id, &f.nom));
                (f, attend)
            })
            .collect();
        let voulus = c.reglages.clone();
        let acteur = agent.cloned().unwrap_or_else(humain);
        let (elements, avant, apres) = self
            .edit_entre(&acteur, "options de projet ajoutées", |doc| {
                poser(doc, modele, &options, c, &flux, agent)
            })
            .map_err(|e| panne(&e))?;
        let agents = self.chat().ajouter_agents(neufs).map_err(|e| panne(&e))?;
        let reglages = self.allumer(&voulus).map_err(|e| panne(&e))?;
        Ok(Ajout {
            elements,
            agents,
            reglages: reglages.en_mots(),
            flux: flux.into_iter().map(|(f, _)| f.nom).collect(),
            avant,
            apres,
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct DemandeOptions {
    modele: String,
    options: Vec<String>,
    /// Repose ce qui manque d'une option déjà posée.
    #[serde(default)]
    encore: bool,
}

/// `POST /api/projects/{id}/options { modele, options, encore? }`.
pub(crate) async fn ajouter(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Json(d): Json<DemandeOptions>,
) -> Result<Json<Ajout>, ApiError> {
    let room = s.room_prete(&projet).await?;
    let modele = modele_ou_404(s.store(), &d.modele)?;
    Ok(Json(
        room.ajouter_options(&modele, &d.options, d.encore, None)?,
    ))
}

/// `GET /api/projects/{id}/modele-de-projet` : ce que le projet a reçu.
pub(crate) async fn recu(
    State(s): State<AppState>,
    Path(projet): Path<String>,
) -> Result<Json<Option<Recu>>, ApiError> {
    Ok(Json(s.room(&projet)?.read(projets::recu)))
}

// --- Les modèles --------------------------------------------------------------

/// Une option telle que l'interface la montre.
fn option_en_json(o: &OptionDeProjet, flux: &[(String, Flux)]) -> Value {
    json!({
        "id": o.id, "nom": o.nom, "description": o.description, "coche": o.coche,
        "agents": o.agents.iter().map(|a| &a.nom).collect::<Vec<_>>(),
        "flux": noms_des_flux(&o.flux, flux),
        "reglages": o.reglages.en_mots(),
        "options": o.options.iter().map(|s| option_en_json(s, flux)).collect::<Vec<_>>(),
    })
}

fn noms_des_flux(ids: &[String], flux: &[(String, Flux)]) -> Vec<String> {
    flux.iter()
        .filter(|(id, _)| ids.contains(id))
        .map(|(_, f)| f.nom.clone())
        .collect()
}

/// `GET /api/modeles-de-projet`.
pub(crate) async fn lister(State(s): State<AppState>) -> Json<Value> {
    let liste: Vec<Value> = tous(s.store())
        .iter()
        .map(|(livre, m)| {
            let flux = flux_de(m);
            json!({
                "id": m.id, "nom": m.nom, "version": m.version,
                "description": m.description, "livre": livre,
                "options": m.options.iter().map(|o| option_en_json(o, &flux)).collect::<Vec<_>>(),
            })
        })
        .collect();
    Json(json!(liste))
}

#[derive(Deserialize)]
pub(crate) struct DemandeApercu {
    modele: String,
    options: Vec<String>,
}

/// `POST /api/modeles-de-projet/apercu { modele, options }`.
pub(crate) async fn apercu(
    State(s): State<AppState>,
    Json(d): Json<DemandeApercu>,
) -> Result<Json<Plan>, ApiError> {
    modele_ou_404(s.store(), &d.modele)?
        .apercu(&d.options)
        .map(Json)
        .map_err(ApiError::BadRequest)
}

/// `DELETE /api/modeles-de-projet/{id}`.
pub(crate) async fn effacer(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if projets::livres().iter().any(|m| m.id == id) {
        return Err(ApiError::Forbidden(
            "Les modèles livrés ne s'effacent pas.".into(),
        ));
    }
    s.store().effacer_modele_de_projet(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct DemandeGarder {
    nom: String,
    #[serde(default)]
    description: String,
    /// Garde aussi l'état des cartes (tâches, lignes).
    #[serde(default)]
    etat: bool,
}

/// `POST /api/projects/{id}/modele-de-projet { nom, description, etat }` : garde
/// le projet comme modèle ; le même nom en fait une nouvelle version.
pub(crate) async fn garder(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Json(d): Json<DemandeGarder>,
) -> Result<Json<Value>, ApiError> {
    // Ses secrets sont lus : ils ne partent pas dans le modèle.
    let room = s.room_prete(&projet).await?;
    let nom = d.nom.trim();
    let id = identifiant(nom);
    if id.is_empty() || nom.chars().count() > MAX_NOM {
        return Err(ApiError::BadRequest(format!(
            "Donne au modèle un nom de {MAX_NOM} caractères au plus, avec une lettre ou un chiffre."
        )));
    }
    if projets::livres().iter().any(|m| m.id == id) {
        return Err(ApiError::BadRequest(format!(
            "« {nom} » est le nom d'un modèle livré avec Binome : choisis-en un autre."
        )));
    }
    let avant = trouver(s.store(), &id).map_or(0, |m| m.version);
    let titre = Titre {
        id: &id,
        nom,
        description: d.description.trim(),
        version: avant.saturating_add(1),
    };
    let modeles = room.modeles();
    // Un flux que l'humain n'a pas validé reste dans son projet.
    let fiches = room.fiches_flux().into_iter().filter(|f| !f.a_valider);
    let flux = fiches
        .filter(|f| !f.flux.slug().is_empty())
        .map(|f| {
            let mut f = f.flux;
            livres::detacher(&mut f);
            Modele::de_flux((&f.slug(), &f.nom, &f.description), 1, f.json())
        })
        .collect();
    let garde = room
        .read(|doc| projets::capturer(doc, &modeles, flux, &titre, d.etat))
        .and_then(|m| ModeleDeProjet::lire(&masquer(&room.chat().masque(), json!(m))))
        .map_err(ApiError::BadRequest)?;
    s.store().enregistrer_modele_de_projet(&garde)?;
    Ok(Json(json!({ "id": garde.id, "version": garde.version })))
}

/// Les secrets du coffre masqués dans tous les textes, clés comprises.
fn masquer(m: &Masque, v: Value) -> Value {
    match v {
        Value::String(t) => m.mask(&t).into(),
        Value::Array(l) => l.into_iter().map(|v| masquer(m, v)).collect(),
        Value::Object(o) => o
            .into_iter()
            .map(|(cle, v)| (m.mask(&cle), masquer(m, v)))
            .collect(),
        autre => autre,
    }
}

// --- Les outils des agents ----------------------------------------------------

pub(crate) fn tool_list() -> Vec<Value> {
    vec![
        json!({
            "name": "lister_options",
            "description": "Les options qu'on peut ajouter au projet (des cartes, des sous-canevas, des agents ou des flux prêts à servir) : celles de son modèle de projet et des autres, et celles qu'il a déjà.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "appliquer_option",
            "description": "Propose à l'humain d'ajouter au projet une option de lister_options. Pose seulement ce qui manque, à une place libre.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "option": { "type": "string", "description": "L'option, par exemple electronique ou electronique/rf." },
                    "modele": { "type": "string", "description": "Le modèle dont elle vient (par défaut, celui du projet)." }
                },
                "required": ["option"]
            }
        }),
    ]
}

/// Exécute l'outil `name` ; `None` si ce n'est pas un des siens.
pub(crate) async fn call(
    room: &Room,
    agent_id: &str,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    Some(match name {
        "lister_options" => room.chat().caller(agent_id).map(|_| {
            let recu = room.read(projets::recu);
            decrire(&tous(room.chat().store()), recu.as_ref())
        }),
        "appliquer_option" => appliquer(room, agent_id, args).await,
        _ => return None,
    })
}

fn decrire(modeles: &[(bool, ModeleDeProjet)], recu: Option<&Recu>) -> String {
    let mut out = match recu {
        Some(r) => format!("Ce projet vient du modèle « {} » ({}).\n", r.nom, r.id),
        None => "Ce projet ne vient d'aucun modèle.\n".into(),
    };
    for (_, m) in modeles {
        out += &format!("\nModèle « {} » ({}) : {}\n", m.nom, m.id, m.description);
        for (reference, o, _) in m.chaque() {
            let deja = recu.is_some_and(|r| r.options_de(&m.id).contains(&reference));
            out += &format!("- {reference} : {}. {}", o.nom, o.description);
            if !o.agents.is_empty() {
                let noms: Vec<&str> = o.agents.iter().map(|a| a.nom.as_str()).collect();
                out += &format!(" Agents : {}.", noms.join(", "));
            }
            if !o.flux.is_empty() {
                out += &format!(
                    " Flux : {}.",
                    noms_des_flux(&o.flux, &flux_de(m)).join(", ")
                );
            }
            if !o.reglages.est_vide() {
                out += &format!(" Réglages : {}.", o.reglages.en_mots().join(", "));
            }
            out += if deja {
                " Déjà dans le projet.\n"
            } else {
                "\n"
            };
        }
    }
    out
}

async fn appliquer(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let (_, acteur) = room.chat().caller(agent_id)?;
    let reglage = room.chat().effective_agent(agent_id);
    if reglage.is_none_or(|e| e.project_options == ProjectOptions::Refuser) {
        return Err("L'humain ne laisse pas les agents ajouter d'options à ce projet (réglage) : propose-la-lui dans le fil.".into());
    }
    let option = text_arg(args, "option")?.trim().to_string();
    let id = match opt_text_arg(args, "modele")? {
        Some(m) => m.to_string(),
        None => {
            room.read(projets::recu)
                .ok_or("Ce projet ne vient d'aucun modèle : donne modele (voir lister_options).")?
                .id
        }
    };
    let modele = trouver(room.chat().store(), &id).ok_or_else(|| {
        format!("Modèle de projet introuvable : « {id} ». Utilise lister_options pour les voir.")
    })?;
    let voulues = [option];
    let posees = room.read(|d| projets::posees(d, &modele.id));
    let options = a_poser(&modele, &voulues, &posees, false).map_err(Refus::texte)?;
    let c = modele.composer(&options, false);
    let nom = modele
        .chaque()
        .into_iter()
        .find(|(r, ..)| *r == voulues[0])
        .map_or_else(String::new, |(_, o, _)| o.nom.clone());
    let titre = format!("Ajouter « {nom} » au projet ({})", modele.nom);
    let detail = decrire_composition(&modele, &c);
    room.chat()
        .approve_detail(agent_id, ApprovalKind::ProjectOptions, &titre, &detail)
        .await?;
    // L'humain a pu mettre du temps : tout est revérifié en ajoutant.
    let ajout = room
        .ajouter_options(&modele, &voulues, false, Some(&acteur))
        .map_err(Refus::texte)?;
    let mut texte = format!(
        "« {nom} » ajouté : {} éléments (voir lister_canevas).",
        ajout.elements.len()
    );
    if !ajout.agents.is_empty() {
        texte += &format!(" Agents : {}.", ajout.agents.join(", "));
    }
    if !ajout.flux.is_empty() {
        texte += &format!(
            " Flux : {} (voir lister_flux ; l'humain peut avoir à les valider).",
            ajout.flux.join(", ")
        );
    }
    if !ajout.reglages.is_empty() {
        texte += &format!(" Réglages : {}.", ajout.reglages.join(", "));
    }
    Ok(texte)
}

/// Ce qu'ajoute une composition, tel que l'humain le lit avant de répondre.
fn decrire_composition(modele: &ModeleDeProjet, c: &Composition) -> String {
    let mut texte = decrire_contenu(&c.contenu, "");
    for a in &c.agents {
        texte += &format!("- agent « {} » : {}\n", a.nom, a.consigne);
    }
    for f in noms_des_flux(&c.flux, &flux_de(modele)) {
        texte += &format!("- flux « {f} »\n");
    }
    for r in c.reglages.en_mots() {
        texte += &format!("- réglage « {r} », si le projet n'en a pas choisi un autre\n");
    }
    texte
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voulu(nom: &str, consigne: &str) -> AgentDeModele {
        AgentDeModele {
            nom: nom.into(),
            consigne: consigne.into(),
        }
    }

    #[test]
    fn an_added_agent_has_a_name_and_a_role_and_nothing_else() {
        let agent = |nom: &str, harness: &str| {
            let mut a = ProjectAgent::new(harness, Default::default());
            a.name = nom.into();
            a
        };
        let mut sous = agent("Copie", "sous");
        sous.spawned_by = Some("a1".into());
        let presents = [sous.clone(), agent("Assistant", "pi")];
        let projet = Overrides {
            agent_guidance: Some("Projet.".into()),
            ..Default::default()
        };
        let mut s = Settings::default();
        let voulus = [
            voulu(" Relecteur ", " Relis. "),
            voulu("relecteur", "Doublon."),
            voulu("ASSISTANT", "Pris."),
            voulu("Muet", " "),
        ];
        let neufs = agents_neufs(&s, &projet, &presents, &voulus);
        let noms: Vec<_> = neufs.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(noms, ["Relecteur", "Muet"]);
        assert_eq!(neufs[0].harness, "pi", "celui du premier vrai agent");
        let role = Overrides {
            agent_guidance: Some("Relis.\n\nProjet.".into()),
            ..Default::default()
        };
        assert_eq!(neufs[0].overrides, role);
        assert_eq!(neufs[1].overrides, Overrides::default());
        assert!(agents_neufs(&s, &projet, &[sous], &voulus).is_empty());

        s.default_harness = Some("codex".into());
        s.agent_guidance = "é".repeat(MAX_AGENT_GUIDANCE);
        let neufs = agents_neufs(&s, &Overrides::default(), &presents, &voulus[..1]);
        assert_eq!(neufs[0].harness, "codex");
        let consigne = neufs[0].overrides.agent_guidance.as_deref().unwrap();
        assert!(consigne.starts_with("Relis."));
        assert_eq!(consigne.chars().count(), MAX_AGENT_GUIDANCE);
    }

    #[test]
    fn a_flow_is_given_to_the_first_ordinary_agent() {
        let mut sous = ProjectAgent::new("h", Default::default());
        sous.spawned_by = Some("a1".into());
        let mut vrai = ProjectAgent::new("h", Default::default());
        vrai.name = "Chef".into();
        let modele = &projets::livres()[0];
        let c = Composition {
            flux: vec!["relire-avant-push".into(), "relire-avant-push".into()],
            ..Default::default()
        };
        let mut flux = flux_neufs(&LoroDoc::new(), modele, &c);
        assert_eq!(flux.len(), 1);
        let agents = |f: &Flux| -> Vec<String> {
            let etapes = f.noeuds.iter();
            etapes
                .filter(|n| n.sorte == binome_flux::Sorte::Agent)
                .map(|n| n.texte("agent").to_string())
                .collect()
        };
        confier(&mut flux, &[sous.clone()]);
        assert!(agents(&flux[0]).iter().all(String::is_empty));
        confier(&mut flux, &[sous, vrai]);
        assert!(!agents(&flux[0]).is_empty());
        assert!(agents(&flux[0]).iter().all(|a| a == "Chef"));
    }

    #[test]
    fn a_failure_is_said_to_the_agent_in_full() {
        assert_eq!(Refus::Ferme.texte(), ARCHIVED_TOOL_TEXT);
        assert_eq!(Refus::Panne("P".into()).texte(), "P");
        assert!(matches!(
            ApiError::from(Refus::Panne("P".into())),
            ApiError::Internal(_)
        ));
    }
}
