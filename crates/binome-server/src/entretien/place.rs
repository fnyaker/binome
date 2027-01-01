//! Ce que Binome prend sur le disque, ligne par ligne, et de quoi le rendre
//! (voir `docs/entretien.md` § 1).
//!
//! Une ligne ne se nettoie que par sa clé, retrouvée dans une liste relue à
//! l'instant : ce que Binome n'a pas rangé lui-même n'y est jamais, et ce qui
//! sert dit pourquoi il reste.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use axum::Json;
use axum::extract::State;
use binome_agents::catalog::CATALOG;
use binome_agents::container::{self, Runtime, RuntimeKind};
use binome_agents::images::{self, Image};
use binome_agents::navigateur;
use binome_agents::versions::Choisies;
use binome_langue::{dire, texte, tr, trn};
use binome_store::Speech;
use binome_store::poids::{Poids, peser};
use binome_store::sauvegardes::Depot;
use binome_store::settings::{Knowledge, KnowledgeModel, VoiceEngine};
use binome_store::versions::Historique;
use binome_voix::ModelEntry;
use binome_voix::catalogue::Usage;
use binome_voix::gestionnaire::State as EtatModele;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::cartes::pieces;
use crate::{ApiError, AppState, recettes, rust};

/// Un nettoyage à la fois : deux gestes ne se marchent pas dessus.
static UN: Mutex<()> = Mutex::const_new(());

const TRAVAILLE: &str = texte!("Un agent, une recette ou un flux travaille dans ce projet.");

/// Une chose que Binome garde.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Ligne {
    pub(crate) cle: String,
    pub(crate) nom: String,
    /// Ce que c'est, en une phrase courte ; vide : le nom suffit.
    #[serde(skip_serializing_if = "String::is_empty")]
    detail: String,
    octets: u64,
    /// Ce que le nettoyage rend.
    rendus: u64,
    /// Ce qui sera perdu, dit avant de confirmer.
    perte: String,
    /// Pourquoi elle ne se nettoie pas en ce moment.
    #[serde(skip_serializing_if = "Option::is_none")]
    sert: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Poste {
    cle: Sorte,
    nom: &'static str,
    /// Une phrase sur ce qu'il contient.
    aide: &'static str,
    octets: u64,
    lignes: Vec<Ligne>,
    /// Ce qui n'a pas pu être lu (un moteur de conteneurs arrêté).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    erreurs: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Place {
    /// La place libre et la taille du disque des projets.
    libre: Option<u64>,
    taille: Option<u64>,
    postes: Vec<Poste>,
}

/// Les sortes de lignes ; leur mot commence la clé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Sorte {
    Images,
    Modeles,
    Compilations,
    Corbeille,
    Sauvegardes,
    Versions,
    Pieces,
}

impl Sorte {
    const TOUTES: [Sorte; 7] = [
        Sorte::Images,
        Sorte::Modeles,
        Sorte::Compilations,
        Sorte::Corbeille,
        Sorte::Sauvegardes,
        Sorte::Versions,
        Sorte::Pieces,
    ];

    fn mot(self) -> &'static str {
        match self {
            Sorte::Images => "images",
            Sorte::Modeles => "modeles",
            Sorte::Compilations => "compilations",
            Sorte::Corbeille => "corbeille",
            Sorte::Sauvegardes => "sauvegardes",
            Sorte::Versions => "versions",
            Sorte::Pieces => "pieces",
        }
    }

    fn nom(self) -> &'static str {
        match self {
            Sorte::Images => tr!("Images de conteneurs"),
            Sorte::Modeles => tr!("Modèles"),
            Sorte::Compilations => tr!("Compilations et téléchargements"),
            Sorte::Corbeille => tr!("Corbeille"),
            Sorte::Sauvegardes => tr!("Sauvegardes"),
            Sorte::Versions => tr!("Versions des fichiers"),
            Sorte::Pieces => tr!("Documents des cartes"),
        }
    }

    fn aide(self) -> &'static str {
        match self {
            Sorte::Images => {
                tr!(
                    "Celles que Binome a construites, et elles seules. Elles partagent des couches : en retirer une rend parfois moins que sa taille."
                )
            }
            Sorte::Modeles => tr!("Ceux que Binome a téléchargés pour la voix et la recherche."),
            Sorte::Compilations => {
                tr!(
                    "Ce que gardent les cartes en Rust et les recettes, pour aller plus vite la fois suivante."
                )
            }
            Sorte::Corbeille => tr!("Les projets supprimés. Ils s'effacent seuls après 30 jours."),
            Sorte::Sauvegardes => {
                tr!(
                    "Un fichier inchangé n'est compté qu'une fois. La dernière copie automatique de chaque projet reste toujours, celles faites à la main aussi."
                )
            }
            Sorte::Versions => {
                tr!("Ce qui permet à la carte Code de comparer et de revenir en arrière.")
            }
            Sorte::Pieces => {
                tr!(
                    "Les tableurs, images ou sons que des cartes se passent. Ceux que rien ne cite plus s'effacent seuls, un jour après, à l'ouverture du projet."
                )
            }
        }
    }

    /// `images:podman:…` : la sorte, et le reste de la clé.
    fn lire(cle: &str) -> Option<(Sorte, &str)> {
        let (mot, reste) = cle.split_once(':')?;
        let sorte = Sorte::TOUTES.into_iter().find(|s| s.mot() == mot)?;
        Some((sorte, reste))
    }
}

