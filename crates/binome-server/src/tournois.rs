//! Le mode tournoi (voir `docs/tournoi.md`) : la même tâche à plusieurs
//! modèles en même temps, chacun dans sa copie du projet. La carte garde tout
//! dans son état, sous la clé `tournoi` ; ici ne vivent que ceux qui courent.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Json, Router, routing};
use binome_core::cartes::{self, Carte};
use binome_core::protocol::ChatMessage;
use binome_core::{Actor, CoreError, ops};
use binome_flux::doc::Fiche;
use binome_langue::{dire, texte, tr, trn};
use binome_store::conso::Somme;
use binome_store::heritage::{Overrides, Workspace};
use binome_store::secours::Secours;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::task::{AbortHandle, JoinSet};

use crate::AppState;
use crate::cartes::acteur;
use crate::cartes::api::{Refus, salle_et_carte};
use crate::chat::flux::{Etape, Jetable, conclusion};
use crate::code::copies::Reprise;
use crate::code::fusion;
use crate::flux::{Lancement, Origine, Quoi};
use crate::room::Room;

const CLE: &str = "tournoi";
/// Le début de l'exécution que sert un coureur : `tournoi-<carte>`.
pub(crate) const PREFIXE: &str = "tournoi-";
/// Le flux livré qui départage, tel que la carte le demande.
const JUGE_LIVRE: &str = "livre:departager";
const MIN: usize = 2;
const MAX: usize = 6;
const MAX_CONSIGNE: usize = 20_000;
/// Ce que le juge lit au plus du travail de chacun, et de ce qu'il en dit.
const MAX_DIFFERENCE: usize = 20_000;
const MAX_DIT: usize = 4_000;

