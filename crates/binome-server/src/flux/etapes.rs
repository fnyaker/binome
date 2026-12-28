//! Ce que fait chaque étape d'un flux : un agent, un modèle, un script, le
//! canevas, l'humain, un autre flux.

use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use binome_agents::acp::AcpCommand;
use binome_core::fichiers::Chemin;
use binome_core::recettes::{Recette, Recettes};
use binome_core::schema::{ROOT_CANVAS, kind};
use binome_core::{cartes, modeles, ops};
use binome_flux::gabarit::{self, PRECEDENT};
use binome_flux::modele::SORTIE;
use binome_flux::{Champ, Noeud, Sorte, reponse};
use binome_store::heritage::Workspace;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use super::execution::{Demande, Etat, Execution, Issue, Origine};
use super::{Lancement, Quoi};
use crate::bus::{Auteur, Refus};
use crate::chat::canvas::{element_or_error, place};
use crate::chat::flux::{Jetable, ModeleSeul, acteur, conclusion};
use crate::fichiers::{Contenu, lire_contenu};
use crate::recettes::avis::rien_ne_repond;
use crate::room::Room;

/// Durée d'une étape : au plus un jour.
const DELAI_MAX: u64 = 86_400;
const ESSAIS_MAX: u64 = 10;
/// Un script ne rend pas plus de 8 Mio.
const SORTIE_MAX: u64 = 8 << 20;
/// La fin des messages d'erreur d'un script, montrée s'il échoue.
const ERREURS: usize = 4000;
/// Un fichier lu par une étape : 1 Mio au plus.
const FICHIER_MAX: u64 = 1 << 20;
/// Une note qui a beaucoup à dire.
const GRANDE_NOTE: (f64, f64) = (360.0, 280.0);
const NOTE: (f64, f64) = (220.0, 140.0);
/// La carte d'une question posée à l'humain.
const QUESTION: (f64, f64) = (340.0, 300.0);
/// La clé d'état qui dit à une carte l'exécution qui la remplit.
const EXECUTION: &str = "execution";
/// Le titre d'une telle carte : une question entière n'y tient pas.
const TITRE: usize = 80;
/// Où un élément du canevas dit quelle étape l'écrit.
const MARQUE: &str = "flux";

/// Combien de secondes l'étape peut durer ; `None` : autant qu'il faut.
fn delai(n: &Noeud, minutes: u32) -> Option<u64> {
    match (n.entier("delai", 0, 0..=DELAI_MAX), n.sorte) {
        // L'humain répond quand il peut ; un flux appelé a sa propre durée.
        (0, Sorte::Saisie | Sorte::Validation | Sorte::SousFlux) => None,
        (0, _) => Some(u64::from(minutes) * 60),
        (s, _) => Some(s),
    }
}

/// Exécute l'étape, avec ses nouveaux essais et son délai.
pub(super) async fn executer(
    room: &Arc<Room>,
    e: &Arc<Execution>,
    n: &Noeud,
    contexte: Map<String, Value>,
) -> Issue {
    let humain = matches!(n.sorte, Sorte::Saisie | Sorte::Validation);
    let minutes = room
        .chat()
        .effective_project()
        .map_or(10, |p| p.flow_step_minutes);
    let delai = delai(n, minutes);
    let essais = n.entier("essais", 1, 1..=ESSAIS_MAX);
    let essayer = || async {
        let Some(s) = delai else {
            return une_fois(room, e, n, &contexte).await;
        };
        tokio::time::timeout(Duration::from_secs(s), une_fois(room, e, n, &contexte))
            .await
            .unwrap_or_else(|_| {
                Err(if humain {
                    format!("Pas de réponse de l'humain en {}.", duree(s))
                } else {
                    format!("L'étape a dépassé {}.", duree(s))
                })
            })
    };
    for _ in 1..essais {
        match essayer().await {
            Err(erreur) => tracing::debug!(etape = %n.nom, "nouvel essai : {erreur}"),
            fini => return fini,
        }
    }
    essayer().await
}

