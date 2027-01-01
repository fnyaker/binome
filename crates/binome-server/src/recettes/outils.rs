//! Les outils MCP des recettes : `lister_recettes`, `lancer_recette`,
//! `lire_journal`, `arreter_recette`, `capturer_apercu`, `demander_avis`,
//! `tester_version`, `noter_bug`, `deployer` et `remettre_donnees`.
//! Les sorties sont courtes, le journal complet se lit à la demande. Voir `docs/apercu.md`.

use std::time::{Duration, Instant};

use base64::Engine as _;
use binome_core::protocol::ApprovalKind;
use binome_core::recettes::{DEPLOYER, DONNEES, FICHIER, MONTRER, Recette};
use binome_langue::{dire, tr};
use binome_store::apercus::VersionMontree;
use serde_json::{Value, json};

use super::apercu::Cible;
use super::execution::{Etat, Execution};
use super::services::{self, PAS_EN_COPIE};
use super::{Ailleurs, RELANCES_MAX, api, capture, ecran};
use crate::AppState;
use crate::chat::Instance;
use crate::mcp::{num_arg, opt_text_arg, text_arg};
use crate::navigateur::lieu::{self, ABSENT};
use crate::room::Room;

/// Ce qu'un appel attend, par défaut et au plus : au-delà, l'agent reprend
/// la main et il est prévenu à la fin.
const ATTENTE: f64 = 45.0;
const ATTENTE_MAX: f64 = 600.0;
const LIGNES: usize = 100;
const LIGNES_MAX: usize = 1000;
/// Le journal rendu à un agent, en caractères.
const CARACTERES_MAX: usize = 40_000;

/// Laissé à la page avant l'image, par défaut.
pub(super) const POSE: Duration = Duration::from_secs(3);

/// Les tailles d'écran de l'aperçu, comme dans la carte.
const TAILLES: [(&str, (u32, u32)); 3] = [
    ("pc", (1280, 800)),
    ("tablette", (820, 1180)),
    ("telephone", (390, 844)),
];

/// Ce que rend un outil : un texte, et parfois une image PNG.
pub(crate) struct Rendu {
    pub(crate) texte: String,
    pub(crate) png: Option<String>,
}

impl From<String> for Rendu {
    fn from(texte: String) -> Self {
        Rendu { texte, png: None }
    }
}

