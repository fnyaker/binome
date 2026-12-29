//! Les outils MCP des flux : lister, lire, lancer, suivre, arrêter, écrire, et
//! un outil `flux_<nom>` pour chaque flux marqué « outil ». Voir `docs/flux.md`.

use std::sync::Arc;
use std::time::Duration;

use binome_core::Actor;
use binome_flux::declencheurs::{self, Declencheur};
use binome_flux::doc::{self, Fiche};
use binome_flux::verifier;
use binome_flux::{Flux, gabarit, modele};
use binome_langue::{dire, texte, tr};
use serde_json::{Value, json};

use super::execution::{EtatEtape, Recit};
use super::{Etat, Execution, Lancement, Origine, Quoi, a_declencheur};
use crate::chat::Instance;
use crate::mcp::{opt_text_arg, text_arg};
use crate::room::Room;

/// Ce qu'un appel attend : au-delà, l'agent reprend la main et il est prévenu
/// à la fin. Le pont MCP, lui, renonce au bout de deux minutes.
const ATTENTE: Duration = Duration::from_secs(90);
const PREFIXE: &str = "flux_";
/// Longueur d'une valeur dans la réponse d'`etat_execution`.
const VALEUR: usize = 2000;
/// Le nom qui désigne un flux livré avec Binome.
const LIVRE: &str = "modele:";

/// Comment s'écrit un flux, dit à l'agent qui va en écrire un.
const FORMAT: &str = texte!(
    "Un flux : { nom, description, noeuds: [{ nom, sorte, params }], liens: [{ de, sortie, vers }] } ; les étapes se désignent par leur nom, les positions sont calculées si tu ne les donnes pas. Un gabarit {{ juge.sortie.verdict }} cite ce qu'a donné une étape d'avant (nom en minuscules sans accent, espaces en tirets), {{ entree.x }} l'entrée du flux, {{ precedent }} l'étape juste avant, {{ etape.erreur }} un échec. Sortes : depart (une seule ; champs = l'entrée, declencheurs) ; agent (agent = nom d'un agent du projet, neuf = true pour un agent jetable sans mémoire, copie = true pour qu'il travaille dans sa propre copie des fichiers, role = le nom d'un rôle à tenir, consigne, champs = réponse structurée) ; modele (serveur ou harness, modele, consigne, texte, champs) ; script (langage shell, python, javascript, rust : code = un main.rs compilé par Binome, fn main() { let e = binome::entree(); binome::rendre(…) }, sans réseau ni fichiers, crates = [noms] parmi celles que l'humain a permises, ou recette : code = des recettes du projet, une par ligne, « tester? » si elle peut manquer, ou image : fabrique les images des services Compose du projet, ou services : les lance et rend { recette, adresse, services }, code = le nom de leur recette ou vide ; code ; reçoit entree en JSON sur son entrée standard, sinon tout le contexte ; ce qu'il écrit en JSON est sa sortie) ; afficher (texte, titre, element, ajouter ; sans element, modele = un modèle de carte à poser, texte = son état en JSON) ; lire (element, document ou fichier) ; publier (sujet, donnees) ; saisie (texte, champs : l'humain remplit) ; validation (texte : l'humain accepte ou refuse ; apercu = la recette de l'application à regarder) ; condition (tests: [{ valeur, test, attendu }], sorties oui et non) ; reunir ; boucle (tours, liste ou tests d'arrêt ; sorties encore et fini ; la dernière étape du tour revient à la boucle) ; sous_flux (flux, entree) ; resultat (valeur, refus). Sorties des autres : sortie (par défaut) et erreur ; validation : accepte, refuse. Un champ : { nom, type (texte, texte_long, nombre, case, choix, liste, json), aide, facultatif, choix }. Déclencheurs : { genre: commande | outil | fin_de_tour (agent, renvois) | avant_push | version_montree | apres_commit | appel_exterieur (l'humain en crée l'adresse) | minuteur (minutes, ou heure « 07:30 » et jours 1 à 7) | evenement (sujet) | element (element) | fichier (motif) }. Des exemples : lire_flux avec modele:tester-puis-corriger ou un autre modèle de lister_flux."
);

