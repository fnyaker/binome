//! Ce qui lance un flux sans que personne n'appuie sur un bouton : une
//! commande, la fin d'un tour, l'envoi de code, l'heure, un événement, un
//! élément du canevas, un fichier.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use binome_core::bus::Evenement;
use binome_core::changes::Touch;
use binome_core::fichiers::{Chemin, Motif};
use binome_core::modeles::identifiant;
use binome_core::protocol::ChatMessage;
use binome_core::recettes::IGNORES;
use binome_core::{Actor, ops};
use binome_flux::declencheurs::{self, Declencheur};
use binome_flux::doc::Fiche;
use binome_flux::gabarit;
use binome_flux::modele::Type;
use binome_langue::{tr, trn};
use binome_store::ProjectAgent;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use serde_json::{Map, Value, json};
use tokio::task::JoinHandle;

use super::{ArretAvec, Etat, Execution, Lancement, Origine, Quoi, a_declencheur};
use crate::chat::MAIN_CHANNEL;
use crate::chat::flux::PREFIXE;
use crate::recettes::dossiers_surveilles;
use crate::room::Room;
use crate::surveillance::Surveillance;

/// Après la dernière frappe dans l'éditeur : export, minuteurs, surveillance.
const CALME: Duration = Duration::from_millis(300);
const FICHIERS_MAX: Duration = Duration::from_secs(3);
/// Au-delà de tant de départs automatiques en une minute, un flux tourne sans
/// doute en rond avec une carte ou un autre flux.
const DEPARTS_MAX: usize = 20;
const FENETRE: Duration = Duration::from_secs(60);
/// Ce qu'un flux vient d'écrire ne le relance pas.
const ECHO: Duration = Duration::from_secs(4);
/// Le PC peut dormir : l'heure est relue au moins toutes les 20 secondes.
const REGARD: Duration = Duration::from_secs(20);

/// Le genre d'un flux lancé par une version montrée.
const VERSION: &str = "version_montree";

/// Un minuteur et son prochain départ.
type Minuteurs = BTreeMap<String, (Declencheur, Timestamp)>;

/// Ce que la salle guette pour ses flux.
#[derive(Default)]
pub(crate) struct Guet {
    fiches: Vec<Fiche>,
    minuteurs: Minuteurs,
    horloge: Option<JoinHandle<()>>,
    surveillance: Option<Surveillance>,
    /// Les flux dont on a déjà dit qu'ils attendent d'être validés.
    signales: BTreeSet<String>,
    departs: HashMap<String, VecDeque<Instant>>,
    fins: HashMap<String, Instant>,
}

/// Un flux qui refuse, et ce qu'il en dit.
pub(crate) struct Refus {
    pub(crate) flux: String,
    pub(crate) nom: String,
    pub(crate) texte: String,
}

/// Le prochain départ d'un minuteur après `maintenant`, à l'heure du PC.
fn prochain(d: &Declencheur, maintenant: &ZonedDateTime) -> Option<Timestamp> {
    let jour = maintenant.weekday().to_monday_one_offset() as u8;
    let minute = maintenant.hour() as u32 * 60 + maintenant.minute() as u32;
    let dans = declencheurs::prochain(d, jour, minute)?;
    let base = match d {
        // « Toutes les 5 minutes » compte depuis maintenant.
        Declencheur::Minuteur {
            minutes: Some(_), ..
        } => maintenant.clone(),
        _ => maintenant
            .with()
            .second(0)
            .subsec_nanosecond(0)
            .build()
            .ok()?,
    };
    // Une durée au calendrier : 8 h reste 8 h quand l'heure change.
    let (jours, reste) = (dans / 1440, dans % 1440);
    let vise = match d {
        Declencheur::Minuteur {
            minutes: Some(_), ..
        } => base.checked_add(i64::from(dans).minutes()),
        _ => {
            let total = minute + reste;
            let jours = jours + total / 1440;
            let (h, m) = ((total % 1440) / 60, total % 60);
            base.checked_add(i64::from(jours).days())
                .and_then(|z| z.with().hour(h as i8).minute(m as i8).build())
        }
    };
    Some(vise.ok()?.timestamp())
}

/// Les minuteurs échus, remis à leur prochain départ.
fn echus(minuteurs: &mut Minuteurs, maintenant: &ZonedDateTime) -> Vec<String> {
    let t = maintenant.timestamp();
    let mut out = Vec::new();
    minuteurs.retain(|cle, (d, quand)| {
        if *quand > t {
            return true;
        }
        out.push(cle.clone());
        match prochain(d, maintenant) {
            Some(p) => {
                *quand = p;
                true
            }
            None => false,
        }
    });
    out
}