pub(crate) fn tool_list() -> Vec<Value> {
    let nom = json!({ "type": "string", "description": tr!("Le nom de la recette.") });
    vec![
        json!({
            "name": "lister_recettes",
            "description": tr!("Les commandes courtes du projet ({FICHIER}) et leur état. Sans fichier : une proposition d'après le projet, à écrire (puis à corriger) toi-même. Noms habituels : lancer, construire, verifier, tester, montrer (l'application, vue par l'humain dans une carte Aperçu), deployer (publier hors du PC, toujours avec l'accord de l'humain). Une application à fenêtre a « ecran »: true au lieu de « serveur » ; des services Compose ont « compose »: \"compose.yaml\" au lieu de « commande » (voir deployer). « donnees » remet les données d'essai."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "lancer_recette",
            "description": tr!("Lance une recette et rend une sortie courte : le résultat et les erreurs utiles. Préfère-la aux longues commandes. Si elle dure plus que « attendre », tu reprends la main et tu seras prévenu de la fin. Un serveur (montrer) est relancé seul quand les fichiers changent."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nom": nom,
                    "attendre": { "type": "number", "minimum": 0, "maximum": ATTENTE_MAX, "description": tr!("Secondes à attendre la fin (45 par défaut).") }
                },
                "required": ["nom"]
            }
        }),
        json!({
            "name": "lire_journal",
            "description": tr!("La fin du journal complet de la dernière exécution d'une recette."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recette": nom,
                    "service": { "type": "string", "description": tr!("Pour des services : un seul d'entre eux.") },
                    "filtre": { "type": "string", "description": tr!("Ne garde que les lignes qui contiennent ce texte.") },
                    "lignes": { "type": "number", "minimum": 1, "maximum": LIGNES_MAX, "description": tr!("100 par défaut.") }
                },
                "required": ["recette"]
            }
        }),
        json!({
            "name": "arreter_recette",
            "description": tr!("Arrête une recette en cours, serveur compris."),
            "inputSchema": { "type": "object", "properties": { "nom": nom }, "required": ["nom"] }
        }),
        json!({
            "name": "capturer_apercu",
            "description": tr!("Une image de l'application servie par une recette (montrer par défaut), avec les messages et les erreurs de sa console. Pour une application à fenêtre (recette « ecran »), sa fenêtre telle qu'elle est. Regarde ton travail avant de dire que c'est fini."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recette": nom,
                    "chemin": { "type": "string", "description": tr!("La page : /reglages, /?a=1 (/ par défaut).") },
                    "taille": { "type": "string", "enum": TAILLES.map(|(n, _)| n), "description": tr!("pc par défaut.") },
                    "attendre": { "type": "number", "minimum": 0, "maximum": 30, "description": tr!("Secondes laissées à la page avant l'image (3 par défaut).") }
                }
            }
        }),
        json!({
            "name": "demander_avis",
            "description": tr!("Demande à l'humain son avis sur l'application montrée, dans la carte Aperçu (posée s'il n'y en a pas) : bon, à changer, ou annuler. Montre dès que l'essentiel marche, sans attendre les tests complets : Binome lance la recette « tester » derrière, sur une copie figée du code. Vérifie d'abord avec capturer_apercu ; la réponse arrive dans le fil."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "question": { "type": "string", "description": tr!("Ce que tu viens de changer et ce que tu veux savoir, en une phrase.") },
                    "recette": nom,
                    "variantes": {
                        "type": "array", "minItems": 2, "maxItems": 3,
                        "description": tr!("Quand l'humain veut choisir entre deux ou trois façons de faire : une page de l'application pour chacune (par exemple /?variante=b). Il en garde une."),
                        "items": { "type": "object", "required": ["nom", "chemin"], "properties": {
                            "nom": { "type": "string", "description": tr!("Ce qui la distingue, en deux ou trois mots.") },
                            "chemin": { "type": "string" }
                        } }
                    }
                }
            }
        }),
        json!({
            "name": "tester_version",
            "description": tr!("Relance les tests complets (la recette « tester ») de la dernière version montrée, en arrière-plan, sur une copie figée du code actuel : après une correction qui ne change pas ce que l'humain voit. demander_avis les lance déjà. Si ces tests sont longs, une recette « tester-vite », qui lit les fichiers changés dans $FICHIERS, passe avant eux."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "noter_bug",
            "description": tr!("Après avoir corrigé un bug que les tests avaient laissé passer : le test qui échouait avant ta correction et l'attrape maintenant, et quelle sorte de test aurait dû l'attraper. L'humain le lit dans la carte Qualité."),
            "inputSchema": {
                "type": "object",
                "required": ["test", "genre"],
                "properties": {
                    "test": { "type": "string", "description": tr!("Son fichier et son nom.") },
                    "genre": { "enum": ["exemple", "limites", "parcours", "image", "moment", "autre"], "description": tr!("exemple : un cas simple de la demande ; limites : valeur limite, propriété, entrée au hasard ; parcours : bout en bout ; image : aspect ; moment : ordre, délai, choses en même temps.") },
                    "resume": { "type": "string", "description": tr!("Le bug en une phrase, si l'humain ne l'a pas signalé lui-même.") }
                }
            }
        }),
    ]
}