pub(crate) fn tool_list() -> Vec<Value> {
    let nom = json!({ "type": "string", "description": tr!("Le nom ou l'id du flux.") });
    let execution = json!({ "type": "string", "description": tr!("Le numéro de l'exécution.") });
    let flux = json!({ "type": "object", "description": dire(FORMAT) });
    vec![
        json!({
            "name": "lister_flux",
            "description": tr!("Les flux de travail du projet (des étapes reliées : agents, modèles, scripts, canevas, questions à l'humain), ce qui les lance, leur dernière exécution, et les modèles livrés avec Binome."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "lire_flux",
            "description": tr!("La définition d'un flux en JSON, telle que modifier_flux la reprend, et ce que la vérification en dit. « modele:<nom> » lit un modèle de la bibliothèque (voir lister_flux)."),
            "inputSchema": { "type": "object", "properties": { "nom": nom }, "required": ["nom"] }
        }),
        json!({
            "name": "lancer_flux",
            "description": tr!("Lance un flux que les agents peuvent appeler (déclencheur « outil ») et rend son résultat. S'il dure plus de 90 secondes, tu reçois son numéro et tu seras prévenu de la fin."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nom": nom,
                    "entree": { "type": "object", "description": tr!("Les champs que demande le départ du flux (voir lister_flux).") }
                },
                "required": ["nom"]
            }
        }),
        json!({
            "name": "etat_execution",
            "description": tr!("Où en est une exécution de flux : l'état, la sortie ou l'erreur de chaque étape. Sans numéro : les dernières exécutions."),
            "inputSchema": { "type": "object", "properties": { "execution": execution } }
        }),
        json!({
            "name": "arreter_execution",
            "description": tr!("Arrête une exécution de flux que tu as lancée : ses scripts et ses agents s'arrêtent."),
            "inputSchema": { "type": "object", "properties": { "execution": execution }, "required": ["execution"] }
        }),
        json!({
            "name": "creer_flux",
            "description": tr!("Crée un flux de travail, visible dans la carte « Flux ». L'humain le valide avant sa première exécution. Fais-en un quand une suite d'étapes revient souvent."),
            "inputSchema": { "type": "object", "properties": { "flux": flux }, "required": ["flux"] }
        }),
        json!({
            "name": "modifier_flux",
            "description": tr!("Remplace la définition d'un flux (lis-la d'abord avec lire_flux) ; une étape garde sa place si elle garde son nom. L'humain le valide à nouveau."),
            "inputSchema": { "type": "object", "properties": { "nom": nom, "flux": flux }, "required": ["nom", "flux"] }
        }),
    ]
}

fn pour_les_agents(f: &Fiche) -> bool {
    a_declencheur(f, |d| matches!(d, Declencheur::Outil {}))
}

/// Un outil par flux que les agents peuvent appeler.
pub(crate) fn outils_du_projet(room: &Room) -> Vec<Value> {
    let fiches = room.fiches_flux().into_iter();
    fiches
        .filter(|f| pour_les_agents(f) && !f.a_valider)
        .map(|f| {
            let quoi = match f.flux.description.trim() {
                "" => tr!("Lance le flux « {} ».", f.flux.nom),
                d => tr!("Flux « {} » : {d}", f.flux.nom),
            };
            json!({
                "name": format!("{PREFIXE}{}", f.flux.slug()),
                "description": quoi,
                "inputSchema": modele::schema(&f.flux.entree())
            })
        })
        .collect()
}

/// Exécute l'outil `name` ; `None` si ce n'est pas un outil des flux.
pub(crate) async fn call(
    room: &Room,
    qui: &Instance,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    let actor = match room.chat().caller(qui) {
        Ok((_, actor)) => actor,
        Err(e) => return Some(Err(e)),
    };
    Some(match name {
        "lister_flux" => Ok(lister(room)),
        "lire_flux" => text_arg(args, "nom").and_then(|n| lire(room, n)),
        "etat_execution" => opt_text_arg(args, "execution").and_then(|e| etat(room, e)),
        "arreter_execution" => text_arg(args, "execution").and_then(|e| arreter(room, &actor, e)),
        "creer_flux" => ecrire(room, &actor, None, args),
        "modifier_flux" => text_arg(args, "nom")
            .and_then(|n| room.fiche_flux(n))
            .and_then(|f| ecrire(room, &actor, Some(f), args)),
        "lancer_flux" => match text_arg(args, "nom").and_then(|n| room.fiche_flux(n)) {
            Ok(f) => {
                let entree = args.get("entree").cloned().unwrap_or_default();
                lancer(room, qui, &actor, f, entree, ATTENTE).await
            }
            Err(e) => Err(e),
        },
        _ => {
            let slug = name.strip_prefix(PREFIXE)?;
            let f = room
                .fiches_flux()
                .into_iter()
                .find(|f| f.flux.slug() == slug)?;
            lancer(room, qui, &actor, f, args.clone(), ATTENTE).await
        }
    })
}