/// Ce que l'humain tape après `/nom` : un objet JSON, sinon le premier champ
/// de texte.
fn entree_de_commande(f: &Fiche, texte: &str) -> Value {
    let champs = f.flux.entree();
    if texte.is_empty() {
        return json!({});
    }
    if let Ok(v @ Value::Object(_)) = serde_json::from_str(texte) {
        return v;
    }
    let en_texte = |c: &&binome_flux::Champ| matches!(c.sorte, Type::Texte | Type::TexteLong);
    match champs.iter().find(en_texte).or(champs.first()) {
        Some(c) => Value::Object(Map::from_iter([(c.nom.clone(), json!(texte))])),
        None => json!({ "texte": texte }),
    }
}

impl Guet {
    /// Un départ automatique de plus tient-il dans la limite ? La première
    /// fois qu'il n'y tient plus, `Err(true)` : il faut le dire.
    fn compter(&mut self, flux: &str, t: Instant) -> Result<(), bool> {
        let d = self.departs.entry(flux.to_string()).or_default();
        while d.front().is_some_and(|x| t.duration_since(*x) >= FENETRE) {
            d.pop_front();
        }
        if d.len() < DEPARTS_MAX {
            d.push_back(t);
            return Ok(());
        }
        // Une place de plus que la limite : c'est dit.
        let premiere = d.len() == DEPARTS_MAX;
        if premiere {
            d.push_back(t);
        }
        Err(premiere)
    }

    /// Le flux vient-il de finir ? Ce qui change est sans doute de lui.
    fn echo(&self, flux: &str, t: Instant) -> bool {
        self.fins
            .get(flux)
            .is_some_and(|fin| t.duration_since(*fin) < ECHO)
    }
}

impl Room {
    /// Le document vient de changer : l'éditeur des flux, ou un élément
    /// qu'un flux attend.
    pub(crate) fn document_change(&self, actor: &Actor, touches: &BTreeMap<String, Touch>) {
        let me = self.me.clone();
        self.calme.rearm("flux:document", CALME, move || {
            if let Some(room) = me.upgrade() {
                room.flux_changes();
            }
        });
        if touches.is_empty() || self.d_un_flux(&actor.id) {
            return;
        }
        let mus: Vec<&String> = touches
            .iter()
            .filter(|(_, t)| {
                t.created
                    || t.fields
                        .iter()
                        .any(|f| !["x", "y", "w", "h"].contains(&f.as_str()))
            })
            .map(|(id, _)| id)
            .collect();
        for f in self.fiches_guettees() {
            for d in declencheurs::du_flux(&f.flux) {
                let Declencheur::Element { element } = d else {
                    continue;
                };
                let touche = mus.iter().find(|id| {
                    id.as_str() == element
                        || self
                            .read(|d| ops::element_info(d, id).is_ok_and(|e| e.canvas == element))
                });
                let Some(id) = touche.map(|id| (*id).clone()) else {
                    continue;
                };
                let (me, flux) = (self.me.clone(), f.id.clone());
                let delai = self
                    .chat()
                    .effective_project()
                    .map_or(1000, |p| p.observation_delay);
                let cle = format!("flux:element:{}:{id}", f.id);
                self.calme
                    .rearm(&cle, Duration::from_millis(delai.into()), move || {
                        let Some(room) = me.upgrade() else { return };
                        let Ok(info) = room.read(|d| ops::element_info(d, &id)) else {
                            return;
                        };
                        let titre: String = info
                            .text
                            .lines()
                            .next()
                            .unwrap_or("")
                            .chars()
                            .take(80)
                            .collect();
                        let donnees = json!({ "element": id, "titre": titre, "texte": info.text });
                        room.declencher(&flux, "element", &titre, donnees);
                    });
            }
        }
    }

    /// Écrit par un flux, ou par un agent qui travaille pour un flux ?
    pub(crate) fn d_un_flux(&self, auteur: &str) -> bool {
        auteur.starts_with(PREFIXE) || self.chat().sert_un_flux(auteur)
    }

    fn fiches_guettees(&self) -> Vec<Fiche> {
        self.flux.guet.lock().unwrap().fiches.clone()
    }

    /// Les flux ont peut-être changé : copie lisible, minuteurs, fichiers.
    pub(super) fn flux_changes(&self) {
        self.ranger_les_versions();
        let fiches = self.fiches_flux();
        let mut guet = self.flux.guet.lock().unwrap();
        if guet.fiches == fiches {
            return;
        }
        guet.fiches = fiches;
        if !self.is_closed() {
            let mut copies = BTreeMap::new();
            for f in &guet.fiches {
                let texte = serde_json::to_string_pretty(&f.flux.json()).unwrap_or_default();
                let mut nom = f.flux.slug();
                if nom.is_empty() || copies.contains_key(&nom) {
                    nom = format!("{nom}-{}", &f.id[..f.id.len().min(6)]);
                }
                copies.insert(nom, texte + "\n");
            }
            if let Err(e) = self.chat().store().exporter_flux(&self.id, &copies) {
                tracing::warn!("copie des flux : {e}");
            }
        }
        self.regler_minuteurs(&mut guet);
        self.regler_surveillance(&mut guet);
    }

