//! Les machines, ce qui y tourne, et ce qui attend.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::demande::{Choix, Coeurs, Demande, Genre, verifier_nom};

/// Le nom de la machine qui héberge Binome.
pub const SERVEUR: &str = "serveur";

/// Une machine et ce qu'elle offre à Binome (pas forcément tout ce qu'elle a).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub coeurs: Coeurs,
    pub memoire_mo: u64,
    #[serde(default)]
    pub gpu: bool,
    /// Joignable en ce moment.
    #[serde(default)]
    pub allumee: bool,
    /// Combien de conteneurs d'un genre à la fois ; `0` : aucun, absent : pas
    /// de plafond.
    #[serde(default)]
    pub plafonds: BTreeMap<Genre, u32>,
    /// Les projets qu'elle accepte ; absent : tous.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projets: Option<BTreeSet<String>>,
}

/// La réponse à une demande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reponse {
    /// À lancer sur cette machine.
    Place(String),
    /// En file, avec la raison à montrer.
    Attente(String),
}

/// Ce que devient un conteneur quand sa machine s'éteint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Depart {
    pub id: String,
    pub vers: Reponse,
}

#[derive(Debug, Clone)]
struct Place {
    machine: String,
    demande: Demande,
    /// Son agent attend d'autres fils : il a rendu ses cœurs et son instance,
    /// pas sa mémoire.
    pause: bool,
    /// Pour partir dans l'ordre d'arrivée.
    ordre: u64,
}

#[derive(Debug, Clone)]
struct Attend {
    id: String,
    /// Absente : une place en pause qui veut reprendre.
    demande: Option<Demande>,
}

/// Pourquoi une machine ne prend pas une demande.
enum Non {
    /// Elle ne la prendra jamais telle qu'elle est réglée.
    Jamais(String),
    PasEncore(String),
}

/// Toutes les machines, ce qui y tourne et ce qui attend.
#[derive(Debug, Default)]
pub struct Parc {
    machines: BTreeMap<String, Machine>,
    places: BTreeMap<String, Place>,
    attente: VecDeque<Attend>,
    /// Instances en parallèle au plus, par projet et agent.
    instances: BTreeMap<(String, String), u32>,
    ordre: u64,
}

impl Parc {
    /// Ajoute une machine ou change ses réglages. Ce qui tourne déjà reste,
    /// même au-dessus des nouvelles limites. Rend ce qui a trouvé une place.
    pub fn regler_machine(
        &mut self,
        nom: &str,
        machine: Machine,
    ) -> Result<Vec<(String, String)>, String> {
        verifier_nom(nom)?;
        self.machines.insert(nom.into(), machine);
        Ok(self.servir())
    }

    /// Fixe les instances en parallèle d'un agent, toutes machines confondues
    /// (`None` : pas de limite). Rend ce qui a trouvé une place.
    pub fn regler_agent(
        &mut self,
        projet: &str,
        agent: &str,
        max: Option<u32>,
    ) -> Vec<(String, String)> {
        let cle = (projet.to_string(), agent.to_string());
        match max {
            Some(max) => self.instances.insert(cle, max),
            None => self.instances.remove(&cle),
        };
        self.servir()
    }

    /// Demande une place. `Err` : la demande ne pourra jamais être servie.
    pub fn demander(&mut self, id: &str, demande: Demande) -> Result<Reponse, String> {
        demande.verifier()?;
        if self.places.contains_key(id) || self.attente.iter().any(|a| a.id == id) {
            return Err(format!("« {id} » a déjà une place ou l'attend"));
        }
        match self.choisir(&demande) {
            Ok(machine) => {
                self.poser(id, &machine, demande);
                Ok(Reponse::Place(machine))
            }
            Err(Non::PasEncore(raison)) => {
                self.attente.push_back(Attend {
                    id: id.into(),
                    demande: Some(demande),
                });
                Ok(Reponse::Attente(raison))
            }
            Err(Non::Jamais(raison)) => Err(raison),
        }
    }