/// Ceux des services du projet (voir `docs/services.md`).
pub(crate) fn tool_list_services() -> Vec<Value> {
    let recette = json!({ "type": "string", "description": tr!("La recette « compose » ; absente : celle du projet.") });
    vec![
        json!({
            "name": "deployer",
            "description": tr!("Lance sur ce PC les services du projet (base de données, API, site…) décrits par son fichier Compose, et rend l'état et l'adresse de chacun. Écris compose.yaml toi-même s'il manque. Binome le vérifie : ni privileged, ni réseau de l'hôte, ni dossier hors du projet, ni socket du moteur, ni capacité ajoutée. L'humain accepte avant le lancement. Les autres recettes joignent un port publié à 127.0.0.1. Pour publier hors du PC, c'est la recette « deployer ». lire_journal lit chaque service, arreter_recette les arrête."),
            "inputSchema": { "type": "object", "properties": {
                "recette": recette,
                "attendre": { "type": "number", "minimum": 0, "maximum": ATTENTE_MAX, "description": tr!("Secondes à attendre (45 par défaut).") }
            } }
        }),
        json!({
            "name": "remettre_donnees",
            "description": tr!("Remet les données d'essai du projet à zéro : efface les volumes de ses services, les relance, puis lance la recette « {DONNEES} » qui les remplit, si elle existe. L'humain accepte avant."),
            "inputSchema": { "type": "object", "properties": { "recette": recette } }
        }),
    ]
}

/// La fin d'un journal : au plus `lignes` lignes, parmi celles qui
/// contiennent `filtre`.
pub(super) fn extrait(journal: &str, filtre: Option<&str>, lignes: usize) -> String {
    let filtre = filtre.unwrap_or_default().to_lowercase();
    let gardees: Vec<&str> = journal
        .lines()
        .filter(|l| l.to_lowercase().contains(&filtre))
        .collect();
    gardees[gardees.len().saturating_sub(lignes)..].join("\n")
}

fn bilan(e: &Execution) -> String {
    let duree = format!("{:.1} s", e.duree().as_secs_f64());
    let nom = &e.recette;
    match e.etat() {
        Etat::Preparation => tr!("« {nom} » se prépare depuis {duree}."),
        Etat::EnCours => tr!("« {nom} » est en cours depuis {duree}."),
        Etat::Prete if e.ailleurs.is_some() => {
            tr!("« {nom} » répond, depuis ta copie : capturer_apercu te la montre.")
        }
        Etat::Prete if e.bureau() => {
            tr!("« {nom} » est ouverte sur le bureau de l'humain : tu ne la vois pas.")
        }
        Etat::Prete if e.definition.est_compose() && e.cible().is_none() => {
            tr!("« {nom} » : les services tournent.")
        }
        Etat::Prete if e.definition.ecran => {
            tr!(
                "« {nom} » a ouvert sa fenêtre : l'humain la voit dans une carte Aperçu, capturer_apercu te la montre."
            )
        }
        Etat::Prete => tr!("« {nom} » répond : l'humain la voit dans une carte Aperçu."),
        Etat::Reussie => tr!("« {nom} » a réussi en {duree}."),
        Etat::Echouee => match e.code() {
            Some(c) => tr!("« {nom} » a échoué en {duree} (code {c})."),
            None => tr!("« {nom} » a échoué en {duree}."),
        },
        Etat::Arretee => tr!("« {nom} » a été arrêtée après {duree}."),
        Etat::TropLongue => tr!("« {nom} » a dépassé son délai ({duree})."),
    }
}

/// Le résultat d'une exécution, tel qu'un agent le lit.
pub(crate) fn rapport(e: &Execution) -> String {
    let resume = e.resume();
    if resume.is_empty() {
        return bilan(e);
    }
    format!("{}\n\n{resume}", bilan(e))
}

/// Le nom sous lequel tourne la recette `nom` d'un agent.
pub(crate) fn cle(ailleurs: Option<&Ailleurs>, nom: &str) -> String {
    ailleurs.map_or(nom.to_string(), |a| a.cle(nom))
}