    fn regler_minuteurs(&self, guet: &mut Guet) {
        let maintenant = ZonedDateTime::now();
        let mut voulus = Minuteurs::new();
        for f in guet.fiches.iter().filter(|f| f.actif) {
            for (i, d) in declencheurs::du_flux(&f.flux).into_iter().enumerate() {
                let cle = format!("{}:{i}", f.id);
                // Un minuteur qui n'a pas changé garde son départ.
                let quand = match guet.minuteurs.get(&cle) {
                    Some((avant, quand)) if *avant == d => Some(*quand),
                    _ => prochain(&d, &maintenant),
                };
                if let Some(quand) = quand {
                    voulus.insert(cle, (d, quand));
                }
            }
        }
        guet.minuteurs = voulus;
        if let Some(h) = guet.horloge.take() {
            h.abort();
        }
        let (false, Ok(moteur)) = (
            guet.minuteurs.is_empty(),
            tokio::runtime::Handle::try_current(),
        ) else {
            return;
        };
        let me = self.me.clone();
        guet.horloge = Some(moteur.spawn(async move {
            loop {
                let Some(room) = me.upgrade().filter(|r| !r.is_closed()) else {
                    return;
                };
                let (partants, attente) = room.minuteurs_echus(&ZonedDateTime::now());
                for flux in partants {
                    let date = ZonedDateTime::now().strftime("%Y-%m-%d %H:%M").to_string();
                    room.declencher(&flux, "minuteur", "", json!({ "date": date }));
                }
                drop(room);
                tokio::time::sleep(attente).await;
            }
        }));
    }

    /// Les flux dont l'heure est venue, et combien de temps dormir ensuite.
    fn minuteurs_echus(&self, maintenant: &ZonedDateTime) -> (Vec<String>, Duration) {
        let mut guet = self.flux.guet.lock().unwrap();
        let partants = echus(&mut guet.minuteurs, maintenant)
            .into_iter()
            .filter_map(|cle| Some(cle.rsplit_once(':')?.0.to_string()))
            .collect();
        let t = maintenant.timestamp();
        let attente = guet
            .minuteurs
            .values()
            .map(|(_, quand)| Duration::try_from(quand.duration_since(t)).unwrap_or_default())
            .fold(REGARD, Duration::min);
        (partants, attente)
    }

    fn regler_surveillance(&self, guet: &mut Guet) {
        let racines = self.racines_recettes();
        let mut cibles = BTreeSet::new();
        for (_, motif) in motifs(&guet.fiches) {
            if let Some((dossier, recursif)) =
                racines.as_ref().ok().and_then(|r| r.a_surveiller(&motif))
            {
                if recursif {
                    cibles.extend(dossiers_surveilles(&dossier));
                } else {
                    cibles.insert((dossier, false));
                }
            }
        }
        let commits = guet
            .fiches
            .iter()
            .any(|f| a_declencheur(f, |d| matches!(d, Declencheur::ApresCommit {})));
        cibles.extend(self.guetter_commits(commits));
        if cibles.is_empty() {
            guet.surveillance = None;
            return;
        }
        if guet.surveillance.is_none() {
            let me = self.me.clone();
            let moteur = tokio::runtime::Handle::try_current().ok();
            let s = Surveillance::demarrer(CALME, FICHIERS_MAX, move |lot| {
                let _dans = moteur.as_ref().map(|m| m.enter());
                if let Some(room) = me.upgrade() {
                    room.fichiers_pour_flux(&lot);
                }
            });
            match s {
                Ok(s) => guet.surveillance = Some(s),
                Err(e) => tracing::warn!("fichiers des flux non surveillés : {e}"),
            }
        }
        if let Some(s) = &guet.surveillance {
            s.regler(cibles);
        }
    }

    fn fichiers_pour_flux(&self, lot: &[PathBuf]) {
        let Ok(racines) = self.racines_recettes() else {
            return;
        };
        let chemins: Vec<Chemin> = lot
            .iter()
            .filter(|c| !c.is_dir())
            .flat_map(|c| racines.chemins_de(c))
            .filter(|c| !c.relatif.split('/').any(|p| IGNORES.contains(&p)))
            .collect();
        let fiches = self.fiches_guettees();
        let mut par_flux: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (flux, motif) in motifs(&fiches) {
            let siens = chemins
                .iter()
                .filter(|c| motif.correspond(c))
                .map(Chemin::texte);
            let deja = par_flux.entry(flux).or_default();
            for c in siens {
                if !deja.contains(&c) {
                    deja.push(c);
                }
            }
        }
        for (flux, fichiers) in par_flux.into_iter().filter(|(_, f)| !f.is_empty()) {
            // Le flux a sans doute écrit lui-même ces fichiers.
            if self.flux_a_l_oeuvre(&flux) {
                continue;
            }
            let nom = fichiers[0].clone();
            self.declencher(&flux, "fichier", &nom, json!({ "fichiers": fichiers }));
        }
        // Un dossier vient peut-être de naître.
        self.regler_surveillance(&mut self.flux.guet.lock().unwrap());
        self.commits_d_ailleurs(lot);
    }