/// Ce qui suit la tâche.
const SUITE: &str = texte!(
    "\n\n(Plusieurs modèles reçoivent cette même tâche en même temps, chacun dans sa copie du projet ; un seul travail sera gardé. Fais-la en entier et seul, vérifie ton travail, laisse-le dans ta copie sans la rendre ni demander d'avis, puis finis par quelques phrases : ce que tu as fait, et ce qu'il faut savoir avant de le garder.)"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Etat {
    Court,
    /// Le flux juge compare.
    Juge,
    Fini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum EtatCoureur {
    Court,
    Fini,
    Echec,
    Arrete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Coureur {
    /// L'id de l'agent jetable.
    id: String,
    /// Sa copie, qui reste après lui ; vide : elle porte son id (avant les fils).
    #[serde(default)]
    copie: String,
    nom: String,
    #[serde(flatten)]
    modele: Secours,
    etat: EtatCoureur,
    /// Ce qu'il dit de son travail, ou pourquoi il a échoué.
    dit: String,
    /// Le message d'où vient ce travail.
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    duree_ms: u64,
    #[serde(default)]
    somme: Somme,
}

impl Coureur {
    fn sa_copie(&self) -> &str {
        if self.copie.is_empty() {
            &self.id
        } else {
            &self.copie
        }
    }
}

/// Le fil où l'on suit la course.
fn canal(titre: &str) -> String {
    format!("Tournoi · {titre}")
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Avis {
    /// Celui que le juge garderait ; vide : il n'a pas su dire.
    coureur: String,
    raison: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Tournoi {
    etat: Etat,
    consigne: String,
    coureurs: Vec<Coureur>,
    /// Le flux qui départage ; vide : l'humain seul.
    #[serde(default)]
    juge: String,
    /// Le choix du juge entre aussitôt dans le projet.
    #[serde(default)]
    seul: bool,
    #[serde(default)]
    avis: Option<Avis>,
    /// Celui dont le travail est entré dans le projet.
    #[serde(default)]
    choisi: Option<String>,
}

impl Tournoi {
    fn de(carte: &Carte) -> Option<Tournoi> {
        Tournoi::deserialize(carte.etat.get(CLE)?).ok()
    }

    /// Rien ne court plus : ceux qui couraient sont arrêtés.
    fn couper(&mut self) {
        self.etat = Etat::Fini;
        for c in self
            .coureurs
            .iter_mut()
            .filter(|c| c.etat == EtatCoureur::Court)
        {
            c.etat = EtatCoureur::Arrete;
        }
    }

    /// Celui que le juge désigne, par son numéro ou son nom.
    fn designe(&self, choix: &Value) -> Option<&Coureur> {
        let dit = match choix {
            Value::String(t) => t.trim().to_lowercase(),
            autre => autre.to_string(),
        };
        let par_nom = self
            .coureurs
            .iter()
            .find(|c| c.nom.trim().to_lowercase() == dit);
        par_nom
            .or_else(|| {
                self.coureurs
                    .get(dit.parse::<usize>().ok()?.checked_sub(1)?)
            })
            .filter(|c| c.etat == EtatCoureur::Fini)
    }

    /// L'avis que donne la sortie du flux juge : `{ choix, raison }`, ou ce
    /// même objet écrit.
    fn avis(&self, sortie: &Value) -> Avis {
        let ecrit = sortie.as_str().and_then(|t| serde_json::from_str(t).ok());
        let lu: &Value = ecrit.as_ref().unwrap_or(sortie);
        let raison = lu["raison"].as_str().unwrap_or_default().trim();
        match self.designe(&lu["choix"]) {
            Some(c) => Avis {
                coureur: c.id.clone(),
                raison: raison.into(),
            },
            None => Avis {
                coureur: String::new(),
                raison: match raison {
                    "" => tr!("Le juge n'a désigné personne.").into(),
                    r => r.into(),
                },
            },
        }
    }
}

/// Les tournois en cours, par carte.
#[derive(Default)]
pub(crate) struct Tournois(Mutex<HashMap<String, AbortHandle>>);

#[derive(Deserialize)]
pub(crate) struct Demande {
    consigne: String,
    coureurs: Vec<Secours>,
    #[serde(default)]
    juge: String,
    #[serde(default)]
    seul: bool,
}

impl Demande {
    fn verifier(&self) -> Result<(), String> {
        if self.consigne.trim().is_empty() {
            return Err(tr!("Écris la tâche à donner.").into());
        }
        if self.consigne.chars().count() > MAX_CONSIGNE {
            return Err(tr!(
                "La tâche est trop longue ({MAX_CONSIGNE} caractères au plus)."
            ));
        }
        if !(MIN..=MAX).contains(&self.coureurs.len()) {
            return Err(tr!("Un tournoi oppose de {MIN} à {MAX} modèles."));
        }
        Ok(())
    }
}

fn couper(texte: &str, max: usize) -> String {
    match texte.char_indices().nth(max) {
        Some((fin, _)) => format!("{}…", &texte[..fin]),
        None => texte.to_string(),
    }
}

impl Room {
    fn tournoi(&self, carte: &str) -> Option<Tournoi> {
        self.read(|d| Tournoi::de(&cartes::lire(d, carte).ok()?))
    }

    fn ecrire_tournoi(&self, carte: &str, resume: &str, t: &Tournoi) -> Result<(), String> {
        self.edit(&Actor::system(), resume, |d| {
            cartes::ecrire_etat(d, carte, CLE, Some(&json!(t)))
        })
        .map_err(|e| tr!("La carte n'a pas pu être modifiée : {e}"))
    }

    /// Change le tournoi d'une carte d'un seul geste : deux coureurs qui
    /// finissent ensemble ne s'effacent pas l'un l'autre.
    fn changer_tournoi(&self, carte: &str, resume: &str, f: impl FnOnce(&mut Tournoi)) {
        let fait = self.edit(&Actor::system(), resume, |d| {
            let mut t = Tournoi::de(&cartes::lire(d, carte)?)
                .ok_or_else(|| CoreError::NotFound(carte.to_string()))?;
            f(&mut t);
            cartes::ecrire_etat(d, carte, CLE, Some(&json!(t)))
        });
        if let Err(e) = fait {
            tracing::debug!("tournoi {carte} : {e}");
        }
    }

    fn tournoi_en_cours(&self, carte: &str) -> bool {
        self.tournois.0.lock().unwrap().contains_key(carte)
    }

    /// Le flux qui départagera ; `None` : l'humain seul.
    fn juge_du_tournoi(&self, nom: &str) -> Result<Option<Fiche>, String> {
        if nom.is_empty() {
            return Ok(None);
        }
        if nom != JUGE_LIVRE {
            return self.fiche_flux(nom).map(Some);
        }
        let agents = self.chat().project().map(|p| p.agents).unwrap_or_default();
        if !agents.iter().any(|a| !a.de_passage()) {
            return Err(tr!("Le juge a besoin d'un agent dans le projet.").into());
        }
        Ok(self.flux_livre("departager"))
    }

    async fn lancer_tournoi(self: &Arc<Self>, carte: &str, d: Demande) -> Result<(), String> {
        d.verifier()?;
        if self.lecture_seule() || self.chat().is_archived() {
            return Err(tr!("Ce projet ne se change plus : rien ne peut y courir.").into());
        }
        let juge = d.juge.trim().to_string();
        self.juge_du_tournoi(&juge)?;
        // La place est prise avant de préparer : deux clics n'en lancent qu'un.
        let (partez, depart) = tokio::sync::oneshot::channel();
        let (salle, id) = (Arc::downgrade(self), carte.to_string());
        let course = tokio::spawn(async move {
            // Rien n'est venu : la préparation a échoué.
            let Ok(coureurs) = depart.await else { return };
            let Some(salle) = salle.upgrade() else { return };
            salle.courir(&id, coureurs).await;
            salle.tournois.0.lock().unwrap().remove(&id);
        });
        {
            let mut tournois = self.tournois.0.lock().unwrap();
            if tournois.contains_key(carte) {
                course.abort();
                return Err(tr!("Ce tournoi est déjà en cours.").into());
            }
            tournois.insert(carte.to_string(), course.abort_handle());
        }
        let prepare = self.preparer_tournoi(carte, d, juge).await;
        match prepare {
            Ok(coureurs) if self.tournoi_en_cours(carte) => {
                self.chat().reprendre();
                let _ = partez.send(coureurs);
                Ok(())
            }
            // Arrêté pendant la préparation.
            Ok(_) => {
                self.arreter_tournoi(carte);
                Ok(())
            }
            Err(e) => {
                self.tournois.0.lock().unwrap().remove(carte);
                Err(e)
            }
        }
    }

    /// Crée les coureurs et leurs copies, toutes du même état du projet.
    async fn preparer_tournoi(
        &self,
        carte: &str,
        d: Demande,
        juge: String,
    ) -> Result<Vec<Jetable>, String> {
        let reglages = Overrides {
            workspace: Some(Workspace::Copy),
            // Un modèle de secours fausserait la comparaison.
            model_fallback: Some(Vec::new()),
            ..Overrides::default()
        };
        let canal = canal(&self.titre_de_carte(carte));
        let mut jetables = Vec::new();
        let mut coureurs = Vec::new();
        for modele in d.coureurs {
            let nom = modele.model.as_deref().unwrap_or(&modele.harness);
            // Les modèles d'un fournisseur s'écrivent « fournisseur/modèle ».
            let nom = nom.rsplit('/').next().unwrap_or(nom).to_string();
            let choix = (
                modele.harness.as_str(),
                modele.model.as_deref().unwrap_or_default(),
                modele.effort.as_deref().unwrap_or_default(),
            );
            let execution = format!("{PREFIXE}{carte}");
            let j = self
                .chat()
                .creer_jetable(&execution, &nom, None, choix, reglages.clone())?;
            let nom = self.chat().agent_name(&j.id);
            let copie = self.chat().instance_nommee(&canal, &j.id)?.cle();
            let (cle, son_nom) = (copie.clone(), nom.clone());
            jetables.push(j);
            self.sur_le_code(move |c| c.preparer_copie(&cle, &son_nom))
                .await?;
            coureurs.push(Coureur {
                id: jetables[jetables.len() - 1].id.clone(),
                copie,
                nom,
                modele,
                etat: EtatCoureur::Court,
                dit: String::new(),
                message: None,
                duree_ms: 0,
                somme: Somme::default(),
            });
        }
        let t = Tournoi {
            etat: Etat::Court,
            consigne: d.consigne.trim().to_string(),
            coureurs,
            seul: d.seul && !juge.is_empty(),
            juge,
            avis: None,
            choisi: None,
        };
        self.ecrire_tournoi(carte, tr!("tournoi lancé"), &t)?;
        Ok(jetables)
    }

    async fn sur_le_code<T: Send + 'static>(
        &self,
        f: impl FnOnce(&crate::code::Code) -> Result<T, crate::code::Echec> + Send + 'static,
    ) -> Result<T, String> {
        let code = Arc::clone(self.chat().code());
        match tokio::task::spawn_blocking(move || f(&code)).await {
            Ok(fait) => fait.map_err(|e| e.texte()),
            Err(e) => Err(tr!("Le moteur a rencontré une erreur : {e}.")),
        }
    }

    async fn courir(self: &Arc<Self>, carte: &str, coureurs: Vec<Jetable>) {
        let Some(t) = self.tournoi(carte) else { return };
        let titre = self.titre_de_carte(carte);
        let mut course = JoinSet::new();
        for j in coureurs {
            let (salle, carte, titre) = (Arc::clone(self), carte.to_string(), titre.clone());
            let consigne = format!("{}{}", t.consigne, dire(SUITE));
            course.spawn(async move {
                let debut = Instant::now();
                let etape = Etape {
                    de: acteur(&carte, &titre),
                    canal: canal(&titre),
                    execution: format!("{PREFIXE}{carte}"),
                };
                let recu = salle
                    .chat()
                    .demander(etape, &j.id, &consigne, Box::new(|_| {}))
                    .await;
                let duree = debut.elapsed().as_millis() as u64;
                salle.arriver(&carte, &j.id, recu, duree);
                drop(j);
            });
        }
        while course.join_next().await.is_some() {}
        self.finir_tournoi(carte, &titre).await;
    }

    fn arriver(&self, carte: &str, id: &str, recu: Result<ChatMessage, String>, duree_ms: u64) {
        let somme = self.chat().depense_de(id);
        self.changer_tournoi(carte, tr!("un coureur a fini"), |t| {
            let Some(c) = t.coureurs.iter_mut().find(|c| c.id == id) else {
                return;
            };
            c.duree_ms = duree_ms;
            c.somme = somme;
            match recu {
                Ok(m) => {
                    c.etat = EtatCoureur::Fini;
                    c.dit = conclusion(&m);
                    c.message = Some(m.id);
                }
                Err(e) if e == dire(crate::chat::flux::ARRETE) => c.etat = EtatCoureur::Arrete,
                Err(e) => {
                    c.etat = EtatCoureur::Echec;
                    c.dit = e;
                }
            }
        });
    }

    /// Tous ont fini : le juge compare, s'il y en a un.
    async fn finir_tournoi(self: &Arc<Self>, carte: &str, titre: &str) {
        let Some(t) = self.tournoi(carte) else { return };
        let finis = t
            .coureurs
            .iter()
            .filter(|c| c.etat == EtatCoureur::Fini)
            .count();
        let juger = !t.juge.is_empty() && finis >= MIN && !self.chat().is_halted();
        if !juger {
            self.changer_tournoi(carte, tr!("tournoi fini"), |t| t.etat = Etat::Fini);
            self.chat().say_system(&trn!(
                finis,
                "Tournoi « {titre} » : {n} modèle sur {total} a fini. Compare et choisis dans la carte.",
                "Tournoi « {titre} » : {n} modèles sur {total} ont fini. Compare et choisis dans la carte.",
                total = t.coureurs.len()
            ));
            return;
        }
        self.changer_tournoi(carte, tr!("le juge compare"), |t| t.etat = Etat::Juge);
        let avis = self.juger_tournoi(&t, titre).await;
        let nom = t.coureurs.iter().find(|c| c.id == avis.coureur);
        let dit = match nom {
            Some(c) => tr!("le juge garderait « {} »", c.nom),
            None => tr!("le juge n'a pas pu choisir").into(),
        };
        self.changer_tournoi(carte, tr!("avis du juge"), |t| {
            t.etat = Etat::Fini;
            t.avis = Some(avis.clone());
        });
        let suite = if t.seul && nom.is_some() {
            match self.choisir_coureur(carte, &avis.coureur, None).await {
                Ok(faits) => tr!(
                    " Son travail est dans le projet, en une version que tu peux annuler : {}.",
                    crate::code::copies::noms(&faits)
                ),
                Err(e) => tr!(" Son travail n'a pas pu entrer dans le projet : {e}"),
            }
        } else {
            tr!(" Compare et choisis dans la carte.").into()
        };
        self.chat()
            .say_system(&tr!("Tournoi « {titre} » : {dit}.{suite}"));
    }

    async fn juger_tournoi(self: &Arc<Self>, t: &Tournoi, titre: &str) -> Avis {
        let echec = |e: String| Avis {
            coureur: String::new(),
            raison: e,
        };
        let fiche = match self.juge_du_tournoi(&t.juge) {
            Ok(Some(f)) => f,
            Ok(None) => return Avis::default(),
            Err(e) => return echec(e),
        };
        let donnees = json!({ "tache": t.consigne, "travaux": self.travaux(t).await });
        let mut l = Lancement::de(Origine::de("carte", titre));
        l.attendu = true;
        let e = match self.lancer_flux(Quoi::Fiche(Box::new(fiche)), donnees, l) {
            Ok(e) => e,
            Err(e) => return echec(e),
        };
        // Le tournoi arrêté, son juge s'arrête aussi.
        let _garde = Garde(Arc::clone(&e));
        e.attendre(None).await;
        match e.recit().erreur {
            Some(erreur) => echec(tr!("Le flux juge a échoué : {erreur}")),
            None => t.avis(&e.sortie()),
        }
    }

    /// Ce que le juge lit : ce que chacun dit, et ce qu'il a changé.
    async fn travaux(&self, t: &Tournoi) -> String {
        let mut out = String::new();
        for (i, c) in t.coureurs.iter().enumerate() {
            if c.etat != EtatCoureur::Fini {
                continue;
            }
            let id = c.sa_copie().to_string();
            let changes = self
                .sur_le_code(move |code| {
                    let mut texte = String::new();
                    for f in code.copie(&id)?.fichiers {
                        let p = code.paire_copie(&id, &f.chemin)?;
                        let reste = MAX_DIFFERENCE.saturating_sub(texte.chars().count());
                        let (avant, apres) = (p.avant, p.apres);
                        let diff = fusion::difference(
                            avant.as_deref().unwrap_or_default(),
                            apres.as_deref().unwrap_or_default(),
                            reste,
                        );
                        texte.push_str(&format!("--- {}\n{diff}\n", f.chemin));
                    }
                    Ok(texte)
                })
                .await
                .unwrap_or_else(|_| tr!("Aucun fichier changé.").into());
            out.push_str(&tr!(
                "## {}. {}\nCe qu'il en dit :\n{}\n\nCe qu'il a changé :\n{changes}\n\n",
                i + 1,
                c.nom,
                couper(&c.dit, MAX_DIT),
            ));
        }
        out
    }

    fn arreter_tournoi(&self, carte: &str) {
        let course = self.tournois.0.lock().unwrap().remove(carte);
        if let Some(c) = course {
            c.abort();
        }
        if self.tournoi(carte).is_some_and(|t| t.etat != Etat::Fini) {
            self.changer_tournoi(carte, tr!("tournoi arrêté"), Tournoi::couper);
        }
    }

    /// Une carte s'en va : son tournoi aussi. Une carte qui apparaît
    /// (dupliquée, remise) ne court pas, quoi qu'en dise son état.
    pub(crate) fn accorder_tournoi(&self, carte: &str, partie: bool) {
        if partie {
            let course = self.tournois.0.lock().unwrap().remove(carte);
            course.iter().for_each(AbortHandle::abort);
        } else if !self.tournoi_en_cours(carte)
            && self.tournoi(carte).is_some_and(|t| t.etat != Etat::Fini)
        {
            self.changer_tournoi(carte, tr!("tournoi interrompu"), Tournoi::couper);
        }
    }

    /// À l'ouverture : ce que l'arrêt de Binome a coupé est dit arrêté.
    pub(crate) fn reprendre_les_tournois(&self) {
        let toutes: Vec<String> = self.read(|d| {
            ops::canvases(d)
                .iter()
                .flat_map(|(canevas, _, _)| ops::elements_of(d, canevas))
                .collect()
        });
        for carte in toutes {
            self.accorder_tournoi(&carte, false);
        }
    }

    fn titre_de_carte(&self, carte: &str) -> String {
        self.read(|d| cartes::lire(d, carte).ok())
            .map(|c| c.element.text.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| tr!("Tournoi").into())
    }

    /// Met dans le projet le travail d'un coureur ; rend les fichiers repris.
    async fn choisir_coureur(
        &self,
        carte: &str,
        id: &str,
        sceau: Option<String>,
    ) -> Result<Vec<String>, String> {
        let t = self
            .tournoi(carte)
            .ok_or(tr!("Cette carte n'a pas de tournoi."))?;
        if t.etat != Etat::Fini {
            return Err(tr!("Attends la fin du tournoi, ou arrête-le, avant de choisir.").into());
        }
        let c = t
            .coureurs
            .iter()
            .find(|c| c.id == id)
            .ok_or(tr!("Ce coureur n'est pas dans le tournoi."))?;
        let tache = t.consigne.lines().next().unwrap_or_default();
        let r = Reprise {
            cle: c.sa_copie().to_string(),
            chemins: None,
            sceau,
            resume: tr!("Tournoi : {tache}"),
            message: c.message.clone(),
            essai: false,
        };
        let faits = self
            .sur_le_code(move |code| code.reprendre_copie(&r))
            .await?;
        self.changer_tournoi(carte, tr!("choix du tournoi"), |t| {
            t.choisi = Some(id.into())
        });
        Ok(faits)
    }
}

/// Le flux juge ne survit pas à son tournoi.
struct Garde(Arc<crate::flux::Execution>);

impl Drop for Garde {
    fn drop(&mut self) {
        if !self.0.etat().finie() {
            self.0.arreter();
        }
    }
}

// ---- Les routes -----------------------------------------------------------

fn refus(texte: String) -> Refus {
    Refus(StatusCode::CONFLICT, texte)
}

/// La salle d'une carte Tournoi.
async fn salle(s: &AppState, projet: &str, carte: &str) -> Result<Arc<Room>, Refus> {
    s.room_prete(projet).await?;
    let (room, c) = salle_et_carte(s, projet, carte)?;
    if !c.manifeste.tournoi {
        return Err(refus(tr!("Cette carte n'est pas un tournoi.").into()));
    }
    Ok(room)
}

async fn lancer(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(d): Json<Demande>,
) -> Result<StatusCode, Refus> {
    let room = salle(&s, &projet, &carte).await?;
    room.lancer_tournoi(&carte, d).await.map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn arreter(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    salle(&s, &projet, &carte).await?.arreter_tournoi(&carte);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ChoixFait {
    coureur: String,
    sceau: Option<String>,
}

async fn choisir(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(c): Json<ChoixFait>,
) -> Result<Json<Vec<String>>, Refus> {
    let room = salle(&s, &projet, &carte).await?;
    room.choisir_coureur(&carte, &c.coureur, c.sceau)
        .await
        .map(Json)
        .map_err(refus)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/projects/{id}/tournois/{carte}",
            routing::post(lancer).delete(arreter),
        )
        .route(
            "/api/projects/{id}/tournois/{carte}/choisir",
            routing::post(choisir),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coureur(id: &str, nom: &str, etat: EtatCoureur) -> Coureur {
        Coureur {
            id: id.into(),
            copie: String::new(),
            nom: nom.into(),
            modele: Secours {
                harness: "h".into(),
                model: None,
                effort: None,
            },
            etat,
            dit: String::new(),
            message: None,
            duree_ms: 0,
            somme: Somme::default(),
        }
    }

    fn tournoi() -> Tournoi {
        Tournoi {
            etat: Etat::Juge,
            consigne: "x".into(),
            coureurs: vec![
                coureur("a", "Opus", EtatCoureur::Fini),
                coureur("b", "Sonnet", EtatCoureur::Echec),
                coureur("c", "Haiku", EtatCoureur::Fini),
                coureur("d", "Autre", EtatCoureur::Court),
            ],
            juge: String::new(),
            seul: false,
            avis: None,
            choisi: None,
        }
    }

    #[test]
    fn the_judge_names_one_by_number_or_by_name() {
        let t = tournoi();
        let qui = |v: Value| t.avis(&v).coureur;
        assert_eq!(qui(json!({ "choix": 3 })), "c");
        assert_eq!(qui(json!({ "choix": " 1 " })), "a");
        assert_eq!(qui(json!({ "choix": "HAIKU" })), "c");
        assert_eq!(qui(json!("{\"choix\": \"Opus\"}")), "a", "écrit en texte");
        for faux in [json!(0), json!(9), json!(2), json!("Zoé"), json!(null)] {
            assert_eq!(qui(json!({ "choix": faux })), "", "{faux}");
        }
        assert_eq!(
            t.avis(&json!("bof")).raison,
            "Le juge n'a désigné personne."
        );
        let a = t.avis(&json!({ "choix": 1, "raison": " Plus simple. " }));
        assert_eq!(a.raison, "Plus simple.");
        assert_eq!(t.avis(&json!({ "raison": "Égalité." })).raison, "Égalité.");
    }

    #[test]
    fn a_cut_tournament_stops_only_those_still_running() {
        let mut t = tournoi();
        t.couper();
        assert_eq!(t.etat, Etat::Fini);
        let etats: Vec<EtatCoureur> = t.coureurs.iter().map(|c| c.etat).collect();
        use EtatCoureur::*;
        assert_eq!(etats, [Fini, Echec, Fini, Arrete]);
    }

    #[tokio::test]
    async fn a_card_that_appears_is_cut_only_if_nothing_runs_for_it() {
        let (_garde, salle) = crate::flux::salle_d_essai();
        let carte = salle.edit(&Actor::system(), "carte", |d| {
            let place = (0.0, 0.0, 300.0, 200.0);
            let racine = binome_core::schema::ROOT_CANVAS;
            cartes::creer(
                d,
                racine,
                place,
                "T",
                &Default::default(),
                &Default::default(),
                None,
            )
        });
        let carte = carte.unwrap();
        salle.ecrire_tournoi(&carte, "essai", &tournoi()).unwrap();
        let course = tokio::spawn(std::future::pending::<()>());
        let place = |c| salle.tournois.0.lock().unwrap().insert(carte.clone(), c);
        place(course.abort_handle());
        salle.accorder_tournoi(&carte, false);
        assert_eq!(salle.tournoi(&carte).unwrap().etat, Etat::Juge);
        // Remise après une suppression : sa course est partie avec elle.
        salle.accorder_tournoi(&carte, true);
        let fin = tokio::time::timeout(std::time::Duration::from_secs(10), course).await;
        let fin = fin.expect("la course devait être coupée");
        assert!(fin.unwrap_err().is_cancelled());
        salle.accorder_tournoi(&carte, false);
        let t = salle.tournoi(&carte).unwrap();
        assert_eq!(
            (t.etat, t.coureurs[3].etat),
            (Etat::Fini, EtatCoureur::Arrete)
        );
    }

    #[test]
    fn a_long_answer_is_cut_between_two_letters() {
        assert_eq!(couper("été", 3), "été");
        assert_eq!(couper("été là", 3), "été…");
        assert_eq!(couper("", 3), "");
    }

    #[test]
    fn a_tournament_needs_a_task_and_two_to_six_models() {
        let d = |consigne: &str, n: usize| Demande {
            consigne: consigne.into(),
            coureurs: vec![
                Secours {
                    harness: "h".into(),
                    model: None,
                    effort: None
                };
                n
            ],
            juge: String::new(),
            seul: false,
        };
        assert_eq!(d("x", 2).verifier(), Ok(()));
        assert_eq!(d("x", 6).verifier(), Ok(()));
        assert!(d("x", 1).verifier().is_err() && d("x", 7).verifier().is_err());
        assert!(d(" \n", 2).verifier().is_err());
        assert_eq!(d(&"é".repeat(MAX_CONSIGNE), 2).verifier(), Ok(()));
        assert!(d(&"é".repeat(MAX_CONSIGNE + 1), 2).verifier().is_err());
    }
}