/// Ce qui lance un flux, en mots.
fn en_mots(d: &Declencheur) -> String {
    match d {
        Declencheur::Commande {} => tr!("commande /nom dans le fil").into(),
        Declencheur::Outil {} => tr!("appel d'un agent").into(),
        Declencheur::FinDeTour { agent, .. } if agent.is_empty() => {
            tr!("fin du tour de chaque agent").into()
        }
        Declencheur::FinDeTour { agent, .. } => tr!("fin du tour de {agent}"),
        Declencheur::AvantPush {} => tr!("avant l'envoi de code").into(),
        Declencheur::VersionMontree {} => tr!("version montrée à l'humain").into(),
        Declencheur::ApresCommit {} => tr!("après un commit").into(),
        Declencheur::AppelExterieur {} => tr!("appel depuis l'extérieur").into(),
        Declencheur::Minuteur {
            minutes: Some(m), ..
        } => tr!("toutes les {m} minutes"),
        Declencheur::Minuteur { heure, .. } => {
            tr!("à {}||heure", heure.as_deref().unwrap_or("?"))
        }
        Declencheur::Evenement { sujet } => tr!("événement « {sujet} »"),
        Declencheur::Element { element } => tr!("changement de l'élément {element}"),
        Declencheur::Fichier { motif } => tr!("fichier changé : {motif}"),
    }
}

fn lister(room: &Room) -> String {
    let mut out = Vec::new();
    for f in room.fiches_flux() {
        let declencheurs: Vec<String> =
            declencheurs::du_flux(&f.flux).iter().map(en_mots).collect();
        let mut ligne = match f.flux.description.as_str() {
            "" => format!("- {}", f.flux.nom),
            dit => tr!("- {} : {dit}", f.flux.nom),
        };
        if !declencheurs.is_empty() {
            ligne.push_str(&tr!(" Se lance par : {}.", declencheurs.join(", ")));
        }
        let entree = f.flux.entree();
        if !entree.is_empty() {
            ligne.push_str(&tr!(" Entrée : {}.", modele::schema(&entree)));
        }
        if f.a_valider {
            ligne.push_str(tr!(" L'humain doit encore le valider."));
        }
        if !f.actif {
            ligne.push_str(tr!(" Hors service : il ne part plus tout seul."));
        }
        if let Some(r) = room.recits_flux(Some(&f.id), 1).first() {
            ligne.push_str(&tr!(" Dernière exécution : {} ({}).", r.id, dit(r.etat)));
        }
        out.push(ligne);
    }
    if out.is_empty() {
        out.push(tr!("Le projet n'a pas encore de flux.").into());
    }
    let modeles: Vec<String> = room
        .modeles_de_flux()
        .iter()
        .map(|m| {
            // Un modèle gardé a pu ne pas être décrit.
            let dit = [&m.flux.description, &m.flux.nom];
            let dit = dit.into_iter().find(|t| !t.is_empty());
            format!("{LIVRE}{} ({})", m.id, dit.map_or("", |t| t))
        })
        .collect();
    out.push(tr!(
        "\nModèles à lire avec lire_flux : {}",
        modeles.join(" ; ")
    ));
    out.join("\n")
}

fn lire(room: &Room, nom: &str) -> Result<String, String> {
    if let Some(id) = nom.trim().strip_prefix(LIVRE) {
        // Celui du projet passe avant le commun, puis le livré.
        let trouve = room.modeles_de_flux().into_iter().find(|m| m.id == id);
        let m = trouve.ok_or_else(|| tr!("Pas de modèle « {id} » : voir lister_flux."))?;
        return Ok(joli(&m.flux));
    }
    let f = room.fiche_flux(nom)?;
    Ok(format!("{}{}", joli(&f.flux), avis(room, &f.flux)))
}