    /// Ce flux travaille-t-il, ou vient-il de finir ? Ce qui change dans le
    /// dossier est alors sans doute de lui.
    pub(crate) fn flux_a_l_oeuvre(&self, flux: &str) -> bool {
        // Dans cet ordre : un flux qui finit entre les deux a déjà noté sa fin.
        self.flux.vivantes().iter().any(|e| e.flux == flux)
            || self.flux.guet.lock().unwrap().echo(flux, Instant::now())
    }

    /// Un événement du bus.
    pub(crate) fn evenement_pour_flux(&self, e: &Evenement) {
        if self.d_un_flux(&e.de.id) {
            return;
        }
        for f in self.fiches_guettees() {
            let ecoute = |d: &Declencheur| matches!(d, Declencheur::Evenement { sujet } if *sujet == e.sujet);
            if a_declencheur(&f, ecoute) {
                let donnees = json!({ "sujet": e.sujet, "donnees": e.donnees, "auteur": e.de.nom });
                self.declencher(&f.id, "evenement", &e.sujet, donnees);
            }
        }
    }

    /// Un départ automatique : il ne part ni après un arrêt d'urgence, ni
    /// sans l'accord de l'humain, et ce qui l'empêche se lit dans le fil.
    pub(crate) fn declencher(&self, flux: &str, genre: &str, nom: &str, donnees: Value) {
        let Ok(f) = self.fiche_flux(flux) else {
            return;
        };
        if !f.actif || self.chat().is_halted() || self.chat().is_archived() || !self.valide(&f) {
            return;
        }
        // Un départ qui attend déjà sa place dira la même chose, sauf s'il a ses
        // propres valeurs.
        let attend = |e: &std::sync::Arc<Execution>| e.flux == f.id && e.etat() == Etat::Attente;
        if !["evenement", "apres_commit"].contains(&genre)
            && self.flux.vivantes().iter().any(attend)
        {
            return;
        }
        if !self.compter_depart(&f) {
            return;
        }
        let nom_du_flux = f.flux.nom.clone();
        let l = Lancement::de(Origine::de(genre, nom));
        if let Err(e) = self.lancer_flux(Quoi::Fiche(Box::new(f)), donnees, l) {
            self.chat()
                .say_system(&tr!("Le flux « {nom_du_flux} » n'a pas pu partir : {e}"));
        }
    }

    /// Un départ automatique de plus ; `false` : le flux en a eu trop, et c'est
    /// dit une fois.
    pub(super) fn compter_depart(&self, f: &Fiche) -> bool {
        let maintenant = Instant::now();
        let compte = self.flux.guet.lock().unwrap().compter(&f.id, maintenant);
        if compte == Err(true) {
            self.chat().say_system(&tr!(
                "Le flux « {} » est parti tout seul {DEPARTS_MAX} fois en une minute : il fait une pause. Il tourne peut-être en rond avec une carte ou un autre flux.",
                f.flux.nom
            ));
        }
        compte.is_ok()
    }

    /// Un flux écrit par un agent attend l'humain ; on le lui dit une fois.
    pub(super) fn valide(&self, f: &Fiche) -> bool {
        if f.a_valider && self.flux.guet.lock().unwrap().signales.insert(f.id.clone()) {
            self.chat().say_system(&tr!(
                "Le flux « {} », écrit par {}, devait partir : valide-le d'abord dans la carte « Flux ».",
                f.flux.nom,
                if f.auteur_nom.is_empty() { tr!("un agent") } else { &f.auteur_nom }
            ));
        }
        !f.a_valider
    }

    /// `/nom …` lance le flux de ce nom ; `false` : ce n'est pas une commande
    /// d'un flux.
    pub(crate) fn commande_flux(&self, actor: &Actor, canal: &str, texte: &str) -> bool {
        let Some(suite) = texte.trim().strip_prefix('/') else {
            return false;
        };
        let (nom, reste) = suite.split_once(char::is_whitespace).unwrap_or((suite, ""));
        let voulu = identifiant(nom);
        let trouve = self.fiches_flux().into_iter().find(|f| {
            f.flux.slug() == voulu && a_declencheur(f, |d| matches!(d, Declencheur::Commande {}))
        });
        let Some(f) = trouve.filter(|_| !voulu.is_empty()) else {
            return false;
        };
        self.chat().noter_commande(actor, canal, texte);
        let origine = Origine {
            canal: canal.into(),
            ..Origine::de("commande", &actor.name)
        };
        let donnees = entree_de_commande(&f, reste.trim());
        let (id, nom) = (f.id.clone(), f.flux.nom.clone());
        if let Err(e) = self.lancer_flux(Quoi::Fiche(Box::new(f)), donnees, Lancement::de(origine))
        {
            self.chat().dire_du_flux((&id, &nom), canal, &e);
        }
        true
    }