async fn lister(room: &Room, ailleurs: Option<&Ailleurs>) -> Result<String, String> {
    let Some(r) = room.recettes_dans(ailleurs)? else {
        let p = room.proposer_recettes_dans(ailleurs)?;
        if p.recettes.is_empty() {
            return Ok(tr!(
                "Pas encore de recettes, et rien de connu dans le projet. Écris {FICHIER}, par exemple :\n{}",
                json!({ "version": 1, "recettes": {
                    "tester": { "commande": "…" },
                    "montrer": { "commande": "… --port $PORT", "serveur": true }
                }})
            ));
        }
        return Ok(tr!(
            "Pas encore de recettes. Proposition, à vérifier puis à écrire dans {FICHIER} :\n{}",
            p.json()
        ));
    };
    let mut lignes: Vec<String> = r
        .recettes
        .iter()
        .map(|(nom, d)| {
            let sorte = match d {
                _ if d.ecran => tr!(" (fenêtre)"),
                _ if d.est_compose() => tr!(" (services)"),
                _ if d.serveur => tr!(" (serveur)"),
                _ => "",
            };
            let texte = if d.description.is_empty() {
                d.quoi()
            } else {
                d.description.clone()
            };
            let etat = room
                .derniere_execution(&cle(ailleurs, nom))
                .map(|e| format!(" — {}", bilan(&e)))
                .unwrap_or_default();
            tr!("- {nom}{sorte} : {texte}{etat}")
        })
        .collect();
    for nom in r.recettes.keys() {
        let vus = room.etat_services(nom).await;
        lignes.extend(vus.iter().map(|s| format!("  {}", services::dire(s))));
    }
    Ok(lignes.join("\n"))
}

/// L'accord de l'humain avant que l'agent ne lance la recette. Dans un
/// conteneur, elle ne peut rien de plus que lui. Sur le PC, c'est une commande
/// comme une autre ; des services se fabriquent avec le réseau du PC ; publier
/// en sort.
async fn accorder(room: &Room, agent: &Instance, nom: &str, r: &Recette) -> Result<(), String> {
    let chat = room.chat();
    let titre = tr!("Lancer « {nom} » : {}", r.quoi());
    let publie = nom == DEPLOYER;
    let sorte = if publie {
        ApprovalKind::Push
    } else {
        ApprovalKind::Permission
    };
    if r.est_compose() {
        let plan = room.plan_services(r, Some(agent))?;
        chat.approve_detail(agent, sorte, &titre, &plan.detail())
            .await?;
        // Le fichier a pu changer pendant que l'humain lisait la demande.
        if room.plan_services(r, Some(agent))?.empreinte() != plan.empreinte() {
            return Err(tr!("{} a changé entre-temps : relance-la.", r.compose));
        }
    } else if publie || chat.moteur_des_recettes(Some(agent)).await?.is_none() {
        chat.approve(agent, sorte, &titre).await?;
    }
    Ok(())
}

async fn lancer(
    room: &Room,
    agent: &Instance,
    ailleurs: Option<&Ailleurs>,
    nom: &str,
    args: &Value,
) -> Result<String, String> {
    let attendre = num_arg(args, "attendre")?.unwrap_or(ATTENTE);
    if !(0.0..=ATTENTE_MAX).contains(&attendre) {
        return Err(tr!("« attendre » va de 0 à {ATTENTE_MAX} secondes."));
    }
    if ailleurs.is_some() && nom == DEPLOYER {
        return Err(
            tr!("« deployer » part du projet, pas de ta copie : rends d'abord ton travail avec rendre_copie.").into(),
        );
    }
    let recettes = room.recettes_dans(ailleurs)?.ok_or_else(|| {
        tr!("Le projet n'a pas de recettes : écris {FICHIER} (voir lister_recettes).")
    })?;
    let recette = recettes.trouver(nom)?;
    if ailleurs.is_some() && recette.est_compose() {
        return Err(dire(PAS_EN_COPIE).into());
    }
    accorder(room, agent, nom, recette).await?;
    // Le fichier a pu changer pendant que l'humain lisait la demande.
    if room.recettes_dans(ailleurs)?.as_ref() != Some(&recettes) {
        return Err(tr!("Les recettes ont changé entre-temps : relance-la.").into());
    }
    let mut e = room.lancer_recette_dans(nom, Some(agent), ailleurs)?;
    let fin = Instant::now() + Duration::from_secs_f64(attendre);
    for _ in 0..=RELANCES_MAX {
        let reste = fin.saturating_duration_since(Instant::now());
        if !e.attendre(reste).await && e.prevenir_a_la_fin() {
            break;
        }
        // Un fichier changé pendant qu'elle démarrait : la suivante l'a
        // remplacée, c'est elle qui compte.
        match room.derniere_execution(&e.recette) {
            Some(d) if d.id != e.id => e = d,
            _ => return Ok(rapport_complet(room, &e).await),
        }
    }
    Ok(tr!(
        "{} Tu seras prévenu de la fin ; lire_journal montre où elle en est.",
        bilan(&e)
    ))
}