fn joli(f: &Flux) -> String {
    serde_json::to_string_pretty(&f.json()).unwrap_or_default()
}

/// Ce que la vérification dit du flux, à la suite d'une réponse.
fn avis(room: &Room, f: &Flux) -> String {
    let problemes = verifier::verifier(f, &room.projet_flux());
    let lignes: Vec<String> = problemes
        .iter()
        .map(|p| {
            let etape = p.noeud.as_ref().and_then(|id| f.noeud(id));
            let ou = etape.map_or(String::new(), |n| tr!("« {} » : ", n.nom));
            let sorte = if p.grave {
                tr!("À corriger")
            } else {
                tr!("À regarder")
            };
            tr!("- {sorte} : {ou}{}", p.texte)
        })
        .collect();
    match lignes.is_empty() {
        true => String::new(),
        false => tr!("\n\nVérification :\n{}", lignes.join("\n")),
    }
}

fn ecrire(
    room: &Room,
    actor: &Actor,
    ancien: Option<Fiche>,
    args: &Value,
) -> Result<String, String> {
    let donne = match args.get("flux") {
        // Certains modèles envoient l'objet sous forme de texte.
        Some(Value::String(t)) => {
            serde_json::from_str(t).map_err(|e| tr!("Le flux n'est pas du JSON : {e}."))?
        }
        Some(v) => v.clone(),
        None => return Err(tr!("Argument « flux » manquant : sa définition.").into()),
    };
    let flux = Flux::lire(&donne)?;
    let homonyme = room
        .fiches_flux()
        .into_iter()
        .any(|f| f.flux.slug() == flux.slug() && ancien.as_ref().is_none_or(|a| a.id != f.id));
    if homonyme {
        return Err(tr!(
            "Un flux s'appelle déjà « {} » : change le nom, ou modifie celui-là avec modifier_flux.",
            flux.nom
        ));
    }
    let bloquants = verifier::bloquants(&flux, &room.projet_flux());
    if !bloquants.is_empty() {
        return Err(tr!(
            "Le flux n'est pas enregistré, il a des erreurs :\n- {}",
            bloquants.join("\n- ")
        ));
    }
    let a_valider = room.chat().flux_a_valider(&actor.id, &flux.nom);
    let nouveau = ancien.is_none();
    let resume = if nouveau {
        tr!("flux créé")
    } else {
        tr!("flux modifié")
    };
    let auteur = Some((actor.id.as_str(), actor.name.as_str()));
    room.edit(actor, resume, |d| {
        let id = match ancien {
            Some(f) => {
                doc::remplacer(d, &f.id, &flux)?;
                f.id
            }
            None => doc::creer(d, &flux)?,
        };
        doc::signer(d, &id, auteur, a_valider)
    })
    .map_err(|e| tr!("Écriture impossible : {e}"))?;
    let fait = if nouveau {
        tr!("créé")
    } else {
        tr!("modifié")
    };
    let suite = if a_valider {
        tr!(" L'humain doit le valider dans la carte « Flux » avant qu'il s'exécute : dis-le-lui.")
    } else {
        ""
    };
    Ok(tr!(
        "Flux « {} » {fait}.{suite}{}",
        flux.nom,
        avis(room, &flux)
    ))
}

fn dit(e: Etat) -> &'static str {
    match e {
        Etat::Attente => tr!("attend sa place"),
        Etat::EnCours => tr!("en cours"),
        Etat::Reussie => tr!("réussie"),
        Etat::Refusee => tr!("refusée"),
        Etat::Echouee => tr!("échouée"),
        Etat::Arretee => tr!("arrêtée"),
        Etat::Interrompue => tr!("interrompue par l'arrêt de Binome"),
    }
}

fn court(v: &Value) -> String {
    let texte = gabarit::en_texte(v);
    match texte.char_indices().nth(VALEUR) {
        Some((i, _)) => tr!("{}… (coupé)", &texte[..i]),
        None => texte,
    }
}

