//! Les services d'un projet (voir `docs/services.md`) : le fichier Compose lu
//! et vérifié, ce que Binome en lance, ses ports ouverts sur le PC, l'état de
//! chaque conteneur, et les données d'essai remises à zéro.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use binome_agents::container::{self, Runtime as Engine};
use binome_core::compose::{self, Compose, Monde};
use binome_core::fichiers::Chemin;
use binome_core::recettes::{DONNEES, FICHIER, MONTRER, Recette, Recettes, SERVICES, resume};
use binome_langue::{texte, tr};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;

use super::epreuves::copie;
use super::{Etat, Execution, prise, rapport};
use crate::chat::recettes::Lancement;
use crate::chat::services::nom_compose;
use crate::code::disque::{self, Lu};
use crate::fichiers::Racines;
use crate::reseau::Tache;
use crate::room::Room;

pub(super) const PAS_EN_COPIE: &str = texte!(
    "Les services partent du projet, pas de ta copie : rends d'abord ton travail avec rendre_copie, puis appelle deployer."
);
/// Un fichier Compose plus gros (256 Kio) n'en est pas un.
const FICHIER_MAX: u64 = 262_144;
/// Le temps qu'ont les services pour revenir, et la recette pour les remplir.
const REMISE_MAX: Duration = Duration::from_secs(1800);

/// Le fichier d'une recette, compris et accepté.
#[derive(Debug)]
pub(crate) struct Plan {
    pub(crate) compose: Compose,
    /// Le service et le port montrés.
    pub(crate) montre: Option<(String, u16)>,
    /// Le dossier de travail, d'où partent tous les chemins.
    travail: PathBuf,
    /// Des dossiers que le fichier partage et qui n'existent pas encore.
    a_creer: Vec<String>,
}

impl Plan {
    /// Lit le fichier de `recette` dans le projet.
    pub(crate) fn lire(
        racines: &Racines,
        recette: &Recette,
        secrets: &[String],
    ) -> Result<Plan, String> {
        let travail = racines.travail();
        let texte = |chemin: &str| -> Result<String, String> {
            racines.lire_chemin(&Chemin::lire(chemin)?)?;
            let octets = lire(travail, &situer(travail, chemin)?.0)?;
            String::from_utf8(octets).map_err(|e| tr!("ne se lit pas : {e}"))
        };
        let a_creer = RefCell::new(Vec::new());
        let chemin = |relatif: &str| -> Result<String, String> {
            let (reel, existe) = situer(travail, relatif)?;
            if !existe {
                a_creer.borrow_mut().push(reel.clone());
            }
            Ok(reel)
        };
        let variables =
            compose::lire_env(&texte(&voisin(&recette.compose, ".env")).unwrap_or_default());
        let monde = Monde {
            variables: &variables,
            secrets,
            chemin: &chemin,
            texte: &texte,
        };
        let compose = Compose::lire(&recette.compose, &texte(&recette.compose)?, &monde)
            .map_err(|raisons| refus(&recette.compose, &raisons))?;
        let montre = compose
            .montrer(recette.service.as_deref(), recette.port)?
            .map(|(s, p)| (s.to_string(), p));
        let a_creer = a_creer.into_inner();
        Ok(Plan {
            compose,
            montre,
            travail: travail.to_path_buf(),
            a_creer,
        })
    }

    /// De quoi voir qu'il a changé depuis qu'on l'a accepté.
    pub(crate) fn empreinte(&self) -> u64 {
        container::fnv1a(format!("{:?} {:?}", self.compose, self.montre).as_bytes())
    }

    pub(crate) fn creer_les_dossiers(&self) -> std::io::Result<()> {
        self.a_creer
            .iter()
            .try_for_each(|d| disque::ouvrir_dossier(&self.travail, d, true).map(drop))
    }