fn nom_moteur(k: RuntimeKind) -> &'static str {
    match k {
        RuntimeKind::Podman => "podman",
        RuntimeKind::Docker => "docker",
    }
}

/// Une image, telle qu'elle se montre. `actuelles` : celles que les harness et
/// les documents prendront à leur prochain lancement.
fn ligne_image(moteur: RuntimeKind, i: &Image, actuelles: &HashSet<String>) -> Ligne {
    let nom = match i.sorte.as_str() {
        "recettes" => tr!("Recettes des projets"),
        "documents" => tr!("Documents (LibreOffice)"),
        "hublot" => tr!("Bureaux Hublot"),
        "images" => tr!("Retouche d'images"),
        "navigateur" => tr!("Navigateur des agents"),
        id => CATALOG.iter().find(|a| a.id == id).map_or(id, |a| a.name),
    };
    let court = images::nom_court(&i.nom).unwrap_or(&i.nom);
    let (etat, perte) = if i.sorte == "hublot" {
        (
            "",
            tr!(
                "Un bureau qui en a besoin la reconstruira en s'ouvrant : quelques minutes, et Internet."
            ),
        )
    } else if i.sorte == "recettes" {
        (
            "",
            tr!(
                "Un projet qui en a besoin la reconstruira à sa prochaine recette : quelques minutes, et Internet."
            ),
        )
    } else if actuelles.contains(court) {
        (
            tr!("la version en cours"),
            tr!("Elle se reconstruira à la prochaine utilisation : quelques minutes, et Internet."),
        )
    } else {
        (
            tr!("une ancienne version"),
            tr!("Rien : Binome ne se sert plus de cette version."),
        )
    };
    let detail = [etat, court].into_iter().filter(|t| !t.is_empty());
    Ligne {
        cle: format!("images:{}:{}", nom_moteur(moteur), i.nom),
        nom: nom.into(),
        detail: detail.collect::<Vec<_>>().join(", "),
        octets: i.octets,
        rendus: i.octets,
        perte: perte.into(),
        sert: i
            .sert
            .then(|| tr!("Un conteneur en est fait en ce moment.").into()),
    }
}

/// Les noms des images que Binome construirait aujourd'hui.
fn images_actuelles(versions: &Choisies) -> HashSet<String> {
    let recettes = CATALOG.iter().filter_map(|a| Some((a.id, a.container?)));
    recettes
        .flat_map(|(id, r)| [false, true].map(|n| container::image_tag(id, &r, n, versions)))
        .chain([
            container::documents_tag(),
            container::images_tag(),
            navigateur::tag(),
        ])
        .collect()
}

/// À quoi servent les modèles, d'après les réglages de l'application et de
/// chaque projet.
#[derive(Debug, Default, PartialEq, Eq)]
struct Emplois {
    /// Les modèles qui transcrivent, par id.
    transcrivent: HashSet<String>,
    lecture: bool,
    sens: bool,
}

