//! Les outils des agents (docs/methodes.md § 4) : trouver une méthode, la lire,
//! l'écrire, la retirer.

use std::sync::Arc;

use binome_core::Actor;
use binome_core::protocol::ApprovalKind;
use binome_langue::tr;
use binome_store::heritage::ProjectOptions;
use serde_json::{Value, json};

use super::fiche::{Fiche, Rigueur};
use super::source::{Erreur, Genre, Lue, Source};
use super::{Entree, annoncer, courte, entrees, lue_par, montrer, source, sources};
use crate::chat::Instance;
use crate::connaissances::verrou;
use crate::mcp::{opt_text_arg, text_arg};
use crate::room::Room;

/// Les réponses de `chercher_methode` à une question.
const TROUVEES: usize = 10;

pub(crate) fn tool_list() -> Vec<Value> {
    let nom =
        json!({ "type": "string", "description": tr!("Le nom de la méthode (corriger-un-bug).") });
    let pour = json!({ "type": "string", "enum": ["projet", "tous"], "default": "projet", "description": tr!("Pour ce projet, ou pour tous les projets de l'humain.") });
    let textes =
        |quoi: &str| json!({ "type": "array", "items": { "type": "string" }, "description": quoi });
    vec![
        json!({
            "name": "chercher_methode",
            "description": tr!("Trouve les méthodes (manières de faire à suivre ici) qui conviennent à une tâche. Sans question : toutes."),
            "inputSchema": {
                "type": "object",
                "properties": { "question": { "type": "string", "description": tr!("Ce que tu as à faire, avec les mots de la demande.") } }
            }
        }),
        json!({
            "name": "lire_methode",
            "description": tr!("Lit une méthode, à suivre pour la tâche en cours. Avec fichier, lit un des fichiers qui l'accompagnent."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nom": nom,
                    "fichier": { "type": "string", "description": tr!("Un de ses fichiers (references/exemples.md).") }
                },
                "required": ["nom"]
            }
        }),
        json!({
            "name": "ecrire_methode",
            "description": tr!("Crée une méthode, ou change celle de ce nom : ce que tu ne donnes pas reste. Pour une manière de faire qui resservira, courte et générale ; une décision va dans la mémoire (retenir). Si une méthode utile n'avait pas été citée avec la demande, complète ses mots avec ajouter_mots. N'y mets jamais de secret."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nom": { "type": "string", "description": tr!("Minuscules sans accent, chiffres et tirets : presenter-un-cours.") },
                    "description": { "type": "string", "description": tr!("À quoi elle sert et quand s'en servir, en une phrase.") },
                    "texte": { "type": "string", "description": tr!("Comment s'y prendre, en Markdown : des étapes, ce qu'il faut éviter. Une page au plus.") },
                    "mots": textes(tr!("Les mots et bouts de phrases qu'on emploie en demandant cela, les plus parlants d'abord. Remplace la liste.")),
                    "ajouter_mots": textes(tr!("Des mots à ajouter à la liste.")),
                    "outils": textes(tr!("Les outils de Binome qui la déclenchent (creer_carte) : elle arrive avec leur réponse. Le plus souvent, aucun.")),
                    "rigueur": { "type": "string", "enum": ["rappeler", "proposer"], "description": tr!("Avec un outil : rappeler donne son texte (défaut), proposer son nom seulement.") },
                    "pour": pour
                },
                "required": ["nom"]
            }
        }),
        json!({
            "name": "retirer_methode",
            "description": tr!("Retire une méthode qui ne sert plus, ou qui se trompe. L'humain peut la remettre."),
            "inputSchema": {
                "type": "object",
                "properties": { "nom": nom, "pour": pour },
                "required": ["nom"]
            }
        }),
    ]
}

/// Répond à l'outil `nom` s'il est d'ici.
pub(crate) async fn call(
    room: &Room,
    qui: &Instance,
    nom: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    let room: Arc<Room> = room.me.upgrade()?;
    let lire: fn(&Room, &Instance, &Value) -> Result<String, String> = match nom {
        "chercher_methode" => chercher,
        "lire_methode" => lire,
        "ecrire_methode" | "retirer_methode" => {
            let ecrit = nom == "ecrire_methode";
            return Some(changer(&room, qui, args, ecrit).await);
        }
        _ => return None,
    };
    let (qui, args) = (qui.clone(), args.clone());
    Some(ailleurs(move || lire(&room, &qui, &args)).await)
}

/// Lit ou écrit le disque, hors de l'exécuteur.
async fn ailleurs<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let fait = tokio::task::spawn_blocking(f).await;
    fait.unwrap_or_else(|e| Err(e.to_string()))
}