    /// Le dossier du projet, en texte.
    pub(crate) fn racine(&self) -> Result<&str, String> {
        let nom = self.travail.to_str();
        nom.ok_or_else(|| tr!("Le dossier du projet a un nom que Binome ne sait pas lire.").into())
    }

    /// Copie dans un dossier neuf, sous `vers`, ce dont partent les images : le
    /// moteur de conteneurs lit cette copie, que personne ne change plus.
    /// `None` : aucune image à fabriquer.
    pub(crate) async fn copier(&self, vers: &Path) -> Result<Option<TempDir>, String> {
        let contextes: Vec<(String, Option<String>)> = self
            .compose
            .contextes()
            .into_iter()
            .map(|(c, d)| (c.to_string(), d.map(String::from)))
            .collect();
        if contextes.is_empty() {
            return Ok(None);
        }
        let rate = |e: std::io::Error| tr!("Copie pour les images : {e}.");
        std::fs::create_dir_all(vers).map_err(rate)?;
        let vers = vers.canonicalize().map_err(rate)?;
        let copie = tempfile::tempdir_in(vers).map_err(rate)?;
        // Abandonnée en route, la copie s'arrête.
        let arret = Arc::new(AtomicBool::new(false));
        let garde = Garde(Arc::clone(&arret));
        let travail = self.travail.clone();
        let faite = tokio::task::spawn_blocking(move || {
            copier(&travail, copie.path(), &contextes, &arret).map(|()| copie)
        });
        let copie = faite.await.map_err(|e| e.to_string())??;
        drop(garde);
        Ok(Some(copie))
    }

    /// Ce que l'humain lit avant d'accepter.
    pub(crate) fn detail(&self) -> String {
        let mut lignes = vec![tr!("Services : {}.", self.compose.resume())];
        let ports: Vec<String> = self
            .compose
            .publies()
            .iter()
            .map(|(p, _)| p.to_string())
            .collect();
        if !ports.is_empty() {
            lignes.push(tr!("Ports ouverts sur ce PC : {}.", ports.join(", ")));
        }
        lignes.push(
            tr!("Leurs images se téléchargent ou se fabriquent avec le réseau du PC.").into(),
        );
        lignes.extend(self.compose.notes.iter().cloned());
        lignes.join("\n")
    }
}

/// Lève l'arrêt quand on ne l'attend plus.
struct Garde(Arc<AtomicBool>);