/// « 45 secondes », « 10 minutes ».
fn duree(secondes: u64) -> String {
    let (nombre, unite) = match secondes {
        s if s % 60 == 0 => (s / 60, "minute"),
        s => (s, "seconde"),
    };
    let s = if nombre > 1 { "s" } else { "" };
    format!("{nombre} {unite}{s}")
}

async fn une_fois(
    room: &Arc<Room>,
    e: &Arc<Execution>,
    n: &Noeud,
    contexte: &Map<String, Value>,
) -> Issue {
    let sortie = match n.sorte {
        Sorte::Agent => agent(room, e, n).await?,
        Sorte::Modele => modele(room, n).await?,
        Sorte::Script => script(room, e, n, contexte).await?,
        Sorte::Afficher => afficher(room, e, n)?,
        Sorte::Lire => lire(room, n)?,
        Sorte::Publier => publier(room, e, n)?,
        Sorte::Saisie => json!(demander(room, e, n).await?),
        Sorte::Validation => {
            let apercu = n.texte("apercu");
            if !apercu.is_empty() {
                if room.recette_montree(apercu).is_none() {
                    return Err(rien_ne_repond(apercu));
                }
                room.montrer_carte(&acteur(&e.flux, &e.nom), None, apercu)?;
            }
            let reponse = demander(room, e, n).await?;
            let oui = reponse.get("accepte") == Some(&json!(true));
            let mut precedent = json!({ "accepte": oui });
            precedent["commentaire"] = reponse.get("commentaire").cloned().unwrap_or(json!(""));
            precedent["valeur"] = contexte.get(PRECEDENT).cloned().unwrap_or_default();
            let branche = if oui { "accepte" } else { "refuse" };
            return Ok((branche.into(), precedent));
        }
        Sorte::SousFlux => sous_flux(room, e, n).await?,
        // Celles-ci se décident sans rien exécuter.
        Sorte::Depart | Sorte::Condition | Sorte::Reunir | Sorte::Boucle | Sorte::Resultat => {
            contexte.get(PRECEDENT).cloned().unwrap_or_default()
        }
    };
    Ok((SORTIE.into(), sortie))
}

/// Ce que répond un agent ou un modèle : du texte, ou les champs demandés. Une
/// réponse mal écrite est redemandée une fois par `encore`.
async fn structurer<F: Future<Output = Result<String, String>>>(
    champs: &[Champ],
    texte: String,
    encore: impl FnOnce(String) -> F,
) -> Result<Value, String> {
    if champs.is_empty() {
        return Ok(texte.into());
    }
    match reponse::lire(champs, &texte) {
        Ok(v) => Ok(v.into()),
        Err(faute) => {
            let texte = encore(reponse::reprise(champs, &faute)).await?;
            reponse::lire(champs, &texte)
                .map(Value::Object)
                .map_err(|e| format!("La réponse n'a pas la forme demandée : {e}"))
        }
    }
}