fn chercher(room: &Room, qui: &Instance, args: &Value) -> Result<String, String> {
    room.chat().caller(qui)?;
    let question = opt_text_arg(args, "question")?.unwrap_or_default().trim();
    let entrees = entrees(room);
    let fiches: Vec<&Fiche> = entrees.iter().filter_map(Entree::fiche).collect();
    let mut trouvees = if question.is_empty() {
        fiches.clone()
    } else {
        let ordre = room.methodes.classer(room, question, &fiches);
        ordre.into_iter().map(|i| fiches[i]).collect()
    };
    if !question.is_empty() {
        trouvees.truncate(TROUVEES);
    }
    if trouvees.is_empty() {
        return Ok(match fiches.len() {
            0 => tr!("Il n'y a pas encore de méthode ici.").into(),
            n => {
                tr!("Aucune des {n} méthodes ne s'en approche. Sans question, je les donne toutes.")
            }
        });
    }
    let mut seances = verrou(&room.methodes.seances);
    let presentees = &mut seances.entry(qui.cle()).or_default().presentees;
    let mut out = String::from(if question.is_empty() {
        tr!("Les méthodes :")
    } else {
        tr!("Les plus proches d'abord :")
    });
    for f in trouvees {
        out += &format!("\n- {} : {}", f.nom, courte(&f.description));
        presentees.insert(f.nom.clone());
    }
    drop(seances);
    out += tr!("\nLis avec lire_methode celle qui s'applique.");
    Ok(room.chat().masque().mask(&out))
}

/// Pourquoi l'agent ne peut pas lire cette méthode.
fn illisible(entrees: &[Entree], nom: &str) -> String {
    let ici = || entrees.iter().filter(|e| e.lue.nom == nom);
    if ici().any(|e| e.coupee) {
        tr!("L'humain a coupé la méthode « {nom} » pour ce projet.")
    } else if ici().any(Entree::a_relire) {
        tr!(
            "La méthode « {nom} » a été écrite hors de Binome : elle attend que l'humain la relise dans la carte Méthodes."
        )
    } else if let Some(raison) = ici().find_map(|e| e.lue.fiche.as_ref().err()) {
        tr!("La méthode « {nom} » ne se lit pas : {raison}")
    } else {
        tr!("Méthode introuvable : « {nom} ». Cherche avec chercher_methode.")
    }
}

fn lire(room: &Room, qui: &Instance, args: &Value) -> Result<String, String> {
    room.chat().caller(qui)?;
    let nom = text_arg(args, "nom")?.trim();
    let entrees = entrees(room);
    let trouvee = entrees
        .iter()
        .filter(|e| e.lue.nom == nom)
        .find_map(|e| Some((e, e.fiche()?)));
    let (e, f) = trouvee.ok_or_else(|| illisible(&entrees, nom))?;
    if let Some(chemin) = opt_text_arg(args, "fichier")? {
        let texte = source(room, e.genre)?.fichier(nom, chemin.trim());
        return Ok(room.chat().masque().mask(&texte.map_err(Erreur::texte)?));
    }
    lue_par(room, qui, &e.lue);
    Ok(montrer(room, e, f))
}

fn textes(args: &Value, cle: &str) -> Result<Option<Vec<String>>, String> {
    let refus = || tr!("Argument « {cle} » invalide (liste de textes attendue).");
    match args.get(cle) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(l)) => {
            let l: Option<Vec<String>> = l.iter().map(|t| Some(t.as_str()?.into())).collect();
            l.map(Some).ok_or_else(refus)
        }
        Some(_) => Err(refus()),
    }
}

/// La méthode que l'agent veut écrire, et l'empreinte de celle qu'elle
/// remplace dans cette source. Une méthode d'une autre source sert de départ.
fn preparer(room: &Room, s: &Source, args: &Value) -> Result<(Fiche, Option<Lue>), String> {
    let nom = text_arg(args, "nom")?.trim();
    let ici = s.lire(nom);
    let a_relire = |l: &Lue| !l.connue;
    if ici.as_ref().is_some_and(a_relire) {
        return Err(tr!(
            "La méthode « {nom} » a été écrite hors de Binome : l'humain doit d'abord la relire dans la carte Méthodes."
        ));
    }
    let depart = ici.clone().or_else(|| {
        let mut autres = sources(room).into_iter();
        autres.find_map(|s| s.lire(nom).filter(|l| l.connue && l.fiche.is_ok()))
    });
    let mut f = match depart {
        Some(l) => l.fiche?,
        None => Fiche::nouvelle(nom),
    };
    if let Some(d) = opt_text_arg(args, "description")? {
        f.description = d.into();
    }
    if let Some(t) = opt_text_arg(args, "texte")? {
        f.texte = t.into();
    }
    if let Some(m) = textes(args, "mots")? {
        f.mots = m;
    }
    f.mots
        .extend(textes(args, "ajouter_mots")?.unwrap_or_default());
    if let Some(o) = textes(args, "outils")? {
        f.outils = o;
    }
    match opt_text_arg(args, "rigueur")? {
        None => {}
        Some("rappeler") => f.rigueur = Rigueur::Rappeler,
        Some("proposer") => f.rigueur = Rigueur::Proposer,
        Some(r) => {
            return Err(tr!("Rigueur inconnue : « {r} » (rappeler ou proposer)."));
        }
    }
    let masque = room.chat().masque();
    f.description = masque.mask(&f.description);
    f.texte = masque.mask(&f.texte);
    f.mots = f.mots.iter().map(|m| masque.mask(m)).collect();
    f.nettoyer()?;
    Ok((f, ici))
}