/// Une ligne par modèle présent, entier ou non, que Binome a téléchargé.
fn lignes_modeles(modeles: &[ModelEntry], e: &Emplois) -> Vec<Ligne> {
    let presents = modeles
        .iter()
        .filter(|m| m.source.is_none() && m.state != EtatModele::Absent && m.received > 0);
    presents
        .map(|m| {
            let voix = tr!("Pour le retirer quand même : Réglages, Voix.");
            let sert = match m.usage {
                _ if m.state == EtatModele::Downloading => {
                    Some(tr!("Il se télécharge en ce moment.").to_string())
                }
                _ if !m.ready() => None,
                Usage::Transcription if e.transcrivent.contains(&m.id) => {
                    Some(tr!("Le micro s'en sert. {voix}"))
                }
                Usage::Vad if !e.transcrivent.is_empty() => {
                    Some(tr!("Le micro s'en sert. {voix}"))
                }
                Usage::Lecture if e.lecture => {
                    Some(tr!("Il lit les messages à voix haute. {voix}"))
                }
                Usage::Sens if e.sens => Some(
                    tr!("La recherche par le sens s'en sert. Pour le retirer quand même : Réglages, Connaissances.")
                        .into(),
                ),
                _ => None,
            };
            let entier = m.ready();
            Ligne {
                cle: format!("modeles:{}", m.id),
                nom: m.name.clone(),
                detail: if entier { "" } else { tr!("téléchargement inachevé") }.into(),
                octets: m.received,
                rendus: m.received,
                perte: if entier {
                    tr!("Il faudra le télécharger de nouveau pour t'en resservir.").into()
                } else {
                    tr!("Le téléchargement repartira de zéro.").into()
                },
                sert,
            }
        })
        .collect()
}

/// Les noms des dossiers rangés dans `base`.
fn sous_dossiers(base: &Path) -> Vec<String> {
    let entrees = std::fs::read_dir(base).into_iter().flatten().flatten();
    let mut noms: Vec<String> = entrees
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    noms.sort();
    noms
}

/// Ce qu'on perd à retirer ces `vieilles` sauvegardes, quand `restent` copies.
fn perte_des_copies(vieilles: usize, restent: usize) -> String {
    if restent < 2 {
        return trn!(
            vieilles,
            "{n} ancienne sauvegarde automatique. Tu ne pourras plus revenir à ces dates ; la dernière copie reste.",
            "{n} anciennes sauvegardes automatiques. Tu ne pourras plus revenir à ces dates ; la dernière copie reste."
        );
    }
    trn!(
        vieilles,
        "{n} ancienne sauvegarde automatique. Tu ne pourras plus revenir à ces dates ; {restent} copies restent, dont la dernière.",
        "{n} anciennes sauvegardes automatiques. Tu ne pourras plus revenir à ces dates ; {restent} copies restent, dont la dernière."
    )
}

/// Le contenu d'une corvée finie : ce que le disque a retrouvé.
#[derive(Debug, Serialize)]
pub(crate) struct Fait {
    rendus: u64,
}

#[derive(Deserialize)]
pub(crate) struct Demande {
    cle: String,
}

impl AppState {
    /// Le projet travaille-t-il en ce moment ? Un projet fermé, non.
    fn en_travail(&self, projet: &str) -> bool {
        let salle = self.inner.rooms.lock().unwrap().get(projet).cloned();
        salle.is_some_and(|r| r.en_travail())
    }

    fn moteurs(&self) -> Vec<Runtime> {
        container::find_runtimes(&self.agents().search_dirs())
    }

    /// Le nom de chaque projet qui existe.
    fn noms_des_projets(&self) -> Result<HashMap<String, String>, ApiError> {
        let projets = self.store().list_projects()?;
        Ok(projets.into_iter().map(|p| (p.id, p.name)).collect())
    }

    async fn images(&self) -> (Vec<Ligne>, Vec<String>) {
        let (mut lignes, mut erreurs) = (Vec::new(), Vec::new());
        let actuelles = images_actuelles(&self.agents().versions().await);
        for m in self.moteurs() {
            match images::lister(&m).await {
                Ok(l) => lignes.extend(l.iter().map(|i| ligne_image(m.kind, i, &actuelles))),
                Err(e) => erreurs.push(tr!("Images illisibles : {e}.")),
            }
        }
        (lignes, erreurs)
    }

    fn emplois(&self, modeles: &[ModelEntry]) -> Result<Emplois, ApiError> {
        let reglages = self.store().settings()?;
        let projets = self.store().list_projects()?;
        let mut e = Emplois::default();
        let niveaux = std::iter::once(Default::default()).chain(
            projets
                .into_iter()
                .filter(|p| !p.archived)
                .map(|p| p.overrides),
        );
        for remplace in niveaux {
            let r = reglages.effective(&remplace, None);
            if r.voice_engine == VoiceEngine::Binome
                && let Some(m) = binome_voix::choose(modeles, &r.voice_model)
            {
                e.transcrivent.insert(m.id.clone());
            }
            e.lecture |= r.speech != Speech::Off || r.voice_reply;
            e.sens |= r.knowledge == Knowledge::On && r.knowledge_model == KnowledgeModel::Auto;
        }
        Ok(e)
    }