async fn agent(room: &Arc<Room>, e: &Arc<Execution>, n: &Noeud) -> Result<Value, String> {
    let chat = room.chat();
    let projet = chat.project().ok_or("Projet illisible.")?;
    let voulu = n.texte("agent").to_lowercase();
    let base = projet
        .agents
        .iter()
        .find(|a| a.name.to_lowercase() == voulu);
    if base.is_none() && !voulu.is_empty() {
        return Err(format!(
            "Le projet n'a plus d'agent « {} ».",
            n.texte("agent")
        ));
    }
    let harness = n.texte("harness");
    // L'agent qui attend ce flux ne peut pas y travailler : une copie le fait.
    let occupe = base.is_some_and(|b| e.bloque.as_ref() == Some(&b.id));
    let role = match base {
        Some(b) if !n.texte("role").is_empty() => Some(chat.role_d_etape(b, n.texte("role"))?),
        _ => None,
    };
    // Un rôle ne change pas l'agent du projet : une copie le prend.
    let entier = !n.case("neuf") && !n.case("copie") && role.is_none();
    let _jetable: Option<Jetable>;
    let id = match base {
        Some(b) if harness.is_empty() && entier && !occupe => {
            _jetable = None;
            b.id.clone()
        }
        _ => {
            let choix = (harness, n.texte("modele"), n.texte("effort"));
            let mut copie = base.cloned();
            if let (Some(c), Some(r)) = (&mut copie, &role) {
                c.role = Some(r.id.clone());
                if let Some(conseil) = r.advised.as_ref().filter(|_| harness.is_empty()) {
                    conseil.donner(c);
                }
            }
            let mut reglages = base.map(|b| b.overrides.clone()).unwrap_or_default();
            if n.case("copie") {
                reglages.workspace = Some(Workspace::Copy);
            }
            let j = chat.creer_jetable(&e.id, &n.nom, copie.as_ref(), choix, reglages)?;
            let id = j.id.clone();
            if e.web && role.is_some_and(|r| r.read_only) {
                chat.ouvrir_le_web(&id);
            }
            _jetable = Some(j);
            id
        }
    };
    let champs = n.champs();
    let mut consigne = n.texte("consigne").to_string();
    if !champs.is_empty() {
        consigne.push_str(&reponse::consigne(&champs));
    }
    let demander = |texte: String| {
        let (room, e, etape, id) = (room.clone(), e.clone(), n.id.clone(), id.clone());
        async move {
            let suivi = (Arc::downgrade(&room), e.clone());
            let commence = move |message: &str| {
                suivi.1.repond_dans(&etape, message);
                if let Some(room) = suivi.0.upgrade() {
                    room.annoncer_flux(&suivi.1);
                }
            };
            room.chat()
                .demander_pour_flux((&e.flux, &e.nom), &e.id, &id, &texte, Box::new(commence))
                .await
                .map(|m| conclusion(&m))
        }
    };
    let texte = demander(consigne).await?;
    structurer(&champs, texte, demander).await
}

async fn modele(room: &Arc<Room>, n: &Noeud) -> Result<Value, String> {
    let champs = n.champs();
    let demander = |texte: String| async move {
        let qui = ModeleSeul {
            serveur: n.texte("serveur"),
            harness: n.texte("harness"),
            modele: n.texte("modele"),
            effort: n.texte("effort"),
        };
        room.chat()
            .demander_au_modele(qui, n.texte("consigne"), &texte)
            .await
    };
    let mut texte = n.texte("texte").to_string();
    if !champs.is_empty() {
        texte.push_str(&reponse::consigne(&champs));
    }
    let recu = demander(texte.clone()).await?;
    // Sans mémoire entre deux questions : la demande repart en entier.
    let encore = |reprise: String| demander(format!("{texte}\n\n{reprise}"));
    structurer(&champs, recu, encore).await
}

/// Le script, en une ligne de commande.
fn commande(langage: &str, code: &str) -> String {
    let entre_apostrophes = |t: &str| format!("'{}'", t.replace('\'', r"'\''"));
    match langage {
        "python" => format!("exec python3 -c {}", entre_apostrophes(code)),
        "javascript" => format!("exec node -e {}", entre_apostrophes(code)),
        _ => code.to_string(),
    }
}