/// L'agent écrit-il là, et sous quelle approbation ?
fn permis(room: &Room, qui: &Instance, genre: Genre) -> Result<(Actor, ApprovalKind), String> {
    let (_, acteur) = room.chat().caller(qui)?;
    let e = room.chat().effective_agent(qui);
    let (reglage, kind) = match genre {
        Genre::Projet => (e.map(|e| e.project_methods), ApprovalKind::ProjectMethod),
        _ => (e.map(|e| e.shared_methods), ApprovalKind::SharedMethod),
    };
    if reglage.is_none_or(|r| r == ProjectOptions::Refuser) {
        return Err(tr!(
            "L'humain garde ces méthodes pour lui (réglage) : propose-lui le texte dans le fil."
        )
        .into());
    }
    Ok((acteur, kind))
}

async fn changer(
    room: &Arc<Room>,
    qui: &Instance,
    args: &Value,
    ecrit: bool,
) -> Result<String, String> {
    let (genre, ou) = match opt_text_arg(args, "pour")? {
        None | Some("projet") => (Genre::Projet, tr!("ce projet")),
        Some("tous") => (Genre::Commun, tr!("tous les projets")),
        Some(p) => return Err(tr!("« pour » vaut projet ou tous, pas « {p} ».")),
    };
    let (acteur, kind) = permis(room, qui, genre)?;
    let (salle, demande) = (Arc::clone(room), args.clone());
    let (s, fiche, avant) = ailleurs(move || {
        let s = source(&salle, genre)?;
        let (f, avant) = if ecrit {
            let (f, avant) = preparer(&salle, &s, &demande)?;
            (Some(f), avant)
        } else {
            let nom = text_arg(&demande, "nom")?.trim();
            let l = s.lire(nom);
            (None, Some(l.ok_or_else(|| pas_la(nom, genre))?))
        };
        Ok((s, f, avant))
    })
    .await?;
    let nom = match (&fiche, &avant) {
        (Some(f), _) => f.nom.clone(),
        (None, l) => l.as_ref().map(|l| l.nom.clone()).unwrap_or_default(),
    };
    let geste = match (&fiche, &avant) {
        (Some(_), None) => tr!("Créer"),
        (Some(_), Some(_)) => tr!("Changer"),
        _ => tr!("Retirer"),
    };
    let detail = match (&fiche, &avant) {
        (Some(f), _) => f.brut(),
        (_, l) => l.as_ref().map(|l| l.brut.clone()).unwrap_or_default(),
    };
    let titre = tr!("{geste} la méthode « {nom} », pour {ou}");
    room.chat()
        .approve_detail(qui, kind, &titre, &detail)
        .await?;
    let (salle, lisible) = (Arc::clone(room), nom.clone());
    ailleurs(move || {
        let attendue = avant.as_ref().map(|l| l.empreinte.as_str());
        let fait = match &fiche {
            Some(f) => s.ecrire(f, attendue, &acteur.name),
            // L'humain a accepté de retirer celle qu'il a lue.
            None if s.lire(&nom).map(|l| l.empreinte).as_deref() != attendue => Err(
                Erreur::Conflit(tr!("« {nom} » a changé entre-temps : relis-la.")),
            ),
            None => s.retirer(&nom).map(drop),
        };
        fait.map_err(Erreur::texte)?;
        annoncer(&salle);
        Ok(())
    })
    .await?;
    Ok(if ecrit {
        tr!("La méthode « {lisible} » est enregistrée pour {ou}.")
    } else {
        tr!("La méthode « {lisible} » est retirée. L'humain peut la remettre.")
    })
}

fn pas_la(nom: &str, genre: Genre) -> String {
    let ou = match genre {
        Genre::Projet => tr!("de ce projet"),
        _ => tr!("de tous les projets"),
    };
    tr!(
        "« {nom} » n'est pas une méthode {ou}. Une méthode qui vient d'ailleurs se coupe dans la carte Méthodes, par l'humain."
    )
}