impl Drop for Garde {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn copier(
    travail: &Path,
    vers: &Path,
    contextes: &[(String, Option<String>)],
    arret: &AtomicBool,
) -> Result<(), String> {
    for (dossier, _) in contextes {
        copie::pour_une_image(travail, vers, dossier, arret)?;
    }
    let dans = |dossier: &str, nom: &str| format!("{dossier}/{nom}");
    for (dossier, recette) in contextes {
        // Un Dockerfile peut être hors du dossier qu'il reçoit.
        if let Some(r) = recette
            && !situer(vers, r).is_ok_and(|(_, existe)| existe)
        {
            let octets = lire(travail, r).map_err(|e| format!("« {r} » {e}."))?;
            disque::ecrire(vers, r, &octets).map_err(|e| format!("« {r} » : {e}."))?;
        }
        // Ceux que Compose lit lui-même sur ce PC.
        let mut lus: Vec<String> = [
            "Dockerfile",
            "Containerfile",
            ".dockerignore",
            ".containerignore",
        ]
        .map(|n| dans(dossier, n))
        .to_vec();
        lus.extend(
            recette
                .iter()
                .flat_map(|r| [r.clone(), format!("{r}.dockerignore")]),
        );
        for f in lus {
            situer(vers, f.trim_start_matches('/')).map_err(|e| format!("« {f} » {e}."))?;
        }
    }
    Ok(())
}

/// Le contenu d'un fichier de `travail`, dont le chemin n'a plus de lien.
fn lire(travail: &Path, chemin: &str) -> Result<Vec<u8>, String> {
    match disque::lire(travail, chemin, FICHIER_MAX) {
        Ok(Lu::Fichier(_, Some(octets))) => Ok(octets),
        Ok(Lu::Fichier(_, None)) => Err(tr!("est trop gros").into()),
        Ok(_) => Err(tr!("n'est pas un fichier").into()),
        Err(e) => Err(tr!("ne se lit pas : {e}")),
    }
}

fn refus(fichier: &str, raisons: &[String]) -> String {
    tr!(
        "Binome ne lance pas {fichier} :\n- {}",
        raisons.join("\n- ")
    )
}

/// Le fichier `nom` à côté de `chemin`.
fn voisin(chemin: &str, nom: &str) -> String {
    match chemin.rsplit_once('/') {
        Some((d, _)) => format!("{d}/{nom}"),
        None => nom.into(),
    }
}

/// Où mène un chemin du projet, liens résolus et vu de lui, et s'il existe. Un
/// lien qui mène dehors est refusé, même au milieu.
fn situer(travail: &Path, relatif: &str) -> Result<(String, bool), String> {
    let brut = travail.join(relatif);
    let connu = brut
        .ancestors()
        .find(|a| a.symlink_metadata().is_ok())
        .unwrap_or(travail);
    let reel = connu
        .canonicalize()
        .map_err(|_| tr!("ne mène nulle part"))?;
    let Ok(dedans) = reel.strip_prefix(travail) else {
        return Err(tr!("mène hors du dossier du projet, par un lien").into());
    };
    let reste = brut.strip_prefix(connu).unwrap_or(Path::new(""));
    let existe = reste.as_os_str().is_empty();
    // `join` d'un reste vide ajouterait une barre.
    let entier = if existe {
        dedans.to_path_buf()
    } else {
        dedans.join(reste)
    };
    let entier = entier
        .to_str()
        .ok_or(tr!("a un nom que Binome ne sait pas lire"))?;
    Ok((entier.to_string(), existe))
}

/// Des services en marche : leurs conteneurs, et leurs ports sur ce PC.
pub(crate) struct EnMarche {
    pub(crate) moteur: Engine,
    pub(crate) nom: String,
    services: Vec<compose::Service>,
    /// Celle du plan accepté.
    empreinte: u64,
    /// Les ports que Binome a pu ouvrir.
    pub(crate) ouverts: Vec<u16>,
    /// Ferme les ports à la fin.
    _ports: Vec<Tache>,
}

/// L'état de Compose : tout ce qui devait tourner tourne, ou a fini sans
/// erreur (une migration de base, par exemple).
fn est_debout(etat: &str, detail: &str) -> bool {
    etat == "running" || (etat == "exited" && detail.starts_with("Exited (0)"))
}

impl EnMarche {
    pub(crate) async fn debout(&self, projet: &str) -> bool {
        let Ok(vus) = container::states(&self.moteur, projet).await else {
            return false;
        };
        self.services.iter().all(|s| {
            vus.get(&compose::conteneur(&self.nom, &s.nom))
                .is_some_and(|(etat, detail)| est_debout(etat, detail))
        })
    }

    /// Ouvre sur ce PC, et pour lui seul, les ports que le fichier publie.
    /// Chacun mène à la socket de la passerelle dans `sockets`. Rend aussi les
    /// ports déjà pris.
    pub(crate) async fn ouvrir(
        moteur: Engine,
        nom: String,
        plan: &Plan,
        sockets: &Path,
    ) -> (EnMarche, Vec<u16>) {
        let (mut ouverts, mut pris, mut taches) = (Vec::new(), Vec::new(), Vec::new());
        for (port, socket) in plan.compose.publies() {
            let Ok(ecoute) = TcpListener::bind(("127.0.0.1", port)).await else {
                pris.push(port);
                continue;
            };
            ouverts.push(port);
            taches.push(Tache::lancer(relayer(ecoute, sockets.join(socket))));
        }
        let services = plan.compose.services.clone();
        let marche = EnMarche {
            moteur,
            nom,
            services,
            empreinte: plan.empreinte(),
            ouverts,
            _ports: taches,
        };
        (marche, pris)
    }