async fn script(
    room: &Arc<Room>,
    e: &Arc<Execution>,
    n: &Noeud,
    contexte: &Map<String, Value>,
) -> Result<Value, String> {
    match n.texte("langage") {
        binome_flux::recettes::LANGAGE => return super::recettes::lancer(room, e, n).await,
        binome_flux::recettes::IMAGE => return super::recettes::images(room, e, n).await,
        binome_flux::recettes::SERVICES => return super::recettes::services(room, e, n).await,
        _ => {}
    }
    let entree = match n.params.get("entree") {
        None | Some(Value::Null) => Value::Object(contexte.clone()),
        Some(Value::String(t)) if t.trim().is_empty() => Value::Object(contexte.clone()),
        Some(Value::String(t)) => reponse::sortie_de_script(t),
        Some(v) => v.clone(),
    };
    if n.texte("langage") == binome_flux::modele::RUST {
        return rust(room, n, &entree).await;
    }
    let recettes = room
        .recettes()
        .ok()
        .flatten()
        .unwrap_or_else(Recettes::vides);
    let dossier = match n.texte("dossier").trim().trim_matches('/') {
        "" => String::new(),
        d => Chemin::lire(d)?.relatif,
    };
    let recette = Recette {
        commande: commande(n.texte("langage"), n.texte("code")),
        dossier,
        ..Recette::default()
    };
    let l = room
        .chat()
        .preparer_recette(
            &recettes,
            &recette,
            None,
            None,
            &room.ports_des_services(),
            |_| {},
        )
        .await?;
    let sortie = derouler("Le script", &l, entree.to_string()).await?;
    Ok(reponse::sortie_de_script(&sortie))
}

/// Un programme Rust (docs/rust.md § 5), compilé une fois puis gardé. Il ne voit
/// que son entrée : ni réseau, ni secrets, ni dossiers du projet.
async fn rust(room: &Arc<Room>, n: &Noeud, entree: &Value) -> Result<Value, String> {
    let crates: Vec<String> = (n.liste("crates").iter())
        .filter_map(|c| c.as_str().map(String::from))
        .collect();
    let (chez, source) = (room.clone(), n.texte("code").to_string());
    // Une étape arrêtée laisse finir la compilation : la prochaine fois, le
    // programme est prêt.
    let octets = tokio::spawn(async move { chez.programme_rust(&crates, &source).await })
        .await
        .map_err(|e| format!("La compilation s'est perdue : {e}."))??;
    let rate = |e: std::io::Error| format!("Le programme Rust n'a pas pu être posé : {e}.");
    // À côté de ce que garde Binome : /tmp interdit parfois d'exécuter.
    let ici = tempfile::tempdir_in(room.chat().dossier_rust()).map_err(rate)?;
    let (dossier, home) = (ici.path().join("programme"), ici.path().join("home"));
    std::fs::create_dir(&dossier).map_err(rate)?;
    std::fs::create_dir(&home).map_err(rate)?;
    crate::rust::poser_programme(&dossier, &octets).map_err(rate)?;
    let l = room
        .chat()
        .preparer_rust(&dossier, &home, vec!["./module".into()], false)
        .await?;
    let mut programme = Command::new(&l.commande.program);
    programme.args(&l.commande.args);
    let retirer = Some(l.retirer.clone());
    let texte = entree.to_string();
    let sortie = courir("Le script", programme, retirer, texte, str::to_string).await?;
    Ok(reponse::sortie_de_script(&sortie))
}

/// Exécute un programme jusqu'au bout, avec `entree` sur son entrée standard ;
/// rend ce qu'il écrit, sans secrets.
pub(super) async fn derouler(
    quoi: &str,
    l: &crate::chat::recettes::Lancement,
    entree: String,
) -> Result<String, String> {
    let mut programme = Command::new(&l.programme.program);
    programme
        .args(&l.programme.args)
        .envs(l.programme.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&l.dossier);
    let masquer = |t: &str| l.masque.mask(t);
    courir(quoi, programme, l.retirer.clone(), entree, masquer).await
}