    fn compilations(&self, projets: &HashMap<String, String>) -> Vec<Ligne> {
        let racine = self.store().root().join(".conteneurs");
        let mut lignes = Vec::new();
        for id in sous_dossiers(&racine.join("rust")) {
            let base = rust::dossier(self.store(), &id);
            let nom = projets.get(&id);
            // Les modules d'un projet qui existe restent : ses cartes tournent avec.
            let (quoi, perte) = match nom {
                Some(_) => (
                    base.join("home"),
                    tr!(
                        "La prochaine compilation repart de zéro : plus lente, et les crates se reprennent sur Internet. Les cartes gardent leur module."
                    ),
                ),
                None => (base, tr!("Rien : ce projet n'existe plus.")),
            };
            lignes.push(self.ligne_projet("compilations:rust", &id, nom, "Rust", &quoi, perte));
        }
        for id in sous_dossiers(&racine.join("caches")) {
            let quoi = recettes::dossier_caches(self.store(), &id);
            let nom = projets.get(&id);
            let perte = match nom {
                Some(_) => {
                    tr!(
                        "Ce que les recettes ont téléchargé ou installé dans leur dossier personnel (npm, Cargo, pip…) se reprendra sur Internet. Les fichiers du projet ne bougent pas."
                    )
                }
                None => tr!("Rien : ce projet n'existe plus."),
            };
            lignes.push(self.ligne_projet(
                "compilations:recettes",
                &id,
                nom,
                tr!("recettes"),
                &quoi,
                perte,
            ));
        }
        lignes.retain(|l| l.octets > 0);
        lignes
    }

    fn ligne_projet(
        &self,
        debut: &str,
        id: &str,
        nom: Option<&String>,
        detail: &str,
        quoi: &Path,
        perte: &str,
    ) -> Ligne {
        let Poids { octets, rendus } = peser(&[quoi.to_path_buf()]);
        Ligne {
            cle: format!("{debut}:{id}"),
            nom: nom.map_or_else(|| tr!("Projet supprimé").into(), String::clone),
            detail: detail.into(),
            octets,
            rendus,
            perte: perte.into(),
            sert: self.en_travail(id).then(|| dire(TRAVAILLE).into()),
        }
    }

    fn corbeille(&self) -> Vec<Ligne> {
        let jetes = self.store().corbeille().into_iter();
        jetes
            .map(|j| {
                let Poids { octets, rendus } = peser(&[j.chemin]);
                Ligne {
                    cle: format!("corbeille:{}", j.dossier),
                    nom: j.nom.unwrap_or_else(|| tr!("Projet illisible").into()),
                    // La date, telle quelle : l'interface la dit en français.
                    detail: j.quand,
                    octets,
                    rendus,
                    perte: tr!("Le projet et ses fichiers, pour de bon, avec les valeurs de ses secrets. Seule une sauvegarde pourrait encore le ramener.").into(),
                    sert: None,
                }
            })
            .collect()
    }

    fn copies(&self, projets: &HashMap<String, String>) -> Result<Vec<Ligne>, ApiError> {
        let depot = Depot::new(self.dossier_sauvegardes(&self.store().settings()?));
        let lignes = depot.projets().into_iter().map(|id| {
            let toutes = depot.lister(&id);
            let vieilles = depot.anciennes(&id);
            Ligne {
                cle: format!("sauvegardes:{id}"),
                nom: projets
                    .get(&id)
                    .cloned()
                    .or_else(|| Some(tr!("{} (supprimé)", toutes.first()?.projet)))
                    .unwrap_or_default(),
                detail: trn!(toutes.len(), "{n} sauvegarde", "{n} sauvegardes"),
                octets: peser(&depot.dossiers(&id, &toutes)).octets,
                rendus: peser(&depot.dossiers(&id, &vieilles)).rendus,
                perte: perte_des_copies(vieilles.len(), toutes.len() - vieilles.len()),
                sert: vieilles
                    .is_empty()
                    .then(|| tr!("Rien à retirer : il ne reste que l'utile.").into()),
            }
        });
        Ok(lignes.collect())
    }

