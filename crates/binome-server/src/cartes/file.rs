//! La file de tâches (voir `docs/file-de-taches.md`) : une colonne de kanban
//! donne ses tâches aux agents libres, selon leur rôle. Tout est relu dans le
//! document à chaque passage : rien à retrouver après un redémarrage.

use binome_core::modeles::{self, Demande, Prise, Statut};
use binome_core::{Actor, ActorKind, cartes, ops};
use binome_langue::tr;
use serde_json::{Map, Value, json};

use super::acteur;
use crate::chat::Poste;
use crate::mcp::text_arg;
use crate::room::Room;

/// Au plus autant de tâches données par une carte sans que l'humain y touche :
/// des agents qui se remplissent la file l'un l'autre finissent par s'arrêter.
pub(crate) const MAX_SANS_HUMAIN: u32 = 100;
/// Longueur maximale d'un résultat gardé sur la carte.
const MAX_RESULTAT: usize = 2000;

pub(crate) fn tool_list() -> Vec<Value> {
    vec![json!({
        "name": "finir_tache",
        "description": tr!("Rends la tâche que la file de tâches t'a donnée : elle avance sur la carte, et tu pourras en recevoir une autre. Appelle-le quand elle est vraiment finie, ou avec bloquee si tu ne peux pas la faire."),
        "inputSchema": {
            "type": "object",
            "properties": {
                "resultat": { "type": "string", "description": tr!("Ce que tu as fait, ou ce qui te bloque, en quelques phrases : l'humain et l'agent suivant le lisent.") },
                "bloquee": { "type": "boolean", "description": tr!("Vrai : tu ne peux pas la finir ; elle attend l'humain.") }
            },
            "required": ["resultat"]
        }
    })]
}

pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    (name == "finir_tache").then(|| {
        let resultat = text_arg(args, "resultat")?;
        room.finir_tache(agent_id, resultat, args["bloquee"] == true)
    })
}

/// Une carte qui a une file, ou des tâches en main.
struct Tableau {
    id: String,
    titre: String,
    parametres: Map<String, Value>,
    etat: Map<String, Value>,
}

impl Tableau {
    /// Les tâches qu'un agent tient.
    fn en_main(&self) -> impl Iterator<Item = (&String, Prise)> {
        self.etat
            .iter()
            .filter_map(|(cle, t)| Some((cle, modeles::prise(t).filter(Prise::tenue)?)))
    }

    fn titre_de(&self, cle: &str) -> &str {
        self.etat[cle]["titre"].as_str().unwrap_or_default().trim()
    }
}

/// Ce que l'agent reçoit avec sa tâche.
fn message(carte: &str, d: &Demande) -> String {
    let mut texte = tr!(
        "[carte « {carte} »] Cette tâche est pour toi : « {} » ({}).",
        d.titre,
        d.tache
    );
    if !d.detail.is_empty() {
        texte.push_str(&format!("\n{}", d.detail));
    }
    if let Some((nom, dit)) = &d.avant {
        texte.push_str(&tr!("\nCe qu'en a dit « {nom} » avant toi : {dit}"));
    }
    texte.push_str(tr!("\nQuand elle est finie, appelle finir_tache avec un court résultat (bloquee si tu ne peux pas la faire). Ne la déplace pas toi-même : la carte s'en charge."));
    texte
}

impl Room {
    /// Revoit les files bientôt : une tâche a bougé, un agent a commencé ou
    /// fini son tour.
    pub(crate) fn revoir_les_files(&self) {
        let (Some(room), Ok(runtime)) = (self.me.upgrade(), tokio::runtime::Handle::try_current())
        else {
            return;
        };
        runtime.spawn(async move {
            if room.tableaux().is_empty() {
                return;
            }
            room.chat().ensure_masque().await;
            room.distribuer();
        });
    }

    fn tableaux(&self) -> Vec<Tableau> {
        self.read(|doc| {
            ops::canvases(doc)
                .iter()
                .flat_map(|(canevas, _, _)| ops::elements_of(doc, canevas))
                .filter_map(|id| {
                    let carte = cartes::lire(doc, &id).ok()?;
                    let parametres = modeles::valeurs(doc, &id);
                    modeles::a_une_file(&parametres, &carte.etat).then(|| Tableau {
                        titre: carte.element.text.trim().to_string(),
                        id,
                        parametres,
                        etat: carte.etat,
                    })
                })
                .collect()
        })
    }

    fn ecrire_tache(&self, de: &Actor, resume: &str, carte: &str, cle: &str, t: &Value) -> bool {
        self.edit(de, resume, |doc| {
            cartes::ecrire_etat(doc, carte, cle, Some(t))
        })
        .is_ok()
    }

    /// Met les cartes en accord avec les agents, puis donne ce qui attend à
    /// ceux qui sont libres.
    fn distribuer(&self) {
        // Un passage à la fois : un agent ne reçoit pas deux tâches.
        let _seul = self.cartes.file.lock().unwrap();
        let postes = self.chat().postes();
        for t in self.tableaux() {
            self.accorder(&t, &postes);
        }
        if self.chat().is_halted() || self.chat().is_archived() {
            return;
        }
        let tableaux = self.tableaux();
        let mut libres: Vec<&Poste> = postes
            .iter()
            .filter(|p| p.libre)
            .filter(|p| {
                !tableaux
                    .iter()
                    .any(|t| t.en_main().any(|(_, prise)| prise.agent == p.id))
            })
            .collect();
        for mut t in tableaux {
            for d in modeles::a_donner(&t.parametres, &t.etat) {
                let convient = |p: &Poste| d.role.is_empty() || p.a_le_role(&d.role);
                if !postes.iter().any(convient) {
                    if self.cartes.a_dire(&t.id, &d.role) {
                        self.chat().say_system(&sans_personne(&t.titre, &d));
                    }
                    continue;
                }
                self.cartes.plus_a_dire(&t.id, &d.role);
                let Some(i) = libres.iter().position(|p| convient(p)) else {
                    continue;
                };
                match self.cartes.donner_une_tache(&t.id) {
                    n if n < MAX_SANS_HUMAIN => {}
                    n => {
                        if n == MAX_SANS_HUMAIN {
                            self.chat().say_system(&tr!(
                                "La carte « {} » a donné {MAX_SANS_HUMAIN} tâches sans que tu y touches : la file s'arrête là. Ajoute ou déplace une tâche pour qu'elle reprenne.",
                                t.titre
                            ));
                        }
                        break;
                    }
                }
                let agent = libres.remove(i);
                self.donner(&mut t, &d, agent);
            }
        }
    }