    /// Le conteneur est fini, ou la demande abandonnée. Rend ce qui a trouvé
    /// une place.
    pub fn rendre(&mut self, id: &str) -> Vec<(String, String)> {
        self.places.remove(id);
        self.attente.retain(|a| a.id != id);
        self.servir()
    }

    /// L'agent attend d'autres fils : il rend son instance et ses cœurs, et
    /// garde sa mémoire. Rend ce qui a trouvé une place.
    pub fn suspendre(&mut self, id: &str) -> Vec<(String, String)> {
        self.attente.retain(|a| a.id != id || a.demande.is_some());
        if let Some(place) = self.places.get_mut(id) {
            place.pause = true;
        }
        self.servir()
    }

    /// Reprend une place en pause, sur la même machine, avant les autres
    /// demandes en attente.
    pub fn reprendre(&mut self, id: &str) -> Result<Reponse, String> {
        let place = self
            .places
            .get(id)
            .ok_or_else(|| format!("« {id} » n'a pas de place"))?;
        let machine = place.machine.clone();
        if !place.pause || self.essayer_reprise(id).is_ok() {
            return Ok(Reponse::Place(machine));
        }
        let raison = self.raison_reprise(id);
        if !self.attente.iter().any(|a| a.id == id) {
            // Après les reprises déjà là, avant les demandes neuves.
            let rang = self
                .attente
                .iter()
                .take_while(|a| a.demande.is_none())
                .count();
            self.attente.insert(
                rang,
                Attend {
                    id: id.into(),
                    demande: None,
                },
            );
        }
        Ok(Reponse::Attente(raison))
    }

    /// La machine s'éteint : plus rien n'y va, et ce qui y tournait cherche une
    /// autre place, avant ce qui attendait déjà. Une demande liée à cette
    /// machine attend son retour.
    pub fn eteindre(&mut self, nom: &str) -> Result<Vec<Depart>, String> {
        let machine = self.machines.get_mut(nom).ok_or_else(|| inconnue(nom))?;
        machine.allumee = false;
        let mut partants: Vec<(u64, String)> = self
            .places
            .iter()
            .filter(|(_, p)| p.machine == nom)
            .map(|(id, p)| (p.ordre, id.clone()))
            .collect();
        partants.sort();
        let mut demandes = Vec::new();
        for (_, id) in partants {
            if let Some(place) = self.places.remove(&id) {
                self.attente.retain(|a| a.id != id);
                demandes.push((id, place));
            }
        }
        let mut departs = Vec::new();
        let mut rang = 0;
        for (id, place) in demandes {
            let vers = match self.choisir(&place.demande) {
                Ok(machine) => {
                    self.poser(&id, &machine, place.demande);
                    if let Some(p) = self.places.get_mut(&id) {
                        p.pause = place.pause;
                    }
                    Reponse::Place(machine)
                }
                Err(Non::Jamais(raison) | Non::PasEncore(raison)) => {
                    let demande = Some(place.demande);
                    self.attente.insert(
                        rang,
                        Attend {
                            id: id.clone(),
                            demande,
                        },
                    );
                    rang += 1;
                    Reponse::Attente(raison)
                }
            };
            departs.push(Depart { id, vers });
        }
        Ok(departs)
    }

    /// Les machines, dans l'ordre de leur nom.
    pub fn machines(&self) -> impl Iterator<Item = (&str, &Machine)> {
        self.machines.iter().map(|(nom, m)| (nom.as_str(), m))
    }

    /// Où tourne un conteneur.
    pub fn machine_de(&self, id: &str) -> Option<&str> {
        self.places.get(id).map(|p| p.machine.as_str())
    }

