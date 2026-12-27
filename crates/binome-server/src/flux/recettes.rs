//! Une étape « Script » faite de recettes du projet (voir `docs/apercu.md`) :
//! elles tournent comme si l'humain les lançait, l'une après l'autre.

use std::sync::Arc;
use std::time::Duration;

use binome_flux::{Noeud, recettes};
use serde_json::Value;

use crate::recettes::{Etat, Execution, rapport};
use crate::room::Room;

/// L'étape a son propre délai : celui-ci n'est qu'un plafond.
const ATTENTE: Duration = Duration::from_secs(86_400);

/// Une recette que l'étape abandonne s'arrête ; un serveur qui répond reste.
struct Garde(Arc<Execution>);

impl Drop for Garde {
    fn drop(&mut self) {
        if matches!(self.0.etat(), Etat::Preparation | Etat::EnCours) {
            self.0.arreter();
        }
    }
}

pub(super) async fn lancer(room: &Room, n: &Noeud) -> Result<Value, String> {
    let voulues = recettes::lire(n.texte("code"))?;
    if room.recettes()?.is_none() {
        // Rien de connu dans le projet : une recette facultative manque alors,
        // une autre le dira.
        let _ = room.ecrire_recettes_proposees();
    }
    let mut dits = Vec::new();
    for v in &voulues {
        // Relu à chaque fois : la recette d'avant a pu changer le fichier.
        let la = room
            .recettes()?
            .is_some_and(|r| r.recettes.contains_key(&v.nom));
        if v.facultative && !la {
            continue;
        }
        let e = une(room, &v.nom).await?;
        let texte = rapport(&e);
        if !matches!(e.etat(), Etat::Reussie | Etat::Prete) {
            return Err(texte);
        }
        dits.push(texte);
    }
    if dits.is_empty() {
        let noms: Vec<&str> = voulues.iter().map(|v| v.nom.as_str()).collect();
        dits.push(format!(
            "Le projet n'a aucune de ces recettes : {}.",
            noms.join(", ")
        ));
    }
    Ok(dits.join("\n\n").into())
}

/// Lance la recette et attend qu'elle finisse, ou que son serveur réponde.
async fn une(room: &Room, nom: &str) -> Result<Arc<Execution>, String> {
    let e = room.lancer_recette(nom, None)?;
    let _garde = Garde(Arc::clone(&e));
    e.attendre(ATTENTE).await;
    // Un fichier changé pendant qu'elle démarrait : la suivante l'a remplacée.
    match room.derniere_execution(nom).filter(|d| d.id != e.id) {
        Some(d) => {
            let _garde = Garde(Arc::clone(&d));
            d.attendre(ATTENTE).await;
            Ok(d)
        }
        None => Ok(e),
    }
}