/// Lance ce programme, lui donne son entrée et lit ce qu'il écrit.
async fn courir(
    quoi: &str,
    mut programme: Command,
    retirer: Option<AcpCommand>,
    entree: String,
    masquer: impl Fn(&str) -> String,
) -> Result<String, String> {
    let mut enfant = programme
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{quoi} n'a pas pu démarrer : {e}."))?;
    let _fin = Menage {
        pid: enfant.id(),
        retirer,
    };
    let mut stdin = enfant.stdin.take().expect("tube");
    let (stdout, stderr) = (
        enfant.stdout.take().expect("tube"),
        enfant.stderr.take().expect("tube"),
    );
    let donner = async move {
        // Un script qui ne lit pas son entrée la ferme : ce n'est pas une erreur.
        let _ = stdin.write_all(entree.as_bytes()).await;
    };
    let ((), sortie, erreurs, etat) =
        tokio::join!(donner, tout(stdout), tout(stderr), enfant.wait());
    let etat = etat.map_err(|e| format!("{quoi} ne répond plus : {e}."))?;
    if etat.success() {
        return Ok(masquer(&sortie));
    }
    let dit = [erreurs.trim(), sortie.trim()]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let code = etat
        .code()
        .map_or("un signal".into(), |c| format!("le code {c}"));
    let debut = dit.ceil_char_boundary(dit.len().saturating_sub(ERREURS));
    Err(format!(
        "{quoi} a fini avec {code}.\n{}",
        masquer(&dit[debut..])
    ))
}

/// Tout ce qu'écrit le script, jusqu'à la limite ; le reste est lu et oublié.
async fn tout(flux: impl AsyncRead + Unpin) -> String {
    let mut octets = Vec::new();
    let mut borne = flux.take(SORTIE_MAX);
    let _ = borne.read_to_end(&mut octets).await;
    let _ = tokio::io::copy(&mut borne.into_inner(), &mut tokio::io::sink()).await;
    String::from_utf8_lossy(&octets).into_owned()
}

/// Un script fini, ou abandonné : tout ce qu'il a lancé s'arrête et son
/// conteneur disparaît.
struct Menage {
    pid: Option<u32>,
    retirer: Option<AcpCommand>,
}

impl Drop for Menage {
    fn drop(&mut self) {
        crate::recettes::signaler(self.pid, rustix::process::Signal::KILL);
        let Some(c) = self.retirer.take() else {
            return;
        };
        if let Ok(moteur) = tokio::runtime::Handle::try_current() {
            moteur.spawn(async move { crate::recettes::retirer_conteneur(&c).await });
        }
    }
}

fn afficher(room: &Room, e: &Execution, n: &Noeud) -> Result<Value, String> {
    let de = acteur(&e.flux, &e.nom);
    let texte = n
        .params
        .get("texte")
        .map(gabarit::en_texte)
        .unwrap_or_default();
    let cible = n.texte("element");
    let marque = format!("{}:{}", e.flux, n.id);
    let id = if cible.is_empty() && !n.texte("modele").is_empty() {
        // Une carte neuve à chaque fois.
        None
    } else if cible.is_empty() {
        // La note que cette étape a déjà posée, si l'humain l'a gardée.
        room.read(|d| {
            ops::canvases(d)
                .iter()
                .flat_map(|(c, _, _)| ops::elements_of(d, c))
                .find(|id| ops::marque(d, id, MARQUE).as_ref() == Some(&marque))
        })
    } else {
        Some(element_or_error(room, cible)?.id)
    };
    let echec = |e: anyhow::Error| format!("Le canevas n'a pas pu changer : {e}");
    let titre = n.texte("titre").trim();
    let entier = match titre {
        "" => texte.clone(),
        t => format!("{t}\n\n{texte}"),
    };
    let modele = n.texte("modele");
    if id.is_none() && !modele.is_empty() {
        let etat = etat_a_ecrire(e, n, &texte)?;
        let titre = titre.lines().next().unwrap_or_default();
        let titre: String = titre.chars().take(TITRE).collect();
        let id = crate::modeles::poser_rempli(room, &de, modele, &titre, &etat)?;
        return Ok(json!({ "element": id }));
    }
    if let Some(id) = id {
        let avant = room
            .read(|d| ops::element_info(d, &id))
            .map_err(|e| e.to_string())?;
        if avant.kind == kind::CARTE {
            // Une carte reçoit des valeurs dans son état, pas un nouveau titre.
            let etat = etat_a_ecrire(e, n, &texte)?;
            room.edit(&de, "état de la carte", |d| {
                etat.iter()
                    .try_for_each(|(c, v)| cartes::ecrire_etat(d, &id, c, Some(v)))
            })
            .map_err(echec)?;
        } else {
            let nouveau = match (n.case("ajouter"), avant.text.trim_end()) {
                (true, deja) if !deja.is_empty() => format!("{deja}\n\n{texte}"),
                _ => entier,
            };
            room.edit(&de, "élément modifié", |d| {
                ops::set_element_text(d, &id, &nouveau)
            })
            .map_err(echec)?;
        }
        return Ok(json!({ "element": id }));
    }
    let (l, h) = if entier.chars().count() > 200 {
        GRANDE_NOTE
    } else {
        NOTE
    };
    let id = room
        .edit(&de, "note ajoutée", |d| {
            let (x, y) = place(d, ROOT_CANVAS, None, None, (l, h));
            let id = ops::create_element(d, ROOT_CANVAS, kind::NOTE, x, y, l, h, &entier)?;
            ops::marquer(d, &id, MARQUE, &marque)?;
            Ok(id)
        })
        .map_err(echec)?;
    Ok(json!({ "element": id }))
}