    /// Les cœurs et la mémoire (Mo) pris sur une machine.
    pub fn pris(&self, nom: &str) -> (Coeurs, u64) {
        let (mut coeurs, mut memoire) = (0, 0);
        for p in self.places.values().filter(|p| p.machine == nom) {
            if !p.pause {
                coeurs += p.demande.besoins().coeurs.en_milliemes();
            }
            memoire += p.demande.besoins().memoire_mo;
        }
        (Coeurs::milliemes(coeurs), memoire)
    }

    /// Ce qui attend, dans l'ordre, avec la raison du moment.
    pub fn en_attente(&self) -> Vec<(String, String)> {
        self.attente
            .iter()
            .map(|a| {
                let raison = match &a.demande {
                    None => self.raison_reprise(&a.id),
                    Some(d) => match self.choisir(d) {
                        Err(Non::Jamais(r) | Non::PasEncore(r)) => r,
                        Ok(machine) => format!("une place se libère sur « {machine} »"),
                    },
                };
                (a.id.clone(), raison)
            })
            .collect()
    }

    fn poser(&mut self, id: &str, machine: &str, demande: Demande) {
        self.ordre += 1;
        self.places.insert(
            id.into(),
            Place {
                machine: machine.into(),
                demande,
                pause: false,
                ordre: self.ordre,
            },
        );
    }

    /// Sert la file dans l'ordre. Une demande qui n'entre pas laisse passer les
    /// suivantes.
    fn servir(&mut self) -> Vec<(String, String)> {
        let mut servis = Vec::new();
        for a in std::mem::take(&mut self.attente) {
            let machine = match &a.demande {
                None => self.essayer_reprise(&a.id).ok(),
                Some(d) => self.choisir(d).ok(),
            };
            match (machine, a.demande) {
                (Some(machine), demande) => {
                    if let Some(demande) = demande {
                        self.poser(&a.id, &machine, demande);
                    }
                    servis.push((a.id, machine));
                }
                (None, demande) => self.attente.push_back(Attend { id: a.id, demande }),
            }
        }
        servis
    }

    /// La machine d'une demande. `auto` prend le serveur s'il a la place, sinon
    /// la machine qui a le plus de mémoire libre.
    fn choisir(&self, d: &Demande) -> Result<String, Non> {
        self.instance_libre(d).map_err(Non::PasEncore)?;
        if let Choix::Seulement(nom) | Choix::Prefere(nom) = &d.machine {
            match (self.accepte(nom, d), &d.machine) {
                (Ok(()), _) => return Ok(nom.clone()),
                (Err(non), Choix::Seulement(_)) => return Err(non),
                _ => {}
            }
        }
        let mut meilleure: Option<(bool, u64, &String)> = None;
        let mut raisons = Vec::new();
        let mut possible = false;
        for (nom, m) in &self.machines {
            match self.accepte(nom, d) {
                Ok(()) => {
                    let rang = (nom == SERVEUR, m.memoire_mo - self.pris(nom).1, nom);
                    if meilleure.is_none_or(|avant| (rang.0, rang.1) > (avant.0, avant.1)) {
                        meilleure = Some(rang);
                    }
                }
                Err(Non::PasEncore(raison)) => {
                    possible = true;
                    raisons.push(raison);
                }
                Err(Non::Jamais(raison)) => raisons.push(raison),
            }
        }
        if let Some((_, _, nom)) = meilleure {
            return Ok(nom.clone());
        }
        if raisons.is_empty() {
            raisons.push("aucune machine".into());
        }
        let raison = raisons.join(" ; ");
        Err(if possible {
            Non::PasEncore(raison)
        } else {
            Non::Jamais(raison)
        })
    }