/// Le résultat, avec l'état de chaque service.
async fn rapport_complet(room: &Room, e: &Execution) -> String {
    let mut texte = rapport(e);
    for s in room.etat_services(&e.recette).await {
        texte.push_str(&format!("\n{}", services::dire(&s)));
    }
    texte
}

/// Outil `deployer` : les services partent du projet, pas de la copie de
/// l'agent.
async fn deployer(room: &Room, agent: &Instance, args: &Value) -> Result<String, String> {
    let nom = room.recette_services(opt_text_arg(args, "recette")?)?;
    lancer(room, agent, None, &nom, args).await
}

/// Outil `remettre_donnees`. Plus long que [`ATTENTE`], l'agent reprend la main
/// et un message lui dit la fin.
async fn remettre_donnees(room: &Room, agent: &Instance, args: &Value) -> Result<String, String> {
    let nom = match opt_text_arg(args, "recette")? {
        Some(nom) => nom.to_string(),
        None => room.recette_des_donnees()?,
    };
    let titre = tr!("Effacer les données d'essai de « {nom} », puis relancer");
    let recettes = room.recettes()?;
    room.chat()
        .approve(agent, ApprovalKind::Delete, &titre)
        .await?;
    for nom in [nom.as_str(), DONNEES] {
        let recette = recettes.as_ref().and_then(|r| r.recettes.get(nom));
        if let Some(r) = recette.filter(|r| !room.services_acceptes(nom, r, Some(agent))) {
            accorder(room, agent, nom, r).await?;
        }
    }
    if room.recettes()? != recettes {
        return Err(tr!("Les recettes ont changé entre-temps : recommence.").into());
    }
    let me = room.me.upgrade().ok_or(tr!("Le projet est fermé."))?;
    let (dire, dite) = tokio::sync::oneshot::channel();
    let agent = agent.clone();
    tokio::spawn(async move {
        let fin = me.remettre_donnees(&nom, Some(&agent)).await;
        // Personne n'attend plus : l'agent le lit dans le fil.
        if let Err(fin) = dire.send(fin) {
            let texte = fin.unwrap_or_else(|e| tr!("Données d'essai : {e}"));
            let vers = std::slice::from_ref(&agent);
            me.chat()
                .deliver(&binome_core::Actor::system(), &texte, vers);
        }
    });
    match tokio::time::timeout(Duration::from_secs_f64(ATTENTE), dite).await {
        Ok(fin) => fin.map_err(|_| tr!("La remise à zéro s'est interrompue.").to_string())?,
        Err(_) => Ok(tr!("La remise à zéro continue. Tu seras prévenu de la fin.").into()),
    }
}

async fn lire_journal(
    room: &Room,
    ailleurs: Option<&Ailleurs>,
    args: &Value,
) -> Result<String, String> {
    let nom = &cle(ailleurs, text_arg(args, "recette")?);
    let filtre = opt_text_arg(args, "filtre")?;
    let lignes = num_arg(args, "lignes")?.map_or(LIGNES, |n| (n as usize).clamp(1, LIGNES_MAX));
    let e = room
        .derniere_execution(nom)
        .ok_or_else(|| tr!("« {nom} » n'a pas encore été lancée."))?;
    let journal = match opt_text_arg(args, "service")? {
        Some(s) => room.journal_service(&e, s).await?,
        None => e.journal(),
    };
    let texte = extrait(&journal, filtre, lignes);
    if texte.is_empty() {
        return Ok(tr!("{} Aucune ligne.", bilan(&e)));
    }
    let trop = texte.chars().count().saturating_sub(CARACTERES_MAX);
    let fin: String = texte.chars().skip(trop).collect();
    Ok(format!("{}\n\n{fin}", bilan(&e)))
}