    /// À noter avant que l'exécution ne quitte les vivantes, sans quoi ce
    /// qu'elle vient d'écrire pourrait la relancer.
    pub(super) fn noter_la_fin(&self, flux: &str) {
        let mut guet = self.flux.guet.lock().unwrap();
        guet.fins.insert(flux.to_string(), Instant::now());
    }

    /// Une exécution vient de finir : ce qu'il faut en dire dans le fil.
    pub(super) fn flux_fini(&self, e: &Execution) {
        let r = e.recit();
        let erreur = r.erreur.as_deref().unwrap_or(tr!("raison inconnue"));
        let dit = gabarit::en_texte(&e.sortie());
        match e.origine.genre.as_str() {
            "commande" => {
                let texte = match r.etat {
                    Etat::Reussie if dit.trim().is_empty() => tr!("Terminé.").to_string(),
                    Etat::Reussie => dit,
                    Etat::Refusee => tr!("Refusé : {dit}"),
                    Etat::Echouee => tr!("Échec. {erreur}"),
                    _ => tr!("Arrêté.").to_string(),
                };
                self.chat()
                    .dire_du_flux((&e.flux, &e.nom), &e.origine.canal, &texte);
            }
            VERSION if r.etat == Etat::Refusee => {
                let agents = self.chat().project().map(|p| p.agents).unwrap_or_default();
                let agent = agents.into_iter().find(|a| a.name == e.origine.nom);
                let texte = tr!(
                    "Le flux « {} » refuse la version montrée : corrige, sans retirer ni affaiblir un test. Si l'aspect change, montre une nouvelle version avec demander_avis.\n\n{dit}",
                    e.nom
                );
                // Compté comme un échange entre agents : il ne tourne pas en rond.
                self.chat().deliver_relais(
                    &Actor::system(),
                    &texte,
                    &agent
                        .map(|a| crate::chat::Instance::principale(&a.id))
                        .into_iter()
                        .collect::<Vec<_>>(),
                );
            }
            VERSION if r.etat == Etat::Reussie && !dit.trim().is_empty() => {
                self.chat()
                    .dire_du_flux((&e.flux, &e.nom), MAIN_CHANNEL, &dit);
            }
            "minuteur" | "evenement" | "element" | "fichier" | VERSION | "apres_commit"
            | "appel_exterieur"
                if r.etat == Etat::Echouee =>
            {
                self.chat()
                    .say_system(&tr!("Le flux « {} » a échoué. {erreur}", e.nom));
            }
            _ => {}
        }
    }

    /// Les flux de fin de tour jugent ce que l'agent vient de répondre.
    /// `fois` : combien de fois ils l'ont déjà remis au travail.
    pub(crate) async fn juger_la_fin(
        &self,
        agent: &ProjectAgent,
        demande: &str,
        reponse: &ChatMessage,
        fois: u32,
        dire: impl Fn(String),
    ) -> Option<Refus> {
        for f in self.fiches_flux().into_iter().filter(|f| f.actif) {
            let permis = declencheurs::du_flux(&f.flux)
                .into_iter()
                .find_map(|d| match d {
                    Declencheur::FinDeTour { agent: a, renvois } => {
                        let vise =
                            a.trim().is_empty() || a.to_lowercase() == agent.name.to_lowercase();
                        vise.then_some(renvois)
                    }
                    _ => None,
                });
            let Some(renvois) = permis.filter(|_| self.valide(&f)) else {
                continue;
            };
            dire(tr!("Relecture par le flux « {} »", f.flux.nom));
            let donnees = json!({
                "agent": agent.name, "demande": demande, "reponse": reponse.text });
            let (id, nom) = (f.id.clone(), f.flux.nom.clone());
            let l = Lancement {
                bloque: Some(agent.id.clone()),
                attendu: true,
                ..Lancement::de(Origine::de("fin_de_tour", &agent.name))
            };
            let e = match self.lancer_flux(Quoi::Fiche(Box::new(f)), donnees, l) {
                Ok(e) => e,
                Err(texte) => {
                    self.chat().say_system(&tr!(
                        "La réponse de {} n'a pas été relue : {texte}\nRègle ce flux dans la carte « Flux », ou décoche son départ automatique.",
                        agent.name
                    ));
                    continue;
                }
            };
            let _arret = ArretAvec(e.clone());
            e.attendre(None).await;
            let texte = gabarit::en_texte(&e.sortie());
            match e.etat() {
                Etat::Refusee if fois < renvois => {
                    return Some(Refus {
                        flux: id,
                        nom,
                        texte,
                    });
                }
                Etat::Refusee => self.chat().say_system(&trn!(
                    fois,
                    "Le flux « {nom} » refuse encore la réponse de {agent} après {n} reprise : à toi de voir. {texte}",
                    "Le flux « {nom} » refuse encore la réponse de {agent} après {n} reprises : à toi de voir. {texte}",
                    agent = agent.name
                )),
                Etat::Echouee => self.chat().say_system(&tr!(
                    "La réponse de {} n'a pas été relue par le flux « {nom} ». {}",
                    agent.name,
                    e.recit().erreur.unwrap_or_default()
                )),
                _ => {}
            }
        }
        None
    }