    fn accepte(&self, nom: &str, d: &Demande) -> Result<(), Non> {
        let m = self
            .machines
            .get(nom)
            .ok_or_else(|| Non::Jamais(inconnue(nom)))?;
        let b = d.besoins();
        if m.projets.as_ref().is_some_and(|p| !p.contains(&d.projet)) {
            return Err(Non::Jamais(format!("« {nom} » n'accepte pas ce projet")));
        }
        let plafond = m.plafonds.get(&d.genre).copied();
        let genre = d.genre.pluriel();
        if plafond == Some(0) {
            return Err(Non::Jamais(format!("« {nom} » n'accepte pas de {genre}")));
        }
        if b.gpu && !m.gpu {
            return Err(Non::Jamais(format!("« {nom} » n'a pas de carte graphique")));
        }
        if b.coeurs > m.coeurs || b.memoire_mo > m.memoire_mo {
            return Err(Non::Jamais(format!(
                "« {nom} » offre {} cœurs et {} Mo, il en faut {} et {}",
                m.coeurs, m.memoire_mo, b.coeurs, b.memoire_mo
            )));
        }
        if !m.allumee {
            return Err(Non::PasEncore(eteinte(nom)));
        }
        let du_genre = self
            .places
            .values()
            .filter(|p| p.machine == nom && p.demande.genre == d.genre)
            .count();
        if let Some(max) = plafond.filter(|max| du_genre >= *max as usize) {
            return Err(Non::PasEncore(format!(
                "« {nom} » a déjà ses {max} {genre}"
            )));
        }
        self.coeurs_libres(nom, m, b.coeurs)
            .map_err(Non::PasEncore)?;
        let memoire = self.pris(nom).1;
        if memoire + b.memoire_mo > m.memoire_mo {
            return Err(Non::PasEncore(format!(
                "« {nom} » n'a plus que {} Mo libres, il en faut {}",
                m.memoire_mo.saturating_sub(memoire),
                b.memoire_mo
            )));
        }
        Ok(())
    }

    fn coeurs_libres(&self, nom: &str, m: &Machine, faut: Coeurs) -> Result<(), String> {
        let libres = m
            .coeurs
            .en_milliemes()
            .saturating_sub(self.pris(nom).0.en_milliemes());
        if faut.en_milliemes() > libres {
            return Err(format!(
                "« {nom} » n'a plus que {} cœurs libres, il en faut {faut}",
                Coeurs::milliemes(libres)
            ));
        }
        Ok(())
    }

    fn instance_libre(&self, d: &Demande) -> Result<(), String> {
        let Some(agent) = &d.agent else { return Ok(()) };
        let Some(max) = self.instances.get(&(d.projet.clone(), agent.clone())) else {
            return Ok(());
        };
        let en_marche = self
            .places
            .values()
            .filter(|p| !p.pause && p.demande.projet == d.projet && p.demande.agent == d.agent)
            .count();
        if en_marche >= *max as usize {
            return Err(format!("cet agent a déjà ses {max} instances en parallèle"));
        }
        Ok(())
    }

    /// Relance une place en pause ; sinon, la raison d'attendre.
    fn essayer_reprise(&mut self, id: &str) -> Result<String, String> {
        let nom = self.peut_reprendre(id)?;
        if let Some(place) = self.places.get_mut(id) {
            place.pause = false;
        }
        Ok(nom)
    }

    fn peut_reprendre(&self, id: &str) -> Result<String, String> {
        let place = self.places.get(id).ok_or("plus de place")?;
        let nom = &place.machine;
        self.instance_libre(&place.demande)?;
        let m = self.machines.get(nom).ok_or_else(|| inconnue(nom))?;
        if !m.allumee {
            return Err(eteinte(nom));
        }
        self.coeurs_libres(nom, m, place.demande.besoins().coeurs)?;
        Ok(nom.clone())
    }

    fn raison_reprise(&self, id: &str) -> String {
        self.peut_reprendre(id)
            .err()
            .unwrap_or_else(|| "une place se libère".into())
    }
}

fn inconnue(nom: &str) -> String {
    format!("machine inconnue : « {nom} »")
}

fn eteinte(nom: &str) -> String {
    format!("« {nom} » est éteinte")
}

#[cfg(test)]
mod tests;