/// Ce qu'une carte reçoit dans son état. Celle qu'un flux remplit d'après un
/// modèle apprend aussi quelle exécution s'en occupe.
fn etat_a_ecrire(e: &Execution, n: &Noeud, texte: &str) -> Result<Map<String, Value>, String> {
    let Value::Object(mut etat) = reponse::sortie_de_script(texte) else {
        return Err("Pour une carte, le texte doit être un objet JSON : ses clés vont dans l'état de la carte.".into());
    };
    if !n.texte("modele").is_empty() {
        etat.insert(EXECUTION.into(), e.id.clone().into());
    }
    Ok(etat)
}

fn lire(room: &Room, n: &Noeud) -> Result<Value, String> {
    let (element, document, fichier) =
        (n.texte("element"), n.texte("document"), n.texte("fichier"));
    if !element.is_empty() {
        let info = element_or_error(room, element)?;
        let mut v = json!({ "element": info.id, "sorte": info.kind, "texte": info.text });
        if info.kind == kind::CARTE {
            let (etat, valeurs) = room.read(|d| {
                let etat = cartes::lire(d, element).map(|c| c.etat).unwrap_or_default();
                (etat, modeles::valeurs(d, element))
            });
            v["etat"] = etat.into();
            v["parametres"] = json!(valeurs);
        }
        return Ok(v);
    }
    if !document.is_empty() {
        return room
            .read(|d| ops::document(d, document))
            .map(|(titre, texte)| json!({ "titre": titre, "texte": texte }))
            .ok_or_else(|| format!("Document introuvable : « {document} »."));
    }
    let chemin = Chemin::lire(fichier)?;
    let reel = room.racines_recettes()?.lire_chemin(&chemin)?;
    match lire_contenu(&reel, FICHIER_MAX)? {
        Contenu::Texte(t) => Ok(t.into()),
        Contenu::Binaire(_) => Err(format!("« {fichier} » n'est pas un fichier texte.")),
        Contenu::Gros { .. } => Err(format!("« {fichier} » est trop gros : 1 Mio au plus.")),
    }
}

fn publier(room: &Room, e: &Execution, n: &Noeud) -> Result<Value, String> {
    let donnees = match n.params.get("donnees") {
        Some(Value::String(t)) => reponse::sortie_de_script(t),
        v => v.cloned().unwrap_or_default(),
    };
    let acteur = acteur(&e.flux, &e.nom);
    let auteur = Auteur::Flux {
        id: &acteur.id,
        nom: &acteur.name,
    };
    let portee = Some(n.texte("portee"));
    let (evenement, cartes) = room
        .publier(auteur, n.texte("sujet"), donnees, portee)
        .map_err(Refus::texte)?;
    Ok(json!({ "sujet": evenement.sujet, "donnees": evenement.donnees, "cartes": cartes }))
}