    /// Une version vient d'être montrée : ses flux travaillent derrière.
    pub(crate) fn flux_de_version(
        &self,
        agent: &str,
        version: &str,
        recette: &str,
        question: &str,
    ) {
        let demande = self.chat().dernieres_demandes();
        for f in self.fiches_flux() {
            if a_declencheur(&f, |d| matches!(d, Declencheur::VersionMontree {})) {
                let donnees = json!({ "agent": agent, "version": version, "recette": recette,
                    "question": question, "demande": demande });
                self.declencher(&f.id, VERSION, agent, donnees);
            }
        }
    }

    /// Le flux qui travaille sur la dernière version montrée.
    pub(crate) fn flux_de_version_en_cours(&self) -> Option<String> {
        let vivantes = self.flux.vivantes();
        let e = vivantes.iter().find(|e| e.origine.genre == VERSION)?;
        Some(e.nom.clone())
    }

    /// La version est rejetée ou remplacée ; y avait-il un flux à arrêter ?
    pub(crate) fn arreter_flux_de_version(&self) -> bool {
        let mut arretes = false;
        for e in self.flux.vivantes() {
            if e.origine.genre == VERSION {
                e.arreter();
                arretes = true;
            }
        }
        arretes
    }

    /// L'humain arrête un agent (ou tous) : la relecture qu'il attend aussi.
    pub(crate) fn arreter_les_relectures(&self, agent: Option<&str>) {
        for e in self.flux.vivantes() {
            let attend = e.origine.genre == "fin_de_tour";
            if attend && agent.is_none_or(|a| e.bloque.as_deref() == Some(a)) {
                e.arreter();
            }
        }
    }