    fn versions(&self, projets: &HashMap<String, String>) -> Vec<Ligne> {
        let mut lignes: Vec<Ligne> = projets
            .iter()
            .filter_map(|(id, nom)| {
                let dossier = self.store().dossier_versions(id).ok()?;
                // Regarder ne crée rien.
                if !dossier.is_dir() {
                    return None;
                }
                let h = Historique::ouvrir(&dossier).ok()?;
                let nombre = h.nombre().ok()? as usize;
                let rendus = h.place_des_versions().ok()?;
                Some(Ligne {
                    cle: format!("versions:{id}"),
                    nom: nom.clone(),
                    detail: trn!(nombre, "{n} version", "{n} versions"),
                    octets: peser(&[dossier]).octets,
                    rendus,
                    perte: tr!("La carte Code ne montrera plus les changements passés et ne pourra plus y revenir. Les fichiers d'aujourd'hui ne bougent pas.").into(),
                    sert: if nombre == 0 {
                        Some(tr!("Rien à retirer : il ne reste que la dernière mesure des fichiers.").into())
                    } else {
                        self.en_travail(id).then(|| dire(TRAVAILLE).into())
                    },
                })
            })
            .collect();
        lignes.sort_by(|a, b| a.nom.cmp(&b.nom).then_with(|| a.cle.cmp(&b.cle)));
        lignes
    }

    /// Les empreintes que cite un projet, ouvert ou fermé.
    fn pieces_citees(&self, projet: &str) -> Option<HashSet<String>> {
        let salle = self.inner.rooms.lock().unwrap().get(projet).cloned();
        match salle {
            Some(r) => r.pieces_citees(),
            None => pieces::citees_sur_le_disque(self.store(), projet),
        }
    }

    fn pieces(&self, projets: &HashMap<String, String>) -> Vec<Ligne> {
        let mut lignes: Vec<Ligne> = projets
            .iter()
            .filter_map(|(id, nom)| {
                let rangement = pieces::Rangement::de(self.store(), id);
                let octets = rangement.poids();
                if octets == 0 {
                    return None;
                }
                let rendus = rangement.a_rendre(pieces::DELAI_A_LA_MAIN, || self.pieces_citees(id));
                Some(Ligne {
                    cle: format!("pieces:{id}"),
                    nom: nom.clone(),
                    detail: String::new(),
                    octets,
                    rendus,
                    perte: tr!("Les documents que ni l'état d'une carte, ni un sujet, ni un message ne cite plus. Les autres restent.").into(),
                    sert: (rendus == 0)
                        .then(|| tr!("Rien à retirer : le projet s'en sert, ou ils viennent d'arriver.").into()),
                })
            })
            .collect();
        lignes.sort_by(|a, b| a.nom.cmp(&b.nom).then_with(|| a.cle.cmp(&b.cle)));
        lignes
    }

    async fn poste(&self, sorte: Sorte) -> Result<Poste, ApiError> {
        let (lignes, erreurs) = match sorte {
            Sorte::Images => self.images().await,
            _ => {
                let s = self.clone();
                let lire = move || -> Result<Vec<Ligne>, ApiError> {
                    let projets = s.noms_des_projets()?;
                    Ok(match sorte {
                        Sorte::Modeles => {
                            let modeles = s.voice().models();
                            lignes_modeles(&modeles, &s.emplois(&modeles)?)
                        }
                        Sorte::Compilations => s.compilations(&projets),
                        Sorte::Corbeille => s.corbeille(),
                        Sorte::Sauvegardes => s.copies(&projets)?,
                        Sorte::Versions => s.versions(&projets),
                        Sorte::Pieces => s.pieces(&projets),
                        Sorte::Images => Vec::new(),
                    })
                };
                let lignes = tokio::task::spawn_blocking(lire)
                    .await
                    .map_err(|e| ApiError::Internal(e.into()))??;
                (lignes, Vec::new())
            }
        };
        Ok(Poste {
            cle: sorte,
            nom: sorte.nom(),
            aide: sorte.aide(),
            octets: lignes.iter().map(|l| l.octets).sum(),
            lignes,
            erreurs,
        })
    }