fn raconter(r: &Recit) -> String {
    let mut out = tr!("Flux « {} », exécution {} : {}.", r.nom, r.id, dit(r.etat));
    let flux = Flux::lire(&r.definition).unwrap_or_default();
    for n in &flux.noeuds {
        let Some(e) = r.etapes.get(&n.id) else {
            continue;
        };
        let etat = match e.etat {
            EtatEtape::EnCours => tr!("en cours"),
            EtatEtape::Humain => tr!("attend l'humain"),
            EtatEtape::Pause => tr!("prête, attend l'humain"),
            EtatEtape::Finie => tr!("finie"),
            EtatEtape::Echouee => tr!("échouée"),
            EtatEtape::Arretee => tr!("arrêtée"),
        };
        let etat = match e.fois {
            0 | 1 => etat.to_string(),
            fois => tr!("{etat} ({fois} fois)"),
        };
        let valeur = e.passages.last().map_or_else(String::new, |p| {
            p.erreur.clone().unwrap_or_else(|| court(&p.sortie))
        });
        out.push_str(&match valeur.is_empty() {
            true => tr!("\n- {} : {etat}", n.nom),
            false => tr!("\n- {} : {etat} : {valeur}", n.nom),
        });
    }
    if let Some(e) = &r.erreur {
        out.push_str(&tr!("\nErreur : {e}"));
    } else if r.etat.finie() {
        out.push_str(&tr!("\nRésultat : {}", court(&r.sortie)));
    }
    out
}

fn etat(room: &Room, id: Option<&str>) -> Result<String, String> {
    match id.map(str::trim).filter(|i| !i.is_empty()) {
        Some(id) => Ok(raconter(&room.recit_flux(id)?)),
        None => {
            let lignes: Vec<String> = room
                .recits_flux(None, 20)
                .iter()
                .map(|r| tr!("- {} : « {} », {} ({})", r.id, r.nom, dit(r.etat), r.debut))
                .collect();
            Ok(match lignes.is_empty() {
                true => tr!("Aucun flux ne s'est encore exécuté.").into(),
                false => lignes.join("\n"),
            })
        }
    }
}

fn arreter(room: &Room, actor: &Actor, id: &str) -> Result<String, String> {
    let e = room
        .execution_flux(id.trim())
        .ok_or(tr!("Cette exécution ne tourne pas : voir etat_execution."))?;
    if e.origine.genre != "agent" || e.origine.nom != actor.name {
        return Err(tr!("Seul l'humain arrête une exécution que tu n'as pas lancée.").into());
    }
    e.arreter();
    Ok(tr!("Exécution {} arrêtée.", e.id))
}

/// Le résultat, tel que l'agent le reçoit.
fn resultat(e: &Execution) -> Result<String, String> {
    let r = e.recit();
    let sortie = gabarit::en_texte(&e.sortie());
    match r.etat {
        Etat::Reussie if sortie.is_empty() => Ok(tr!("Le flux « {} » a fini.", r.nom)),
        Etat::Reussie => Ok(sortie),
        Etat::Refusee => Err(tr!("Le flux « {} » a refusé : {sortie}", r.nom)),
        Etat::Echouee => Err(tr!(
            "Le flux « {} » a échoué. {} Détail : etat_execution {}.",
            r.nom,
            r.erreur.unwrap_or_default(),
            r.id
        )),
        _ => Err(tr!("Le flux « {} » a été arrêté.", r.nom)),
    }
}

/// Lance le flux pour l'agent et attend sa fin, `patience` au plus.
async fn lancer(
    room: &Room,
    qui: &Instance,
    actor: &Actor,
    f: Fiche,
    entree: Value,
    patience: Duration,
) -> Result<String, String> {
    if !pour_les_agents(&f) {
        return Err(tr!(
            "Le flux « {} » n'est pas ouvert aux agents : il lui faut le déclencheur « outil » (modifier_flux), et d'être en service.",
            f.flux.nom
        ));
    }
    // Un agent qui travaille pour un flux en appelle un autre : c'est un
    // niveau de plus.
    let parent = room
        .chat()
        .sert(qui)
        .and_then(|id| room.execution_flux(&id));
    let l = Lancement {
        parent,
        bloque: Some(actor.id.clone()),
        attendu: true,
        ..Lancement::de(Origine::de("agent", &actor.name))
    };
    let e = room.lancer_flux(Quoi::Fiche(Box::new(f)), entree, l)?;
    if e.attendre(Some(patience)).await {
        return resultat(&e);
    }
    prevenir(room, qui, Arc::clone(&e));
    Ok(tr!(
        "Le flux « {} » tourne encore. Son numéro : {}. Tu seras prévenu de la fin ; etat_execution dit où il en est.",
        e.nom,
        e.id
    ))
}