    /// Du code va partir vers un dépôt distant : les flux « avant l'envoi » en
    /// jugent. `Err` : pourquoi il ne doit pas partir. Un flux qui échoue ou
    /// qui attend d'être validé bloque aussi : on ne sait pas.
    /// `push` : `depot`, `distant`, `branche`, `commits`, `fichiers`, `diff`.
    pub(crate) async fn avant_push(&self, agent: Option<&str>, push: Value) -> Result<(), String> {
        let nom_agent = agent.map(|a| self.chat().agent_name(a)).unwrap_or_default();
        for f in self.fiches_flux() {
            if !a_declencheur(&f, |d| matches!(d, Declencheur::AvantPush {})) {
                continue;
            }
            let nom = f.flux.nom.clone();
            let mut donnees = push.clone();
            if let Some(o) = donnees.as_object_mut() {
                o.insert("agent".into(), nom_agent.clone().into());
            }
            let l = Lancement {
                bloque: agent.map(String::from),
                attendu: true,
                ..Lancement::de(Origine::de("avant_push", &nom_agent))
            };
            let e = self.lancer_flux(Quoi::Fiche(Box::new(f)), donnees, l)?;
            let _arret = ArretAvec(e.clone());
            e.attendre(None).await;
            let r = e.recit();
            match r.etat {
                Etat::Reussie => {}
                Etat::Refusee => {
                    let texte = gabarit::en_texte(&e.sortie());
                    return Err(tr!("Le flux « {nom} » refuse cet envoi. {texte}"));
                }
                _ => {
                    let raison = r.erreur.unwrap_or_else(|| tr!("Il a été arrêté.").into());
                    return Err(tr!(
                        "Le flux « {nom} » n'a pas pu relire cet envoi. {raison}"
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Les motifs de fichiers que guettent les flux en service.
fn motifs(fiches: &[Fiche]) -> Vec<(String, Motif)> {
    let en_service = fiches.iter().filter(|f| f.actif);
    en_service
        .flat_map(|f| {
            declencheurs::du_flux(&f.flux)
                .into_iter()
                .filter_map(|d| match d {
                    Declencheur::Fichier { motif } => {
                        Some((f.id.clone(), Motif::lire(&motif).ok()?))
                    }
                    _ => None,
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_flux::Flux;

    fn a(date: &str) -> ZonedDateTime {
        date.parse().unwrap()
    }

    fn dit(t: Option<Timestamp>, tz: &str) -> String {
        let z = t.unwrap().in_tz(tz).unwrap();
        z.strftime("%m-%d %H:%M:%S").to_string()
    }

    #[test]
    fn a_timer_keeps_its_hour_when_the_clock_changes() {
        let heure = |h: &str, jours: Vec<u8>| Declencheur::Minuteur {
            minutes: None,
            heure: Some(h.into()),
            jours,
        };
        let paris = "Europe/Paris";
        let t = a("2026-12-25T07:59:30+01:00[Europe/Paris]"); // un vendredi
        assert_eq!(
            dit(prochain(&heure("08:00", vec![]), &t), paris),
            "12-25 08:00:00"
        );
        assert_eq!(
            dit(prochain(&heure("07:59", vec![]), &t), paris),
            "12-26 07:59:00"
        );
        assert_eq!(
            dit(prochain(&heure("00:10", vec![1]), &t), paris),
            "12-28 00:10:00"
        );
        // La nuit du 29 mars 2026, 2 h devient 3 h.
        let veille = a("2026-03-28T09:00:00+01:00[Europe/Paris]");
        assert_eq!(
            dit(prochain(&heure("08:00", vec![]), &veille), paris),
            "03-29 08:00:00"
        );
        let toutes = Declencheur::Minuteur {
            minutes: Some(90),
            heure: None,
            jours: vec![],
        };
        assert_eq!(dit(prochain(&toutes, &t), paris), "12-25 09:29:30");
        // Une durée ne connaît pas l'heure qui saute.
        let nuit = a("2026-03-29T01:30:00+01:00[Europe/Paris]");
        assert_eq!(dit(prochain(&toutes, &nuit), paris), "03-29 04:00:00");
        assert_eq!(prochain(&Declencheur::Commande {}, &t), None);
    }

    #[test]
    fn a_due_timer_leaves_once_and_is_set_again() {
        let d = Declencheur::Minuteur {
            minutes: Some(5),
            heure: None,
            jours: vec![],
        };
        let t = a("2026-12-25T08:00:00+01:00[Europe/Paris]");
        let mut m = Minuteurs::new();
        m.insert("f:0".into(), (d.clone(), prochain(&d, &t).unwrap()));
        assert!(echus(&mut m, &t).is_empty());
        // Le PC a dormi une heure : un seul départ, puis cinq minutes.
        let t = a("2026-12-25T09:00:00+01:00[Europe/Paris]");
        assert_eq!(echus(&mut m, &t), ["f:0"]);
        assert!(echus(&mut m, &t).is_empty());
        assert_eq!(dit(Some(m["f:0"].1), "Europe/Paris"), "12-25 09:05:00");
        // À l'heure juste, il part.
        let t = a("2026-12-25T09:05:00+01:00[Europe/Paris]");
        assert_eq!(echus(&mut m, &t), ["f:0"]);
    }

    #[test]
    fn a_flow_that_just_ended_is_not_started_by_its_own_files() {
        let mut g = Guet::default();
        let t = Instant::now();
        g.fins.insert("f".into(), t);
        assert!(g.echo("f", t + ECHO - Duration::from_millis(1)));
        assert!(!g.echo("f", t + ECHO));
        assert!(!g.echo("autre", t));
    }

    #[tokio::test]
    async fn timers_are_kept_watched_and_start_their_flow() {
        let (_dossier, room) = super::super::salle_d_essai();
        let toutes = |minutes: u32| {
            Flux::lire(&json!({ "nom": "Horloge", "noeuds": [
                { "nom": "Départ", "sorte": "depart",
                  "params": { "declencheurs": [{ "genre": "minuteur", "minutes": minutes }] } },
                { "nom": "Fin", "sorte": "resultat", "params": { "valeur": "{{ entree.date }}" } }],
                "liens": [{ "de": "Départ", "vers": "Fin" }] }))
            .unwrap()
        };
        let modifier = |f: &dyn Fn(&binome_core::loro::LoroDoc)| {
            let fait = room.edit(&Actor::system(), "flux", |d| {
                f(d);
                Ok(())
            });
            fait.unwrap();
            room.flux_changes();
        };
        modifier(&|d| drop(binome_flux::doc::creer(d, &toutes(5)).unwrap()));
        let id = room.fiches_flux()[0].id.clone();
        let depart = || room.flux.guet.lock().unwrap().minuteurs[&format!("{id}:0")].1;
        let premier = depart();
        // Un autre flux change : le minuteur garde son heure.
        tokio::time::sleep(Duration::from_millis(5)).await;
        let vide = Flux::lire(&json!({ "nom": "Autre" })).unwrap();
        modifier(&|d| drop(binome_flux::doc::creer(d, &vide).unwrap()));
        assert_eq!(depart(), premier);
        // Le sien change : il repart de maintenant.
        modifier(&|d| binome_flux::doc::remplacer(d, &id, &toutes(600)).unwrap());
        let second = depart();
        assert!(second > premier + 9.hours());

        let zone = |t: Timestamp| t.in_tz("UTC").unwrap();
        assert_eq!(
            room.minuteurs_echus(&zone(second - 1.hour())),
            (vec![], REGARD)
        );
        assert_eq!(
            room.minuteurs_echus(&zone(second - 5.seconds())),
            (vec![], Duration::from_secs(5))
        );
        assert_eq!(
            room.minuteurs_echus(&zone(second)),
            (vec![id.clone()], REGARD)
        );

        // L'horloge de la salle lance ce qui est dû.
        {
            let mut guet = room.flux.guet.lock().unwrap();
            for (_, quand) in guet.minuteurs.values_mut() {
                *quand = Timestamp::UNIX_EPOCH;
            }
            room.regler_minuteurs(&mut guet);
        }
        let mut recits = Vec::new();
        for _ in 0..200 {
            recits = room.recits_flux(Some(&id), 10);
            if recits.first().is_some_and(|r| r.etat.finie()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(recits.len(), 1);
        assert_eq!(recits[0].origine.genre, "minuteur");
        let date = recits[0].sortie.as_str().unwrap();
        assert!(date.starts_with(&ZonedDateTime::now().strftime("%Y-").to_string()));
    }

    /// De son départ à sa note de fin, sans trou : ce qu'il a écrit arrive
    /// quand ça veut.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_flow_is_known_at_work_until_after_its_end() {
        let (_dossier, room) = super::super::salle_d_essai();
        let flux = Flux::lire(&json!({ "nom": "Court", "noeuds": [
            { "nom": "Départ", "sorte": "depart" },
            { "nom": "Fin", "sorte": "resultat", "params": { "valeur": "x" } }],
            "liens": [{ "de": "Départ", "vers": "Fin" }] }))
        .unwrap();
        let mut id = String::new();
        let fait = room.edit(&Actor::system(), "flux", |d| {
            id = binome_flux::doc::creer(d, &flux).unwrap();
            Ok(())
        });
        fait.unwrap();
        for tour in 1..=5 {
            room.flux.guet.lock().unwrap().fins.clear();
            assert!(!room.flux_a_l_oeuvre(&id));
            room.declencher(&id, "minuteur", "", json!({}));
            let limite = Instant::now() + Duration::from_secs(10);
            while room.flux.en_marche() || room.recits_flux(Some(&id), 10).len() < tour {
                assert!(room.flux_a_l_oeuvre(&id), "tour {tour}");
                assert!(Instant::now() < limite);
            }
            for _ in 0..2000 {
                assert!(room.flux_a_l_oeuvre(&id), "tour {tour}, après");
            }
        }
    }

    #[test]
    fn automatic_starts_are_limited_and_said_once() {
        let mut g = Guet::default();
        let t = Instant::now();
        for _ in 0..DEPARTS_MAX {
            assert_eq!(g.compter("f", t), Ok(()));
        }
        assert_eq!(g.compter("f", t), Err(true));
        assert_eq!(g.compter("f", t), Err(false));
        assert_eq!(g.compter("autre", t), Ok(()));
        assert_eq!(g.compter("f", t + FENETRE), Ok(()));
    }

    #[test]
    fn what_follows_a_command_fills_the_input() {
        let fiche = |champs: Value| Fiche {
            id: "f".into(),
            flux: Flux::lire(&json!({ "nom": "F", "noeuds": [
                { "nom": "Départ", "sorte": "depart", "params": { "champs": champs } }] }))
            .unwrap(),
            actif: true,
            auteur: None,
            auteur_nom: String::new(),
            a_valider: false,
        };
        let deux =
            json!([{ "nom": "n", "type": "nombre" }, { "nom": "sujet", "type": "texte_long" }]);
        let lire = |c: &Value, t: &str| entree_de_commande(&fiche(c.clone()), t);
        assert_eq!(lire(&deux, "les chats"), json!({ "sujet": "les chats" }));
        assert_eq!(lire(&deux, r#"{"n": 3}"#), json!({ "n": 3 }));
        assert_eq!(lire(&deux, ""), json!({}));
        assert_eq!(
            lire(&json!([{ "nom": "n", "type": "nombre" }]), "4"),
            json!({ "n": "4" })
        );
        assert_eq!(lire(&json!([]), "[1]"), json!({ "texte": "[1]" }));
    }
}