    /// Efface ce que tient cette clé, déjà retrouvée dans la liste.
    async fn effacer(&self, sorte: Sorte, reste: &str) -> Result<(), String> {
        match sorte {
            Sorte::Images => {
                let (moteur, nom) = reste.split_once(':').ok_or(tr!("clé illisible"))?;
                let moteurs = self.moteurs();
                let m = moteurs.iter().find(|m| nom_moteur(m.kind) == moteur);
                images::retirer(m.ok_or(tr!("Ce moteur de conteneurs n'est plus là."))?, nom).await
            }
            Sorte::Modeles => {
                let r = self.voice().manager().remove(reste);
                self.modele_de_sens_change();
                r.map(|_| ()).map_err(|e| e.to_string())
            }
            Sorte::Compilations => {
                // Aucune compilation ne commence pendant qu'on efface.
                let _une = rust::pause().ok_or(tr!(
                    "Une compilation est en cours : réessaie quand elle aura fini."
                ))?;
                let (quoi, id) = reste.split_once(':').ok_or(tr!("clé illisible"))?;
                let dossier = match quoi {
                    "recettes" => recettes::dossier_caches(self.store(), id),
                    _ if self.store().project(id).is_ok() => {
                        rust::dossier(self.store(), id).join("home")
                    }
                    _ => rust::dossier(self.store(), id),
                };
                a_part(move || vider(&dossier)).await
            }
            Sorte::Corbeille => self.jeter(reste).await,
            Sorte::Sauvegardes => {
                let (s, id) = (self.clone(), reste.to_string());
                a_part(move || s.retirer_anciennes(&id).map_err(|e| e.to_string())).await
            }
            Sorte::Pieces => {
                let (s, id) = (self.clone(), reste.to_string());
                a_part(move || {
                    let rangement = pieces::Rangement::de(s.store(), &id);
                    rangement.nettoyer(pieces::DELAI_A_LA_MAIN, || s.pieces_citees(&id));
                    Ok(())
                })
                .await
            }
            Sorte::Versions => {
                let salle = self.inner.rooms.lock().unwrap().get(reste).cloned();
                let dossier = self.store().dossier_versions(reste);
                a_part(move || match salle {
                    Some(r) => r.chat().code().oublier_versions().map_err(|e| e.texte()),
                    None => dossier
                        .and_then(|d| Historique::ouvrir(&d)?.oublier_versions())
                        .map_err(|e| e.to_string()),
                })
                .await
            }
        }
    }
}

async fn a_part(f: impl FnOnce() -> Result<(), String> + Send + 'static) -> Result<(), String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

/// Efface un dossier ; ce que le PC refuse (un fichier d'un autre compte) se dit.
fn vider(dossier: &PathBuf) -> Result<(), String> {
    match std::fs::remove_dir_all(dossier) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(tr!("Le PC a refusé d'effacer {} : {e}.", dossier.display()))
        }
        _ => Ok(()),
    }
}

/// `GET /api/place`
pub(crate) async fn lire(State(s): State<AppState>) -> Result<Json<Place>, ApiError> {
    let mut postes = Vec::new();
    for sorte in Sorte::TOUTES {
        postes.push(s.poste(sorte).await?);
    }
    let disque = rustix::fs::statvfs(s.store().root()).ok();
    Ok(Json(Place {
        libre: disque
            .as_ref()
            .map(|d| d.f_bavail.saturating_mul(d.f_frsize)),
        taille: disque.map(|d| d.f_blocks.saturating_mul(d.f_frsize)),
        postes,
    }))
}