/// Dit la fin à l'agent qui a repris la main.
fn prevenir(room: &Room, qui: &Instance, e: Arc<Execution>) {
    let (me, agent) = (room.me.clone(), qui.clone());
    tokio::spawn(async move {
        e.attendre(None).await;
        // Un arrêt voulu ne réveille personne.
        if let Some(room) = me.upgrade().filter(|_| e.etat() != Etat::Arretee) {
            let texte = match resultat(&e) {
                Ok(t) => tr!("Le flux que tu as lancé (exécution {}) a fini :\n{t}", e.id),
                Err(t) => tr!("Le flux que tu as lancé (exécution {}) : {t}", e.id),
            };
            let de = crate::chat::flux::acteur(&e.flux, &e.nom);
            room.chat().deliver_relais(&de, &texte, &[agent]);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::inst;
    use binome_core::ActorKind;

    #[test]
    fn what_starts_a_flow_is_said_in_words() {
        let dit = |v: Value| en_mots(&serde_json::from_value(v).unwrap());
        assert_eq!(
            dit(json!({ "genre": "fin_de_tour" })),
            "fin du tour de chaque agent"
        );
        assert_eq!(
            dit(json!({ "genre": "fin_de_tour", "agent": "Léa" })),
            "fin du tour de Léa"
        );
        assert_eq!(
            dit(json!({ "genre": "minuteur", "minutes": 5 })),
            "toutes les 5 minutes"
        );
        assert_eq!(
            dit(json!({ "genre": "minuteur", "heure": "08:00" })),
            "à 08:00"
        );
    }

    #[tokio::test]
    async fn an_agent_hears_later_of_a_flow_that_lasts() {
        let (_dossier, room) = super::super::salle_d_essai();
        let agent = binome_store::ProjectAgent {
            id: "a1".into(),
            name: "Assistant".into(),
            harness: "absent".into(),
            model: None,
            effort: None,
            machine: None,
            role: None,
            max_instances: None,
            efforts: None,
            options: Default::default(),
            spawned_by: None,
            based_on: None,
            folders: None,
            mcp: None,
            overrides: Default::default(),
        };
        let store = room.chat().store();
        store
            .update_project(&room.id, |p| p.agents = vec![agent])
            .unwrap();
        let flux = Flux::lire(&json!({ "nom": "Long", "noeuds": [
            { "nom": "Départ", "sorte": "depart",
              "params": { "declencheurs": [{ "genre": "outil" }] } },
            { "nom": "Avis", "sorte": "validation", "params": { "texte": "Bon ?" } }],
            "liens": [{ "de": "Départ", "vers": "Avis" }] }))
        .unwrap();
        room.edit(&Actor::system(), "flux", |d| doc::creer(d, &flux))
            .unwrap();
        let actor = Actor {
            id: "a1".into(),
            name: "Assistant".into(),
            kind: ActorKind::Agent,
        };
        let lancer = || async {
            let f = room.fiche_flux("Long").unwrap();
            let qui = inst("a1");
            let dit = lancer(
                &room,
                &qui,
                &actor,
                f,
                Value::Null,
                Duration::from_millis(50),
            )
            .await;
            let dit = dit.unwrap();
            assert!(dit.contains("tourne encore"), "{dit}");
            let e = room.flux.vivantes()[0].clone();
            assert!(dit.contains(&e.id), "{dit}");
            e
        };
        let fil = || json!(room.chat().history()).to_string();
        let calme = || tokio::time::sleep(Duration::from_millis(200));
        let fin = Some(Duration::from_secs(10));
        // Arrêté par l'humain : personne n'est réveillé.
        let e = lancer().await;
        e.arreter();
        assert!(e.attendre(fin).await);
        calme().await;
        assert!(!fil().contains("que tu as lancé"));
        let e = lancer().await;
        let etape = e.recit().demandes[0].etape.clone();
        room.repondre_flux(&e.id, &etape, json!({ "accepte": true }))
            .unwrap();
        assert!(e.attendre(fin).await);
        calme().await;
        let attendu = format!("Le flux que tu as lancé (exécution {}) a fini", e.id);
        assert!(fil().contains(&attendu), "{}", fil());
    }
}