    /// Chaque service, avec l'état que donne le moteur de conteneurs.
    pub(crate) async fn etat(&self, projet: &str) -> Vec<Value> {
        let vus = container::states(&self.moteur, projet).await;
        let (vus, erreur) = match vus {
            Ok(v) => (v, None),
            Err(e) => (BTreeMap::new(), Some(e)),
        };
        self.services
            .iter()
            .map(|s| {
                let vu = vus.get(&compose::conteneur(&self.nom, &s.nom));
                let ports: Vec<Value> = s
                    .ports
                    .iter()
                    .map(|p| {
                        let pc = p.pc.filter(|p| self.ouverts.contains(p));
                        json!({ "conteneur": p.conteneur, "pc": pc })
                    })
                    .collect();
                json!({
                    "nom": s.nom,
                    "image": s.image,
                    "fabrique": s.fabrique,
                    "etat": vu.map_or("absent", |v| v.0.as_str()),
                    "detail": vu.map(|v| v.1.as_str()).or(erreur.as_deref()).unwrap_or_default(),
                    "ports": ports,
                })
            })
            .collect()
    }
}

async fn relayer(ecoute: TcpListener, socket: PathBuf) {
    while let Ok((mut client, _)) = ecoute.accept().await {
        let socket = socket.clone();
        tokio::spawn(async move {
            if let Ok(mut service) = prise::joindre(&socket).await {
                let _ = tokio::io::copy_bidirectional(&mut client, &mut service).await;
            }
        });
    }
}

/// Un service, comme un agent le lit.
pub(super) fn dire(s: &Value) -> String {
    let ports: Vec<String> = s["ports"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some(format!("127.0.0.1:{}", p["pc"].as_u64()?)))
        .collect();
    let detail = s["detail"].as_str().filter(|d| !d.is_empty());
    let mut t = format!(
        "- {} : {}",
        s["nom"].as_str().unwrap_or_default(),
        s["etat"].as_str().unwrap_or_default()
    );
    if let Some(d) = detail {
        t.push_str(&format!(" ({d})"));
    }
    if !ports.is_empty() {
        t.push_str(&format!(", {}", ports.join(", ")));
    }
    t
}

impl Room {
    /// Le nom d'une recette de services : `voulue`, sinon la première du
    /// projet. Un fichier Compose sans recette en reçoit une.
    pub(crate) fn recette_services(&self, voulue: Option<&str>) -> Result<String, String> {
        let r = match self.recettes()? {
            Some(r) => r,
            None => {
                let _ = self.ecrire_recettes_proposees();
                self.recettes()?.unwrap_or_else(Recettes::vides)
            }
        };
        if let Some(nom) = voulue {
            return if r.trouver(nom)?.est_compose() {
                Ok(nom.into())
            } else {
                Err(tr!(
                    "« {nom} » n'est pas une recette « compose » : lance-la avec lancer_recette."
                ))
            };
        }
        if let Some((nom, _)) = r.recettes.iter().find(|(_, r)| r.est_compose()) {
            return Ok(nom.clone());
        }
        let proposees = self.proposer_recettes()?.recettes;
        let Some((_, services)) = proposees.into_iter().find(|(_, r)| r.est_compose()) else {
            return Err(tr!(
                "Le projet n'a pas de fichier Compose. Écris compose.yaml, puis la recette dans {FICHIER} : {{ \"{SERVICES}\": {{ \"compose\": \"compose.yaml\" }} }}."
            ));
        };
        let mut r = r;
        let nom = if r.recettes.contains_key(MONTRER) {
            SERVICES
        } else {
            MONTRER
        };
        if r.recettes.contains_key(nom) {
            return Err(tr!(
                "La recette « {nom} » existe déjà et ne lance pas le fichier Compose : ajoute-en une autre dans {FICHIER}."
            ));
        }
        r.recettes.insert(nom.into(), services);
        self.ecrire_recettes(&r)?;
        Ok(nom.into())
    }