/// La page demandée : un chemin de l'application, jamais une autre adresse.
pub(crate) fn page(chemin: Option<&str>) -> Result<&str, String> {
    let chemin = chemin.unwrap_or("/");
    if chemin.starts_with('/') && !chemin.chars().any(|c| c.is_control() || c == ' ') {
        return Ok(chemin);
    }
    Err(tr!("« chemin » commence par / et n'a pas d'espace.").into())
}

/// L'aperçu tel qu'on vient de le prendre.
pub(super) struct Photo {
    taille: (u32, u32),
    /// L'id de la version montrée.
    montree: String,
    /// Celle d'une application à fenêtre.
    fenetre: bool,
    pub(super) capture: capture::Capture,
}

/// L'image de l'aperçu de `nom`, à la taille `voulue`.
pub(super) async fn photographier(
    s: &AppState,
    room: &Room,
    agent: Option<&Instance>,
    nom: &str,
    chemin: &str,
    voulue: &str,
    pose: Duration,
) -> Result<Photo, String> {
    let (_, taille) = TAILLES
        .into_iter()
        .find(|(n, _)| *n == voulue)
        .ok_or(tr!("« taille » vaut pc, tablette ou telephone."))?;
    let montree = room
        .recette_montree(nom)
        .ok_or_else(|| tr!("Aucune application ne répond : lance d'abord la recette « {nom} »."))?;
    // Une fenêtre se photographie telle qu'elle est, sans navigateur.
    if let Some(Cible::Ecran(socket)) = montree.cible() {
        let (png, taille) = ecran::photographier(&socket).await?;
        return Ok(Photo {
            taille,
            montree: montree.id.clone(),
            fenetre: true,
            capture: capture::Capture {
                png,
                console: Vec::new(),
            },
        });
    }
    if montree.cible().is_none() {
        return Err(tr!(
            "« {nom} » n'a rien à montrer ici : elle est sur le bureau de l'humain, ou ses services n'ont pas de page."
        ));
    }
    let lieu = room.lieu_du_navigateur(s, agent).await?;
    let base =
        api::adresse(s, &room.id, nom).ok_or(tr!("L'origine des cartes n'est pas démarrée."))?;
    let adresse = format!("{}{chemin}", base.trim_end_matches('/'));
    let domaines = montree.domaines();
    let photo = lieu::Photo {
        adresse: &adresse,
        origine: s.origine().port().unwrap_or_default(),
        domaines: domaines.as_deref(),
    };
    let c = capture::capturer(&lieu, &photo, taille, pose).await?;
    Ok(Photo {
        taille,
        montree: montree.id.clone(),
        fenetre: false,
        capture: c,
    })
}

async fn capturer(
    s: &AppState,
    room: &Room,
    agent: &Instance,
    ailleurs: Option<&Ailleurs>,
    args: &Value,
) -> Result<Rendu, String> {
    let nom = &cle(ailleurs, opt_text_arg(args, "recette")?.unwrap_or(MONTRER));
    let chemin = page(opt_text_arg(args, "chemin")?)?;
    let voulue = opt_text_arg(args, "taille")?.unwrap_or("pc");
    let pose =
        num_arg(args, "attendre")?.map_or(POSE, |a| Duration::from_secs_f64(a.clamp(0.0, 30.0)));
    let photo = photographier(s, room, Some(agent), nom, chemin, voulue, pose)
        .await
        .map_err(|e| {
            if e == dire(ABSENT) {
                tr!("{e} Demande à l'humain de regarder la carte Aperçu (demander_avis).")
            } else {
                e
            }
        })?;
    let (c, taille) = (photo.capture, photo.taille);
    let quoi = if photo.fenetre {
        tr!("La fenêtre")
    } else {
        chemin
    };
    let mut texte = tr!("{quoi} en {}×{}.", taille.0, taille.1);
    let perdue = room
        .derniere_execution(nom)
        .is_some_and(|d| d.id != photo.montree && d.etat().finie());
    if perdue {
        texte.push_str(tr!(" Attention : la dernière version ne démarre pas, c'est la précédente qui est montrée (lire_journal)."));
    }
    if photo.fenetre {
        // Ce qu'elle écrit est dans son journal.
    } else if c.console.is_empty() {
        texte.push_str(tr!(" Console vide."));
    } else {
        texte.push_str(&tr!(" Console :\n{}", c.console.join("\n")));
    }
    Ok(Rendu {
        texte,
        png: Some(base64::engine::general_purpose::STANDARD.encode(c.png)),
    })
}