/// Pose la question à l'humain et attend sa réponse, vérifiée à l'arrivée.
async fn demander(
    room: &Arc<Room>,
    e: &Arc<Execution>,
    n: &Noeud,
) -> Result<Map<String, Value>, String> {
    let texte = n.params.get("texte").map(gabarit::en_texte);
    questionner(room, e, n, texte.unwrap_or_default()).await
}

/// Comme [`demander`], avec ce texte : une étape qui n'est pas une question
/// demande un accord avant d'agir.
pub(super) async fn questionner(
    room: &Arc<Room>,
    e: &Arc<Execution>,
    n: &Noeud,
    texte: String,
) -> Result<Map<String, Value>, String> {
    let saisie = n.sorte == Sorte::Saisie;
    let reponse = e.demander(Demande {
        etape: n.id.clone(),
        titre: n.nom.clone(),
        genre: if saisie { "saisie" } else { "validation" }.into(),
        texte,
        champs: if saisie {
            json!(n.champs())
        } else {
            Value::Null
        },
        apercu: n.texte("apercu").to_string(),
        debut: crate::chat::now_rfc3339(),
    });
    let mut question = Question {
        room: room.clone(),
        e: e.clone(),
        etape: n.id.clone(),
        carte: None,
    };
    if n.case("carte") {
        question.poser(&n.nom);
    }
    room.annoncer_flux(e);
    // Une place se libère pendant qu'on attend.
    room.flux.appeler_les_suivants();
    match reponse.await {
        Ok(Value::Object(v)) => Ok(v),
        _ => Err("La question a été retirée.".into()),
    }
}

/// Une question posée ; elle disparaît avec sa carte dès qu'on n'attend plus.
struct Question {
    room: Arc<Room>,
    e: Arc<Execution>,
    etape: String,
    carte: Option<String>,
}

impl Question {
    fn poser(&mut self, titre: &str) {
        let manifeste = cartes::Manifest {
            demande_flux: Some((self.e.id.clone(), self.etape.clone())),
            ..Default::default()
        };
        let de = acteur(&self.e.flux, &self.e.nom);
        let posee = self.room.edit(&de, "question d'un flux", |d| {
            let (x, y) = place(d, ROOT_CANVAS, None, None, QUESTION);
            let boite = (x, y, QUESTION.0, QUESTION.1);
            cartes::creer(
                d,
                ROOT_CANVAS,
                boite,
                titre,
                &Default::default(),
                &manifeste,
                None,
            )
        });
        match posee {
            Ok(id) => self.carte = Some(id),
            Err(e) => tracing::warn!("question du flux sans carte : {e}"),
        }
    }
}

impl Drop for Question {
    fn drop(&mut self) {
        self.e.demande_close(&self.etape);
        if let Some(id) = &self.carte {
            // L'humain l'a peut-être déjà retirée.
            let de = acteur(&self.e.flux, &self.e.nom);
            let _ = self
                .room
                .edit(&de, "question close", |d| ops::delete_element(d, id));
        }
    }
}