    /// Le plan des services que lancerait `recette` maintenant.
    pub(crate) fn plan_services(
        &self,
        recette: &Recette,
        agent: Option<&str>,
    ) -> Result<Plan, String> {
        let secrets = self.chat().noms_des_secrets(agent)?;
        Plan::lire(&self.racines_recettes()?, recette, &secrets)
    }

    /// Les services de la recette `nom`, s'ils tournent.
    pub(crate) async fn etat_services(&self, nom: &str) -> Vec<Value> {
        let e = self.derniere_execution(nom).filter(|e| !e.etat().finie());
        match e.and_then(|e| e.services()) {
            Some(s) => s.etat(&self.id).await,
            None => Vec::new(),
        }
    }

    /// Les services de `nom` tournent-ils tels que le fichier les décrit ?
    /// L'humain a déjà accepté ceux-là.
    pub(crate) fn services_acceptes(
        &self,
        nom: &str,
        recette: &Recette,
        agent: Option<&str>,
    ) -> bool {
        let marche = self.derniere_execution(nom).and_then(|e| e.services());
        let plan = self.plan_services(recette, agent);
        matches!((marche, plan), (Some(m), Ok(p)) if m.empreinte == p.empreinte())
    }

    /// Fabrique les images des services de `nom`, sans rien lancer.
    pub(crate) async fn preparer_images(
        &self,
        nom: &str,
        plan: &Plan,
    ) -> Result<Lancement, String> {
        let recettes = self.recettes()?.unwrap_or_default();
        self.chat()
            .preparer_services(nom, &recettes, plan, None, true, |_| {})
            .await
    }

    /// Les ports de tous les services en marche : les autres recettes les
    /// joignent à la même adresse.
    pub(crate) fn ports_des_services(&self) -> Vec<u16> {
        let t = self.atelier.table.lock().unwrap();
        t.dernieres
            .values()
            .filter(|e| !e.etat().finie())
            .filter_map(|e| e.services())
            .flat_map(|s| s.ouverts.clone())
            .collect()
    }

    /// La recette dont on remet les données : les services, sinon ce qui se
    /// montre.
    pub(super) fn recette_des_donnees(&self) -> Result<String, String> {
        let r = self.recettes()?.unwrap_or_default();
        let services = r.recettes.iter().find(|(_, r)| r.est_compose());
        Ok(services.map_or(MONTRER, |(nom, _)| nom).to_string())
    }

    /// Le journal d'un service : celui de son conteneur tant qu'il existe,
    /// sinon ses lignes dans le journal de la recette.
    pub(super) async fn journal_service(
        &self,
        e: &Execution,
        service: &str,
    ) -> Result<String, String> {
        let Some(s) = e.services() else {
            let debut = format!("{service} ");
            let dit = e.journal();
            let siennes = dit.lines().filter(|l| l.trim_start().starts_with(&debut));
            return Ok(siennes.collect::<Vec<_>>().join("\n"));
        };
        if !s.services.iter().any(|x| x.nom == service) {
            return Err(tr!("« {service} » n'est pas un service de cette recette."));
        }
        let texte = container::logs(&s.moteur, &compose::conteneur(&s.nom, service)).await?;
        Ok(resume::nettoyer(&self.chat().masquer(&texte)))
    }