/// `POST /api/place/nettoyer` `{ cle }` : une ligne, relue juste avant.
pub(crate) async fn nettoyer(
    State(s): State<AppState>,
    Json(d): Json<Demande>,
) -> Result<Json<Fait>, ApiError> {
    let _un = UN.lock().await;
    let (sorte, reste) = Sorte::lire(&d.cle).ok_or_else(|| ApiError::NotFound(d.cle.clone()))?;
    let ligne = s
        .poste(sorte)
        .await?
        .lignes
        .into_iter()
        .find(|l| l.cle == d.cle);
    let Some(ligne) = ligne else {
        return Err(ApiError::Conflict(
            tr!("Cette ligne n'est plus là : la liste a changé entre-temps.").into(),
        ));
    };
    if let Some(sert) = ligne.sert {
        return Err(ApiError::Conflict(sert));
    }
    s.effacer(sorte, reste).await.map_err(ApiError::Conflict)?;
    tracing::info!(quoi = %d.cle, octets = ligne.rendus, "place rendue");
    Ok(Json(Fait {
        rendus: ligne.rendus,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_key_names_its_kind_and_the_rest() {
        assert_eq!(
            Sorte::lire("images:podman:localhost/a:1"),
            Some((Sorte::Images, "podman:localhost/a:1"))
        );
        for s in Sorte::TOUTES {
            assert_eq!(Sorte::lire(&format!("{}:x", s.mot())), Some((s, "x")));
            assert_eq!(json!(s), s.mot(), "la clé du poste est son mot");
            assert!(s.aide().ends_with('.'));
        }
        assert_eq!(
            Sorte::TOUTES.map(Sorte::nom)[1..4],
            ["Modèles", "Compilations et téléchargements", "Corbeille"]
        );
        assert_eq!(Sorte::lire("images"), None);
        assert_eq!(Sorte::lire("projets:x"), None);
    }

    #[test]
    fn an_image_says_whether_it_still_serves() {
        let actuelles = images_actuelles(&Choisies::new());
        assert_eq!(actuelles.len(), 7 * 2 + 2);
        let courante = {
            let r = binome_agents::catalog::agent("opencode").unwrap();
            container::image_tag("opencode", &r.container.unwrap(), false, &Choisies::new())
        };
        let image = |nom: &str, sorte: &str, sert| Image {
            nom: nom.into(),
            sorte: sorte.into(),
            octets: 5,
            sert,
        };
        let dire = |i: &Image| ligne_image(RuntimeKind::Docker, i, &actuelles);
        let l = dire(&image(&format!("localhost/{courante}"), "opencode", true));
        assert_eq!(l.cle, format!("images:docker:localhost/{courante}"));
        assert_eq!(
            (l.nom.as_str(), l.detail),
            ("opencode", format!("la version en cours, {courante}"))
        );
        assert!(l.perte.contains("reconstruira") && l.sert.is_some());
        let l = dire(&image("binome-codex:0123456789ab", "codex", false));
        assert_eq!(l.nom, "Codex");
        assert!(l.detail.starts_with("une ancienne version, "));
        assert!(l.perte.starts_with("Rien") && l.sert.is_none());
        let l = dire(&image("binome-recettes:0123456789ab", "recettes", false));
        assert_eq!(
            (l.nom.as_str(), l.detail.as_str()),
            ("Recettes des projets", "binome-recettes:0123456789ab")
        );
        let l = dire(&image("binome-hublot:0123456789ab", "hublot", false));
        assert_eq!(
            (l.nom.as_str(), l.detail.as_str()),
            ("Bureaux Hublot", "binome-hublot:0123456789ab")
        );
        assert!(l.perte.starts_with("Un bureau qui en a besoin"));
        let l = dire(&image(&container::documents_tag(), "documents", false));
        assert!(l.nom.starts_with("Documents") && l.detail.starts_with("la version en cours"));
        assert_eq!((l.octets, l.rendus), (5, 5));
        let l = dire(&image(&container::images_tag(), "images", false));
        assert!(l.nom == "Retouche d'images" && l.detail.starts_with("la version en cours"));
        let l = dire(&image(&navigateur::tag(), "navigateur", false));
        assert!(l.nom == "Navigateur des agents" && l.detail.starts_with("la version en cours"));
    }

    fn modele(id: &str, usage: Usage, state: EtatModele, received: u64) -> ModelEntry {
        ModelEntry {
            id: id.into(),
            name: id.to_uppercase(),
            engine: serde_json::from_value(json!("whisper")).unwrap(),
            usage,
            size: 10,
            languages: String::new(),
            license: String::new(),
            why: String::new(),
            source: None,
            state,
            received,
            message: None,
            usable: true,
            reason: None,
            removable: true,
            path: None,
        }
    }

    #[test]
    fn a_model_in_use_says_what_for() {
        use EtatModele::*;
        let ailleurs = ModelEntry {
            source: Some("VoxType".into()),
            ..modele("voxtype", Usage::Transcription, Installed, 10)
        };
        let liste = [
            modele("dicte", Usage::Transcription, Installed, 10),
            modele("autre", Usage::Transcription, Installed, 10),
            modele("vad", Usage::Vad, Installed, 1),
            modele("lit", Usage::Lecture, Installed, 10),
            modele("sens", Usage::Sens, Installed, 10),
            modele("court", Usage::Sens, Partial, 4),
            modele("arrive", Usage::Sens, Downloading, 4),
            modele("rien", Usage::Sens, Absent, 0),
            modele("vide", Usage::Sens, Partial, 0),
            ailleurs,
        ];
        let servent = |e: &Emplois| -> Vec<(String, bool)> {
            lignes_modeles(&liste, e)
                .into_iter()
                .map(|l| (l.cle, l.sert.is_some()))
                .collect()
        };
        let attendu = |s: [bool; 7]| -> Vec<(String, bool)> {
            ["dicte", "autre", "vad", "lit", "sens", "court", "arrive"]
                .iter()
                .zip(s)
                .map(|(n, s)| (format!("modeles:{n}"), s))
                .collect()
        };
        assert_eq!(
            servent(&Emplois::default()),
            attendu([false, false, false, false, false, false, true])
        );
        let tout = Emplois {
            transcrivent: HashSet::from(["dicte".to_string()]),
            lecture: true,
            sens: true,
        };
        assert_eq!(
            servent(&tout),
            attendu([true, false, true, true, true, false, true])
        );
        let l = lignes_modeles(&liste, &tout);
        assert_eq!(
            (l[0].nom.as_str(), l[0].octets, l[0].rendus),
            ("DICTE", 10, 10)
        );
        assert!(l[0].detail.is_empty() && l[0].perte.contains("télécharger de nouveau"));
        assert_eq!(
            (l[5].detail.as_str(), l[5].octets),
            ("téléchargement inachevé", 4)
        );
        assert!(l[5].perte.contains("zéro"));
    }

    #[tokio::test]
    async fn the_settings_say_which_models_serve() {
        let d = tempfile::tempdir().unwrap();
        let s = AppState::new(binome_store::Store::open(d.path()).unwrap(), "j");
        let modeles = [
            modele("un", Usage::Transcription, EtatModele::Installed, 10),
            modele("deux", Usage::Transcription, EtatModele::Installed, 10),
        ];
        let regler = |f: &dyn Fn(&mut binome_store::Settings)| {
            let mut r = s.store().settings().unwrap();
            f(&mut r);
            s.store().save_settings(&r).unwrap();
            s.emplois(&modeles).unwrap()
        };
        let emplois = |transcrit: Option<&str>, lecture, sens| Emplois {
            transcrivent: transcrit.into_iter().map(String::from).collect(),
            lecture,
            sens,
        };
        // Un second niveau, d'accord avec le premier, ne l'annule pas.
        let projet = s.store().create_project("P").unwrap().id;
        assert_eq!(regler(&|_| ()), emplois(Some("un"), true, true));
        let e = regler(&|r| {
            r.voice_model = "deux".into();
            r.speech = Speech::Off;
            r.voice_reply = true;
            r.knowledge = Knowledge::Off;
        });
        assert_eq!(e, emplois(Some("deux"), true, false));
        let rien = |r: &mut binome_store::Settings| {
            r.voice_engine = VoiceEngine::Tool;
            r.voice_reply = false;
            r.knowledge = Knowledge::On;
            r.knowledge_model = KnowledgeModel::Off;
        };
        assert_eq!(regler(&rien), Emplois::default());
        // Un projet archivé ne lit plus rien à voix haute.
        let changer = |archive| {
            let f = |p: &mut binome_store::ProjectInfo| {
                p.archived = archive;
                p.overrides.speech = Some(Speech::Auto);
            };
            s.store().update_project(&projet, f).unwrap();
            s.emplois(&modeles).unwrap().lecture
        };
        assert!(changer(false));
        assert!(!changer(true));
    }

    #[test]
    fn a_folder_that_is_gone_is_already_clean() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(vider(&d.path().join("rien")), Ok(()));
        std::fs::write(d.path().join("f"), "x").unwrap();
        let err = vider(&d.path().join("f")).unwrap_err();
        assert!(err.contains("refusé"), "{err}");
        assert_eq!(sous_dossiers(d.path()), Vec::<String>::new());
    }

    #[test]
    fn the_loss_of_old_backups_agrees_with_their_number() {
        let suite = "Tu ne pourras plus revenir à ces dates ;";
        for (vieilles, restent, dit) in [
            (
                0,
                0,
                "0 ancienne sauvegarde automatique. {} la dernière copie reste.",
            ),
            (
                1,
                1,
                "1 ancienne sauvegarde automatique. {} la dernière copie reste.",
            ),
            (
                2,
                1,
                "2 anciennes sauvegardes automatiques. {} la dernière copie reste.",
            ),
            (
                1,
                2,
                "1 ancienne sauvegarde automatique. {} 2 copies restent, dont la dernière.",
            ),
            (
                3,
                5,
                "3 anciennes sauvegardes automatiques. {} 5 copies restent, dont la dernière.",
            ),
        ] {
            assert_eq!(
                perte_des_copies(vieilles, restent),
                dit.replace("{}", suite)
            );
        }
    }
}