async fn sous_flux(room: &Arc<Room>, e: &Arc<Execution>, n: &Noeud) -> Result<Value, String> {
    let entree = match n.params.get("entree") {
        Some(Value::String(t)) if t.trim().is_empty() => Value::Null,
        Some(Value::String(t)) => reponse::sortie_de_script(t),
        v => v.cloned().unwrap_or_default(),
    };
    let enfant = room.lancer_flux(
        Quoi::Reference(n.texte("flux")),
        entree,
        Lancement {
            parent: Some(e.clone()),
            bloque: e.bloque.clone(),
            attendu: true,
            ..Lancement::de(Origine::de("flux", &e.nom))
        },
    )?;
    // Lâchée, elle arrête aussi le flux appelé.
    let _arret = ArretAvec(enfant.clone());
    enfant.attendre(None).await;
    let r = enfant.recit();
    let dit = gabarit::en_texte(&r.sortie);
    match r.etat {
        Etat::Reussie => Ok(enfant.sortie()),
        Etat::Refusee => Err(format!("Le flux « {} » a refusé : {dit}", r.nom)),
        _ => Err(match r.erreur {
            Some(t) => format!("Le flux « {} » a échoué : {t}", r.nom),
            None => format!("Le flux « {} » a été arrêté.", r.nom),
        }),
    }
}

/// Arrête une exécution que personne n'attend plus.
pub(crate) struct ArretAvec(pub(crate) Arc<Execution>);

impl Drop for ArretAvec {
    fn drop(&mut self) {
        self.0.arreter();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_has_a_time_limit_unless_someone_else_sets_the_pace() {
        let de = |sorte, params: Value| {
            let n = Noeud {
                id: "n".into(),
                sorte,
                nom: "N".into(),
                x: 0.0,
                y: 0.0,
                params: params.as_object().unwrap().clone(),
            };
            delai(&n, 10)
        };
        for sorte in [Sorte::Saisie, Sorte::Validation, Sorte::SousFlux] {
            assert_eq!(de(sorte, json!({})), None);
            assert_eq!(de(sorte, json!({ "delai": 5 })), Some(5));
        }
        assert_eq!(de(Sorte::Script, json!({})), Some(600));
        assert_eq!(de(Sorte::Script, json!({ "delai": 5 })), Some(5));
    }

    #[test]
    fn a_script_is_one_quoted_command() {
        assert_eq!(commande("shell", "a && b"), "a && b");
        assert_eq!(commande("", "a"), "a");
        assert_eq!(
            commande("python", "print('é')"),
            r"exec python3 -c 'print('\''é'\'')'"
        );
        assert_eq!(commande("javascript", "1"), "exec node -e '1'");
    }

    #[test]
    fn a_delay_is_said_in_words() {
        let dits = [1, 45, 60, 90, 600].map(duree);
        assert_eq!(
            dits,
            [
                "1 seconde",
                "45 secondes",
                "1 minute",
                "90 secondes",
                "10 minutes"
            ]
        );
    }

    #[tokio::test]
    async fn a_wrong_answer_is_asked_again_once() {
        let champs: Vec<Champ> =
            serde_json::from_value(json!([{ "nom": "ok", "type": "case" }])).unwrap();
        let rate = |_: String| async { Ok::<_, String>("toujours pas".into()) };
        assert_eq!(
            structurer(&[], "libre".into(), rate).await,
            Ok(json!("libre"))
        );
        let bon = r#"{"ok": true}"#.to_string();
        assert_eq!(
            structurer(&champs, bon.clone(), rate).await,
            Ok(json!({ "ok": true }))
        );
        let corrige = |t: String| async move {
            assert!(t.starts_with("Ta réponse ne se lit pas"), "{t}");
            Ok(bon)
        };
        assert_eq!(
            structurer(&champs, "oui".into(), corrige).await,
            Ok(json!({ "ok": true }))
        );
        assert_eq!(
            structurer(&champs, "oui".into(), rate).await,
            Err("La réponse n'a pas la forme demandée : Il n'y a pas d'objet JSON.".into())
        );
    }

    #[tokio::test]
    async fn a_long_output_is_cut_but_read_to_the_end() {
        let gros = vec![b'a'; SORTIE_MAX as usize + 10];
        assert_eq!(tout(&gros[..]).await.len() as u64, SORTIE_MAX);
        assert_eq!(tout(&b"court"[..]).await, "court");
    }
}