/// Garde l'image d'une version (ou de ses variantes) qui vient d'être montrée, sans faire attendre
/// l'agent : l'humain la compare à la suivante.
fn garder_images(s: &AppState, room: &Room, v: &VersionMontree) {
    let (s, me, nom) = (s.clone(), room.me.clone(), v.recette.clone());
    let mut pages: Vec<(String, String)> = v
        .variantes
        .iter()
        .map(|x| (x.id.clone(), x.chemin.clone()))
        .collect();
    if pages.is_empty() {
        pages.push((v.id.clone(), "/".into()));
    }
    tokio::spawn(async move {
        for (id, chemin) in pages {
            let Some(room) = me.upgrade() else { return };
            // Sans navigateur, ou si l'application s'arrête : pas d'image.
            if let Ok(p) = photographier(&s, &room, None, &nom, &chemin, "pc", POSE).await {
                room.garder_image(&id, &p.capture.png);
            }
        }
    });
}

/// Répond à l'outil `nom` s'il est d'ici.
pub(crate) async fn call(
    s: &AppState,
    room: &Room,
    agent: &Instance,
    nom: &str,
    args: &Value,
) -> Option<Result<Rendu, String>> {
    let ailleurs = room.ailleurs(agent);
    let ailleurs = ailleurs.as_ref();
    let texte = match nom {
        "lister_recettes" => lister(room, ailleurs).await,
        "lancer_recette" => match text_arg(args, "nom") {
            Ok(nom) => lancer(room, agent, ailleurs, nom, args).await,
            Err(e) => Err(e),
        },
        "deployer" => deployer(room, agent, args).await,
        "remettre_donnees" => remettre_donnees(room, agent, args).await,
        "lire_journal" => lire_journal(room, ailleurs, args).await,
        "arreter_recette" => text_arg(args, "nom").map(|nom| {
            if room.arreter_recette(&cle(ailleurs, nom)) {
                tr!("« {nom} » s'arrête.")
            } else {
                tr!("« {nom} » ne tournait pas.")
            }
        }),
        "demander_avis" => room
            .demander_avis(agent, args)
            .await
            .map(|(texte, version)| {
                garder_images(s, room, &version);
                texte
            }),
        "tester_version" => room.tester_version(agent).await,
        "noter_bug" => room.noter_bug(args),
        "capturer_apercu" => return Some(capturer(s, room, agent, ailleurs, args).await),
        _ => return None,
    };
    Some(texte.map(Rendu::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_is_the_end_of_what_matches() {
        let j = "Un a\ndeux\nun B\nun c";
        assert_eq!(extrait(j, None, 2), "un B\nun c");
        assert_eq!(extrait(j, Some("UN"), 10), "Un a\nun B\nun c");
        assert_eq!(extrait(j, Some("UN"), 1), "un c");
        assert_eq!(extrait(j, Some("zéro"), 1), "");
    }

    #[test]
    fn a_page_stays_in_the_application() {
        assert_eq!(page(None), Ok("/"));
        assert_eq!(page(Some("/a?b=1#c")), Ok("/a?b=1#c"));
        for faux in ["http://x", "@evil.example/", "/a b", "/a\n", ""] {
            assert!(page(Some(faux)).is_err(), "{faux}");
        }
    }

    #[test]
    fn an_agent_knows_who_sees_its_application() {
        let d: binome_core::recettes::Recette =
            serde_json::from_value(json!({ "commande": "x" })).unwrap();
        let dit = |ailleurs| {
            let e = Execution::nouvelle("a", d.clone(), None, ailleurs);
            e.finir(Etat::Prete, None);
            bilan(&e)
        };
        assert_eq!(
            dit(Some("/copie".into())),
            "« a » répond, depuis ta copie : capturer_apercu te la montre."
        );
        assert_eq!(
            dit(None),
            "« a » répond : l'humain la voit dans une carte Aperçu."
        );
    }
}