    fn donner(&self, t: &mut Tableau, d: &Demande, agent: &Poste) {
        let qui = (agent.id.as_str(), agent.nom.as_str());
        let Some(prise) = modeles::prendre(&t.parametres, &t.etat, &d.tache, qui) else {
            return;
        };
        let resume = tr!("« {} » donnée à {}", d.titre, agent.nom);
        if !self.ecrire_tache(&Actor::system(), &resume, &t.id, &d.tache, &prise) {
            return;
        }
        let de = acteur(&t.id, &t.titre);
        self.chat().deliver(
            &de,
            &message(&t.titre, d),
            &[crate::chat::Instance::principale(&agent.id)],
        );
        t.etat.insert(d.tache.clone(), prise);
    }

    /// Une tâche déplacée n'est plus à son agent, ni celle d'un agent parti ;
    /// un tour fini sans la rendre se voit sur la carte.
    fn accorder(&self, t: &Tableau, postes: &[Poste]) {
        for (cle, tache) in t.etat.iter().filter(|(_, v)| !v["prise"].is_null()) {
            let mut neuve = tache.clone();
            match modeles::prise(tache) {
                Some(p) if !p.tenue() => continue,
                Some(p) => match postes.iter().find(|x| x.id == p.agent) {
                    Some(poste) => {
                        let statut = if poste.occupe {
                            Statut::Encours
                        } else {
                            Statut::Attente
                        };
                        if statut == p.statut {
                            continue;
                        }
                        neuve["prise"]["statut"] = json!(statut);
                    }
                    None => neuve["prise"] = Value::Null,
                },
                None => neuve["prise"] = Value::Null,
            }
            if let Some(o) = neuve.as_object_mut() {
                o.retain(|_, v| !v.is_null());
            }
            self.ecrire_tache(
                &Actor::system(),
                tr!("suivi d'une tâche"),
                &t.id,
                cle,
                &neuve,
            );
        }
    }

    fn finir_tache(&self, agent_id: &str, dit: &str, bloquee: bool) -> Result<String, String> {
        let _seul = self.cartes.file.lock().unwrap();
        for t in self.tableaux() {
            let Some(cle) = t
                .en_main()
                .find_map(|(cle, p)| (p.agent == agent_id).then(|| cle.clone()))
            else {
                continue;
            };
            let dit = super::couper(dit.trim(), MAX_RESULTAT);
            let titre = t.titre_de(&cle);
            let rendue = modeles::rendre(&t.parametres, &t.etat, &cle, &dit, bloquee)
                .ok_or(tr!("Cette tâche n'est plus à toi."))?;
            let resume = if bloquee {
                tr!("« {titre} » bloquée")
            } else {
                tr!("« {titre} » finie")
            };
            let agent = Actor {
                id: agent_id.to_string(),
                name: self.chat().agent_name(agent_id),
                kind: ActorKind::Agent,
            };
            if !self.ecrire_tache(&agent, &resume, &t.id, &cle, &rendue) {
                return Err(tr!("La carte n'a pas pu être modifiée.").into());
            }
            return Ok(if bloquee {
                tr!("« {titre} » est marquée bloquée : l'humain la verra sur la carte.")
            } else {
                tr!("« {titre} » est finie.")
            });
        }
        Err(tr!("Tu n'as pas de tâche de la file en main : l'humain l'a peut-être reprise.").into())
    }
}

fn sans_personne(carte: &str, d: &Demande) -> String {
    let quoi = tr!("La tâche « {} » attend dans la carte « {carte} »", d.titre);
    if d.role.is_empty() {
        return tr!("{quoi} : le projet n'a pas d'agent. Ajoute-en un dans ses réglages.");
    }
    tr!(
        "{quoi} : aucun agent n'a le rôle « {} ». Donne-le à un agent dans les réglages du projet, ou change le rôle de la colonne.",
        d.role
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demande(role: &str) -> Demande {
        Demande {
            tache: "tache:1".into(),
            titre: "Relire".into(),
            detail: String::new(),
            colonne: "À faire".into(),
            role: role.into(),
            avant: None,
        }
    }

    #[test]
    fn the_message_carries_the_detail_and_what_was_said() {
        let mut d = demande("");
        let court = message("K", &d);
        assert!(court.starts_with("[carte « K »] Cette tâche est pour toi : « Relire » (tache:1).\nQuand elle est finie, appelle finir_tache"));
        d.detail = "Le chapitre 2.".into();
        d.avant = Some(("Léa".into(), "écrit".into()));
        assert!(message("K", &d).contains(
            "(tache:1).\nLe chapitre 2.\nCe qu'en a dit « Léa » avant toi : écrit\nQuand"
        ));
    }

    #[test]
    fn nobody_to_do_it_is_explained() {
        assert!(sans_personne("K", &demande("")).contains("n'a pas d'agent"));
        assert!(sans_personne("K", &demande("Testeur")).contains("le rôle « Testeur »"));
    }
}