    /// Remet les données d'essai à zéro, puis remontre la recette `nom` : les
    /// volumes de ses services s'effacent, et la recette « donnees » les
    /// remplit. Rend ce qui a été fait.
    pub(crate) async fn remettre_donnees(
        &self,
        nom: &str,
        agent: Option<&str>,
    ) -> Result<String, String> {
        let r = self.recettes()?.unwrap_or_default();
        let services = r.recettes.get(nom).is_some_and(Recette::est_compose);
        let remplir = r.recettes.contains_key(DONNEES);
        if !services && !remplir {
            return Err(tr!(
                "Le projet ne dit pas comment remettre ses données d'essai : il faut une recette « {DONNEES} » dans {FICHIER}."
            ));
        }
        let mut dits = Vec::new();
        if services {
            if let Some(e) = self.derniere_execution(nom) {
                self.arreter_recette(nom);
                e.finie().await;
            }
            let n = match self.chat().moteur_des_services(agent).await {
                Ok(m) => {
                    let compose = nom_compose(&self.id, nom);
                    container::remove_volumes(&m, &self.id, &compose).await?
                }
                Err(e) => return Err(e),
            };
            dits.push(tr!(
                "Volumes effacés : {n}. Les services repartent de zéro."
            ));
            let e = self.lancer_recette(nom, agent)?;
            attendre(&e).await?;
        }
        if remplir {
            let e = self.lancer_recette(DONNEES, agent)?;
            attendre(&e).await?;
            dits.push(rapport(&e));
            // Ce qui est montré les relit depuis le début.
            let montree = self.derniere_execution(nom).filter(|e| !e.etat().finie());
            if montree.is_some_and(|e| !e.definition.est_compose()) {
                attendre(&self.lancer_recette(nom, agent)?).await?;
                dits.push(tr!("« {nom} » est relancée."));
            }
        }
        Ok(dits.join("\n\n"))
    }
}

/// Attend qu'elle réussisse, ou qu'elle réponde.
async fn attendre(e: &Arc<Execution>) -> Result<(), String> {
    e.attendre(REMISE_MAX).await;
    match e.etat() {
        Etat::Prete | Etat::Reussie => Ok(()),
        _ => Err(rapport(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_is_up_when_it_runs_or_ended_well() {
        for (etat, detail, debout) in [
            ("running", "Up 2 seconds", true),
            ("exited", "Exited (0) 1 second ago", true),
            ("exited", "Exited (1) 1 second ago", false),
            ("created", "Exited (0)", false),
        ] {
            assert_eq!(est_debout(etat, detail), debout, "{etat} {detail}");
        }
    }

    #[test]
    fn an_agent_reads_a_service_on_one_line() {
        let s = |detail: &str, pc: Value| json!({ "nom": "base", "etat": "running", "detail": detail, "ports": [{ "pc": pc }] });
        assert_eq!(dire(&s("", Value::Null)), "- base : running");
        assert_eq!(
            dire(&s("Up", json!(5432))),
            "- base : running (Up), 127.0.0.1:5432"
        );
    }

    fn projet() -> (tempfile::TempDir, Racines) {
        let d = tempfile::tempdir().unwrap();
        let r = Racines::nouvelles(d.path(), &[]).unwrap();
        (d, r)
    }

    fn plan(r: &Racines, fichier: &str) -> Result<Plan, String> {
        let recette = Recette {
            compose: fichier.into(),
            ..Recette::default()
        };
        Plan::lire(r, &recette, &[])
    }

    #[test]
    fn a_link_never_leads_out_of_the_project() {
        let (d, r) = projet();
        let dehors = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("dedans")).unwrap();
        for (nom, cible) in [
            ("sortie", dehors.path().to_path_buf()),
            ("ici", d.path().join("dedans")),
            ("casse", d.path().join("rien")),
        ] {
            std::os::unix::fs::symlink(cible, d.path().join(nom)).unwrap();
        }
        let travail = r.travail();
        let s = |c: &str| situer(travail, c);
        assert_eq!(s(""), Ok((String::new(), true)));
        assert_eq!(s("ici"), Ok(("dedans".into(), true)));
        assert_eq!(s("ici/a/b"), Ok(("dedans/a/b".into(), false)));
        assert_eq!(s("neuf"), Ok(("neuf".into(), false)));
        assert!(s("sortie").unwrap_err().contains("hors du dossier"));
        assert!(s("sortie/a/b").unwrap_err().contains("hors du dossier"));
        assert_eq!(s("casse"), Err("ne mène nulle part".into()));

        std::fs::write(
            d.path().join("compose.yaml"),
            "services: { a: { image: x, volumes: ['./sortie:/s'] } }",
        )
        .unwrap();
        let e = plan(&r, "compose.yaml").unwrap_err();
        assert!(
            e.starts_with("Binome ne lance pas compose.yaml :\n- a : « ./sortie » mène hors"),
            "{e}"
        );
    }

    #[test]
    fn a_plan_reads_the_env_file_next_to_it() {
        let (d, r) = projet();
        std::fs::create_dir(d.path().join("srv")).unwrap();
        std::fs::write(d.path().join("srv/.env"), "V=7").unwrap();
        let ecrire = |t: &str| std::fs::write(d.path().join("srv/c.yaml"), t).unwrap();
        ecrire(
            "services: { a: { image: 'x:$V', ports: ['8:80'], volumes: ['./d:/d'], restart: always } }",
        );
        let p = plan(&r, "srv/c.yaml").unwrap();
        assert_eq!(p.montre, Some(("a".into(), 80)));
        assert_eq!(p.racine().unwrap(), r.travail().to_str().unwrap());
        let detail = p.detail();
        assert!(
            detail.starts_with("Services : a (x:7).\nPorts ouverts sur ce PC : 8.\n"),
            "{detail}"
        );
        assert!(
            detail.ends_with("« restart » est laissé de côté."),
            "{detail}"
        );
        assert!(!d.path().join("srv/d").exists(), "lire ne crée rien");
        p.creer_les_dossiers().unwrap();
        assert!(d.path().join("srv/d").is_dir());
        let avant = p.empreinte();
        assert_eq!(plan(&r, "srv/c.yaml").unwrap().empreinte(), avant);
        ecrire("services: { a: { image: 'y' } }");
        let p = plan(&r, "srv/c.yaml").unwrap();
        assert_ne!(p.empreinte(), avant);
        assert_eq!(p.montre, None);
        assert!(!p.detail().contains("Ports ouverts"));
        let debut = "services: { a: { image: y } } ";
        let gros = |n: usize| format!("{debut}{}", "#".repeat(n - debut.len()));
        ecrire(&gros(256 << 10));
        assert!(plan(&r, "srv/c.yaml").is_ok());
        ecrire(&gros((256 << 10) + 1));
        assert_eq!(plan(&r, "srv/c.yaml").unwrap_err(), "est trop gros");
        assert!(plan(&r, "absent").unwrap_err().contains("introuvable"));
    }

    #[test]
    fn a_copy_that_nobody_waits_for_stops() {
        let arret = Arc::new(AtomicBool::new(false));
        drop(Garde(Arc::clone(&arret)));
        assert!(arret.load(Ordering::Relaxed));
    }

    /// Un projet changé après sa vérification : `src` devient un lien.
    #[tokio::test]
    async fn a_folder_swapped_for_a_link_gives_nothing_away() {
        let (d, r) = projet();
        let dehors = tempfile::tempdir().unwrap();
        std::fs::write(dehors.path().join("secret"), "s").unwrap();
        let ecrire = |f: &str, t: &str| {
            let f = d.path().join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        };
        ecrire(
            "c.yaml",
            "services: { a: { build: src, volumes: ['./src/neuf:/n'] } }",
        );
        ecrire("src/Dockerfile", "FROM x");
        let p = plan(&r, "c.yaml").unwrap();
        let vers = d.path().join("copies");
        assert!(p.copier(&vers).await.unwrap().is_some());
        std::fs::remove_dir_all(d.path().join("src")).unwrap();
        std::os::unix::fs::symlink(dehors.path(), d.path().join("src")).unwrap();
        assert!(p.creer_les_dossiers().is_err());
        assert!(!dehors.path().join("neuf").exists());
        assert!(p.copier(&vers).await.unwrap_err().contains("La copie"));
        assert_eq!(
            std::fs::read_dir(&vers).unwrap().count(),
            0,
            "rien ne reste"
        );
        assert!(lire(r.travail(), "src/secret").is_err());
    }

    #[tokio::test]
    async fn an_image_is_made_from_a_copy() {
        let (d, r) = projet();
        let dehors = tempfile::tempdir().unwrap();
        std::fs::write(dehors.path().join("f"), "FROM secret").unwrap();
        let ecrire = |f: &str, t: &str| {
            let f = d.path().join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        };
        ecrire(
            "c.yaml",
            "services: { a: { build: web }, b: { build: { context: web, dockerfile: ../docker/D } } }",
        );
        ecrire("web/Dockerfile", "FROM x");
        ecrire("docker/D", "FROM y");
        ecrire("autre", "");
        let vers = d.path().join("copies");
        let copie = plan(&r, "c.yaml")
            .unwrap()
            .copier(&vers)
            .await
            .unwrap()
            .unwrap();
        let lu = |f: &str| std::fs::read_to_string(copie.path().join(f)).unwrap_or_default();
        assert_eq!(
            (lu("web/Dockerfile"), lu("docker/D")),
            ("FROM x".into(), "FROM y".into())
        );
        assert!(!copie.path().join("autre").exists());
        // Ce que Compose lirait lui-même ne mène jamais dehors.
        for f in [
            "web/Dockerfile",
            "web/Containerfile",
            "web/.dockerignore",
            "web/.containerignore",
            "docker/D.dockerignore",
        ] {
            let lien = d.path().join(f);
            let avant = std::fs::read(&lien).ok();
            let _ = std::fs::remove_file(&lien);
            std::os::unix::fs::symlink(dehors.path().join("f"), &lien).unwrap();
            let p = plan(&r, "c.yaml").unwrap();
            let refus = p.copier(&vers).await;
            if f.starts_with("docker") {
                // Hors du dossier copié, il n'est pas pris.
                assert!(refus.is_ok());
            } else {
                let dit = refus.unwrap_err();
                assert!(dit.contains(f) && dit.contains("hors du dossier"), "{dit}");
            }
            std::fs::remove_file(&lien).unwrap();
            if let Some(t) = avant {
                std::fs::write(&lien, t).unwrap();
            }
        }
        ecrire(
            "c.yaml",
            "services: { a: { build: { context: web, dockerfile: D2 } } }",
        );
        ecrire("web/D2", "FROM x");
        std::os::unix::fs::symlink(
            dehors.path().join("f"),
            d.path().join("web/D2.dockerignore"),
        )
        .unwrap();
        let dit = plan(&r, "c.yaml").unwrap().copier(&vers).await.unwrap_err();
        assert!(dit.contains("« web/D2.dockerignore » mène hors"), "{dit}");
        ecrire("c.yaml", "services: { a: { image: x } }");
        assert!(
            plan(&r, "c.yaml")
                .unwrap()
                .copier(&vers)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_service_is_said_in_one_line() {
        let s = json!({ "nom": "web", "etat": "running", "detail": "Up 3 s",
            "ports": [{ "conteneur": 80, "pc": 8080 }, { "conteneur": 81, "pc": null }] });
        assert_eq!(dire(&s), "- web : running (Up 3 s), 127.0.0.1:8080");
        let s = json!({ "nom": "db", "etat": "absent", "detail": "", "ports": [] });
        assert_eq!(dire(&s), "- db : absent");
    }
}
